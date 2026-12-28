//! Anthropic Messages API adapter with SSE streaming.

use std::time::Duration;

use async_trait::async_trait;
use futures::StreamExt;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use tokio_util::sync::CancellationToken;

use crate::{
    Attachment, AttachmentKind, Provider, ProviderCapabilities, ProviderError, ProviderEvent,
    ProviderRequest, StopReason, tool_markup::ToolMarkupFilter,
};

const DEFAULT_BASE_URL: &str = "https://api.anthropic.com";
const ANTHROPIC_VERSION: &str = "2023-06-01";
const DEFAULT_MAX_TOKENS: u64 = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AnthropicAuthKind {
    #[default]
    ApiKey,
    Bearer,
}

#[derive(Debug, Clone)]
pub struct AnthropicConfig {
    pub api_key: SecretString,
    pub auth_kind: AnthropicAuthKind,
    pub model: String,
    pub base_url: String,
    pub max_tokens: u64,
}

impl AnthropicConfig {
    #[must_use]
    pub fn default_base_url() -> &'static str {
        DEFAULT_BASE_URL
    }

    #[must_use]
    pub fn new(api_key: SecretString, model: impl Into<String>) -> Self {
        Self {
            api_key,
            auth_kind: AnthropicAuthKind::ApiKey,
            model: model.into(),
            base_url: DEFAULT_BASE_URL.to_owned(),
            max_tokens: DEFAULT_MAX_TOKENS,
        }
    }

    #[must_use]
    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }

    #[must_use]
    pub fn with_auth_kind(mut self, auth_kind: AnthropicAuthKind) -> Self {
        self.auth_kind = auth_kind;
        self
    }
}

#[derive(Debug)]
pub struct AnthropicProvider {
    config: AnthropicConfig,
    client: reqwest::Client,
}

impl AnthropicProvider {
    pub fn new(config: AnthropicConfig) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(300))
            .build()
            .unwrap_or_default();
        Self { config, client }
    }

    fn messages_url(&self) -> String {
        let base = self.config.base_url.trim_end_matches('/');
        format!("{base}/v1/messages")
    }

    /// Builds the Messages API body: optional conversation-wide `system`
    /// instructions, the earlier turns, then the current prompt as the last
    /// user message. Consecutive messages with the same role are merged,
    /// because Anthropic-compatible gateways disagree on whether they accept
    /// them.
    fn request_body(&self, request: &ProviderRequest) -> serde_json::Value {
        let model = if request.model.is_empty() {
            self.config.model.clone()
        } else {
            request.model.clone()
        };
        let mut messages: Vec<serde_json::Value> = Vec::new();
        for message in &request.history {
            // Older stored replies may contain tool-call markup printed as
            // plain text; never echo it back to the model.
            let content = if message.role == crate::ChatRole::Assistant {
                crate::tool_markup::strip(&message.content)
            } else {
                message.content.clone()
            };
            let content = if message.blocks.is_empty() {
                message_content(&content, &message.attachments)
            } else {
                block_content(&message.blocks, &content)
            };
            push_message(&mut messages, message.role.as_str(), content);
        }
        // An agent-loop follow-up has no new prompt: its last user message
        // already carries the tool results.
        if !request.prompt.is_empty() || !request.attachments.is_empty() {
            push_message(
                &mut messages,
                "user",
                message_content(&request.prompt, &request.attachments),
            );
        }
        let mut body = serde_json::json!({
            "model": model,
            "max_tokens": self.config.max_tokens,
            "stream": true,
            "messages": messages
        });
        if !request.tools.is_empty() {
            body["tools"] = serde_json::Value::Array(
                request
                    .tools
                    .iter()
                    .map(|tool| {
                        serde_json::json!({
                            "name": tool.name,
                            "description": tool.description,
                            "input_schema": tool.input_schema,
                        })
                    })
                    .collect(),
            );
        }
        if let Some(system) = request
            .system
            .as_deref()
            .filter(|system| !system.trim().is_empty())
        {
            body["system"] = serde_json::Value::String(system.to_owned());
        }
        body
    }
}

#[async_trait]
impl Provider for AnthropicProvider {
    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            streaming: true,
            tool_use: true,
            parallel_tool_use: true,
            adaptive_thinking: true,
            refusal_details: false,
        }
    }

    async fn stream_turn(
        &self,
        request: ProviderRequest,
        events: tokio::sync::mpsc::Sender<ProviderEvent>,
        cancel: CancellationToken,
    ) -> Result<(), ProviderError> {
        let body = self.request_body(&request);

        let request = self.client.post(self.messages_url());
        let request = match self.config.auth_kind {
            AnthropicAuthKind::ApiKey => {
                request.header("x-api-key", self.config.api_key.expose_secret())
            }
            AnthropicAuthKind::Bearer => request.bearer_auth(self.config.api_key.expose_secret()),
        };
        let response = request
            .header("anthropic-version", ANTHROPIC_VERSION)
            .json(&body)
            .send()
            .await
            .map_err(|error| ProviderError::Failed(format!("request failed: {error}")))?;

        let status = response.status();
        if !status.is_success() {
            let detail = response.text().await.unwrap_or_else(|_| status.to_string());
            return Err(ProviderError::Failed(format!(
                "anthropic returned {status}: {detail}"
            )));
        }

        events
            .send(ProviderEvent::Started)
            .await
            .map_err(|_| ProviderError::Cancelled)?;

        let mut decoder = SseDecoder::new();
        let mut stream = response.bytes_stream();
        loop {
            if cancel.is_cancelled() {
                return Err(ProviderError::Cancelled);
            }
            let chunk = tokio::select! {
                chunk = stream.next() => chunk,
                () = cancel.cancelled() => return Err(ProviderError::Cancelled),
            };
            let Some(chunk) = chunk else { break };
            let chunk = chunk
                .map_err(|error| ProviderError::Failed(format!("stream read failed: {error}")))?;
            for event in decoder.push(chunk.as_ref())? {
                events
                    .send(event)
                    .await
                    .map_err(|_| ProviderError::Cancelled)?;
            }
        }
        if let Some(terminal) = decoder.finish()? {
            events
                .send(terminal)
                .await
                .map_err(|_| ProviderError::Cancelled)?;
        }
        Ok(())
    }
}

/// Incremental byte-level SSE decoder for one Anthropic streaming turn.
///
/// Frames events on complete lines (LF, CRLF, or lone CR all accepted) and
/// dispatches each complete `data:` payload immediately, so event boundaries
/// split across network chunks just work. `message_delta` only records the
/// stop reason; `message_stop` returns the single terminal `Finished` event.
/// `finish` enforces that the stream actually reached `message_stop`.
struct SseDecoder {
    /// Raw bytes of the line currently being assembled.
    line: Vec<u8>,
    /// Data payload lines accumulated for the event being assembled.
    data_lines: Vec<Vec<u8>>,
    /// True once the previous byte was a CR that may pair with an LF.
    pending_cr: bool,
    stop_reason: Option<StopReason>,
    saw_message_stop: bool,
    finished_sent: bool,
    /// Removes tool-call markup that the model prints as ordinary text.
    markup: ToolMarkupFilter,
    /// Tool-call blocks opened by `content_block_start`, keyed by index:
    /// `(tool_use id, tool name)`.
    tool_blocks: std::collections::HashMap<usize, (String, String)>,
    /// Accumulated `input_json_delta` payloads for those blocks.
    tool_input: std::collections::HashMap<usize, String>,
}

impl SseDecoder {
    fn new() -> Self {
        Self {
            line: Vec::new(),
            data_lines: Vec::new(),
            pending_cr: false,
            stop_reason: None,
            saw_message_stop: false,
            finished_sent: false,
            markup: ToolMarkupFilter::new(),
            tool_blocks: std::collections::HashMap::new(),
            tool_input: std::collections::HashMap::new(),
        }
    }

    /// Feeds one network chunk and returns the events completed by it.
    fn push(&mut self, chunk: &[u8]) -> Result<Vec<ProviderEvent>, ProviderError> {
        let mut events = Vec::new();
        for &byte in chunk {
            match byte {
                b'\n' => {
                    // A pending CR makes this the second half of a CRLF pair;
                    // either way the line is now complete.
                    self.pending_cr = false;
                    events.extend(self.end_line()?);
                }
                b'\r' => {
                    // A lone CR also terminates a line per SSE; wait one byte
                    // so CRLF is treated as a single terminator.
                    if self.pending_cr {
                        events.extend(self.end_line()?);
                    }
                    self.pending_cr = true;
                }
                _ => {
                    if self.pending_cr {
                        self.pending_cr = false;
                        events.extend(self.end_line()?);
                    }
                    self.line.push(byte);
                }
            }
        }
        Ok(events)
    }

    /// Handles end-of-stream: flushes a trailing unterminated line and then
    /// enforces the terminal-state contract.
    fn finish(mut self) -> Result<Option<ProviderEvent>, ProviderError> {
        if !self.line.is_empty() || self.pending_cr {
            let pending = std::mem::take(&mut self.line);
            self.data_lines.push(pending);
            let payload = self.take_data_lines();
            self.handle_event(&payload)?;
        } else if !self.data_lines.is_empty() {
            // Trailing `data:` lines without a final blank line.
            let payload = self.take_data_lines();
            self.handle_event(&payload)?;
        }
        if !self.saw_message_stop {
            return Err(ProviderError::Failed(
                "stream ended before message_stop".to_owned(),
            ));
        }
        Ok(if self.finished_sent {
            None
        } else {
            self.finished_sent = true;
            let stop_reason = self.stop_reason.ok_or_else(|| {
                ProviderError::Failed("message_stop arrived without a stop_reason".to_owned())
            })?;
            Some(ProviderEvent::Finished { stop_reason })
        })
    }

    /// Completes the current line, dispatching it as SSE field, separator, or
    /// neither.
    fn end_line(&mut self) -> Result<Vec<ProviderEvent>, ProviderError> {
        let line = std::mem::take(&mut self.line);
        if line.is_empty() {
            // Blank line: dispatch the accumulated event, if any.
            if self.data_lines.is_empty() {
                return Ok(Vec::new());
            }
            let payload = self.take_data_lines();
            let mut events = self.handle_event(&payload)?;
            if let Some(terminal) = self.take_pending_terminal()? {
                events.push(terminal);
            }
            return Ok(events);
        }
        if line.first() == Some(&b':') {
            // Comment / heartbeat line.
            return Ok(Vec::new());
        }
        if let Some(value) = strip_field(&line, b"data") {
            self.data_lines.push(value.to_vec());
        }
        // `event:`, `id:`, `retry:` and unknown fields are ignored.
        Ok(Vec::new())
    }

    fn take_data_lines(&mut self) -> Vec<u8> {
        let lines = std::mem::take(&mut self.data_lines);
        let mut payload = Vec::new();
        for (index, line) in lines.iter().enumerate() {
            if index > 0 {
                payload.push(b'\n');
            }
            payload.extend_from_slice(line);
        }
        payload
    }

    /// Parses one complete `data:` payload into provider events.
    fn handle_event(&mut self, payload: &[u8]) -> Result<Vec<ProviderEvent>, ProviderError> {
        if payload.is_empty() {
            return Ok(Vec::new());
        }
        let text = std::str::from_utf8(payload).map_err(|error| {
            ProviderError::Failed(format!("stream contained invalid UTF-8: {error}"))
        })?;
        let kind = event_kind(text)?;
        match kind {
            Some(EventKind::Known) => {
                let message = serde_json::from_str::<StreamMessage>(text).map_err(|error| {
                    ProviderError::Failed(format!("malformed stream event: {error}"))
                })?;
                match message {
                    StreamMessage::MessageStart { message } => Ok(vec![ProviderEvent::Usage {
                        input_tokens: message
                            .usage
                            .input_tokens
                            .saturating_add(message.usage.cache_creation_input_tokens)
                            .saturating_add(message.usage.cache_read_input_tokens),
                        output_tokens: message.usage.output_tokens,
                    }]),
                    StreamMessage::ContentBlockStart {
                        index,
                        content_block,
                    } => {
                        if let BlockStart::ToolUse { id, name } = content_block {
                            self.tool_blocks.insert(index, (id, name));
                            self.tool_input.insert(index, String::new());
                        }
                        Ok(Vec::new())
                    }
                    StreamMessage::ContentBlockDelta { index, delta } => match delta {
                        Delta::Text { text } => {
                            let text = self.markup.push(&text);
                            Ok(if text.is_empty() {
                                Vec::new()
                            } else {
                                vec![ProviderEvent::TextDelta(text)]
                            })
                        }
                        Delta::Thinking { thinking } => {
                            Ok(vec![ProviderEvent::ThinkingDelta(thinking)])
                        }
                        Delta::InputJson { partial_json } => {
                            self.tool_input.entry(index).or_default().push_str(&partial_json);
                            Ok(Vec::new())
                        }
                        Delta::Other => Ok(Vec::new()),
                    },
                    StreamMessage::ContentBlockStop { index } => {
                        let Some((id, name)) = self.tool_blocks.remove(&index) else {
                            return Ok(Vec::new());
                        };
                        let raw = self.tool_input.remove(&index).unwrap_or_default();
                        let input = if raw.trim().is_empty() {
                            serde_json::Value::Object(serde_json::Map::new())
                        } else {
                            serde_json::from_str(&raw).map_err(|error| {
                                ProviderError::Failed(format!(
                                    "tool call for `{name}` had malformed JSON input: {error}"
                                ))
                            })?
                        };
                        Ok(vec![ProviderEvent::ToolCall(crate::ContentBlock::ToolUse {
                            id,
                            name,
                            input,
                        })])
                    }
                    StreamMessage::MessageDelta { delta, usage } => {
                        if let Some(reason) = delta.stop_reason.as_deref() {
                            self.stop_reason = Some(map_stop_reason(reason)?);
                        }
                        Ok(vec![ProviderEvent::Usage {
                            input_tokens: 0,
                            output_tokens: usage.output_tokens,
                        }])
                    }
                    StreamMessage::MessageStop => {
                        self.saw_message_stop = true;
                        // Release any text the filter held back as a possible
                        // marker prefix before the turn is marked finished.
                        let text = self.markup.finish();
                        Ok(if text.is_empty() {
                            Vec::new()
                        } else {
                            vec![ProviderEvent::TextDelta(text)]
                        })
                    }
                    StreamMessage::Error { error } => Err(ProviderError::Failed(format!(
                        "anthropic stream error ({}): {}",
                        error.error_type.unwrap_or_else(|| "unknown".to_owned()),
                        error.message
                    ))),
                }
            }
            Some(EventKind::Ping | EventKind::Ignored) | None => Ok(Vec::new()),
        }
    }

    /// Returns the terminal `Finished` event once, after `message_stop` was
    /// seen.
    fn take_pending_terminal(&mut self) -> Result<Option<ProviderEvent>, ProviderError> {
        if !self.saw_message_stop || self.finished_sent {
            return Ok(None);
        }
        let stop_reason = self.stop_reason.ok_or_else(|| {
            ProviderError::Failed("message_stop arrived without a stop_reason".to_owned())
        })?;
        self.finished_sent = true;
        Ok(Some(ProviderEvent::Finished { stop_reason }))
    }
}

/// Appends one message to an Anthropic `messages` array, merging it into the
/// previous message when the role repeats.
fn push_message(messages: &mut Vec<serde_json::Value>, role: &str, content: serde_json::Value) {
    if let Some(last) = messages.last_mut()
        && last.get("role").and_then(serde_json::Value::as_str) == Some(role)
    {
        let previous = last
            .get_mut("content")
            .map_or(serde_json::Value::Null, serde_json::Value::take);
        last["content"] = match (previous, content) {
            (serde_json::Value::String(previous), serde_json::Value::String(content)) => {
                serde_json::Value::String(format!("{previous}\n\n{content}"))
            }
            (previous, content) => {
                let mut blocks = content_blocks(previous);
                blocks.extend(content_blocks(content));
                serde_json::Value::Array(blocks)
            }
        };
        return;
    }
    messages.push(serde_json::json!({ "role": role, "content": content }));
}

/// Message content for one turn: a plain string when there are no
/// attachments (so gateways that only accept text keep working), otherwise an
/// Anthropic content-block array.
fn message_content(text: &str, attachments: &[Attachment]) -> serde_json::Value {
    if attachments.is_empty() {
        return serde_json::Value::String(text.to_owned());
    }
    let mut blocks: Vec<serde_json::Value> = Vec::new();
    if !text.is_empty() {
        blocks.push(text_block(text));
    }
    blocks.extend(attachments.iter().map(attachment_block));
    serde_json::Value::Array(blocks)
}

fn text_block(text: &str) -> serde_json::Value {
    serde_json::json!({ "type": "text", "text": text })
}

/// Message content for an agent-loop message: the stored text followed by the
/// tool calls or tool results it carries.
fn block_content(blocks: &[crate::ContentBlock], text: &str) -> serde_json::Value {
    let mut content: Vec<serde_json::Value> = Vec::new();
    if !text.is_empty() {
        content.push(text_block(text));
    }
    for block in blocks {
        match block {
            crate::ContentBlock::Text(value) => {
                if !value.is_empty() {
                    content.push(text_block(value));
                }
            }
            // Thinking blocks are not replayed: without their original
            // signatures the provider rejects them.
            crate::ContentBlock::Thinking(_) => {}
            crate::ContentBlock::ToolUse { id, name, input } => {
                content.push(serde_json::json!({
                    "type": "tool_use",
                    "id": id,
                    "name": name,
                    "input": input,
                }));
            }
            crate::ContentBlock::ToolResult {
                tool_use_id,
                content: result,
                is_error,
            } => {
                content.push(serde_json::json!({
                    "type": "tool_result",
                    "tool_use_id": tool_use_id,
                    "content": result,
                    "is_error": is_error,
                }));
            }
        }
    }
    serde_json::Value::Array(content)
}

fn attachment_block(attachment: &Attachment) -> serde_json::Value {
    match attachment.kind {
        AttachmentKind::Image => serde_json::json!({
            "type": "image",
            "source": {
                "type": "base64",
                "media_type": attachment.media_type,
                "data": attachment.data,
            }
        }),
        AttachmentKind::Document => serde_json::json!({
            "type": "document",
            "source": {
                "type": "base64",
                "media_type": attachment.media_type,
                "data": attachment.data,
            }
        }),
        AttachmentKind::Text => text_block(&format!(
            "Attached file: {}\n\n{}",
            attachment.name, attachment.data
        )),
    }
}

/// Normalizes already-built message content into content blocks.
fn content_blocks(content: serde_json::Value) -> Vec<serde_json::Value> {
    match content {
        serde_json::Value::Null => Vec::new(),
        serde_json::Value::String(text) if text.is_empty() => Vec::new(),
        serde_json::Value::String(text) => vec![text_block(&text)],
        serde_json::Value::Array(blocks) => blocks,
        other => vec![other],
    }
}

/// Strips `field:` (and one optional leading space) from an SSE line,
/// returning the field value when the line carries that field.
fn strip_field<'a>(line: &'a [u8], field: &[u8]) -> Option<&'a [u8]> {
    let (head, rest) = line.split_at_checked(field.len())?;
    if head != field || rest.first() != Some(&b':') {
        return None;
    }
    let value = &rest[1..];
    Some(value.strip_prefix(b" ").unwrap_or(value))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EventKind {
    /// Known Anthropic event with a typed payload; parse strictly.
    Known,
    /// `ping`: a known keep-alive with no interesting payload.
    Ping,
    /// A well-formed event Muxi does not consume.
    Ignored,
}

/// Reads the top-level `type` of one `data:` payload to decide how strictly
/// to parse it. `None` means the payload is not a JSON object with a `type`
/// field (malformed), `Some(Ignored)` covers future event kinds.
fn event_kind(text: &str) -> Result<Option<EventKind>, ProviderError> {
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|error| ProviderError::Failed(format!("malformed stream event: {error}")))?;
    let Some(kind) = value.get("type").and_then(serde_json::Value::as_str) else {
        return Err(ProviderError::Failed(
            "stream event is missing the `type` field".to_owned(),
        ));
    };
    let kind = match kind {
        "message_start"
        | "content_block_start"
        | "content_block_delta"
        | "content_block_stop"
        | "message_delta"
        | "message_stop"
        | "error" => EventKind::Known,
        "ping" => EventKind::Ping,
        _ => EventKind::Ignored,
    };
    Ok(Some(kind))
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
enum StreamMessage {
    #[serde(rename = "message_start")]
    MessageStart { message: MessageBody },
    #[serde(rename = "content_block_start")]
    ContentBlockStart {
        #[serde(default)]
        index: usize,
        content_block: BlockStart,
    },
    #[serde(rename = "content_block_delta")]
    ContentBlockDelta {
        #[serde(default)]
        index: usize,
        delta: Delta,
    },
    #[serde(rename = "content_block_stop")]
    ContentBlockStop {
        #[serde(default)]
        index: usize,
    },
    #[serde(rename = "message_delta")]
    MessageDelta {
        delta: StopDelta,
        usage: OutputUsage,
    },
    #[serde(rename = "message_stop")]
    MessageStop,
    #[serde(rename = "error")]
    Error { error: ApiError },
}

#[derive(Debug, Deserialize)]
struct MessageBody {
    #[serde(default)]
    usage: InputUsage,
}

#[derive(Debug, Deserialize, Default)]
// Field names mirror the provider's usage JSON keys.
#[allow(clippy::struct_field_names)]
struct InputUsage {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
    /// Prompt tokens served from or written to the provider's cache. The live
    /// token counter reports the whole prompt, so these count as input.
    #[serde(default)]
    cache_creation_input_tokens: u64,
    #[serde(default)]
    cache_read_input_tokens: u64,
}

#[derive(Debug, Deserialize, Default)]
struct OutputUsage {
    #[serde(default)]
    output_tokens: u64,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Delta {
    #[serde(rename = "text_delta")]
    Text { text: String },
    #[serde(rename = "thinking_delta")]
    Thinking { thinking: String },
    #[serde(rename = "input_json_delta")]
    InputJson {
        #[serde(default)]
        partial_json: String,
    },
    /// Deltas Muxi does not consume (e.g. `signature_delta`); some
    /// Anthropic-compatible gateways emit thinking blocks by default.
    #[serde(other)]
    Other,
}

/// The `content_block` of a `content_block_start` event.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum BlockStart {
    Text,
    Thinking,
    ToolUse { id: String, name: String },
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
struct StopDelta {
    #[serde(default)]
    stop_reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ApiError {
    #[serde(default)]
    message: String,
    #[serde(rename = "type", default)]
    error_type: Option<String>,
}

fn map_stop_reason(reason: &str) -> Result<StopReason, ProviderError> {
    let mapped = match reason {
        "end_turn" => StopReason::EndTurn,
        "tool_use" => StopReason::ToolUse,
        "max_tokens" => StopReason::MaxTokens,
        "stop_sequence" => StopReason::StopSequence,
        "pause_turn" => StopReason::PauseTurn,
        "refusal" => StopReason::Refusal,
        "model_context_window_exceeded" => StopReason::ModelContextWindowExceeded,
        other => {
            return Err(ProviderError::Failed(format!(
                "unknown stop_reason: {other}"
            )));
        }
    };
    Ok(mapped)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A complete Anthropic transcript using the given line terminator.
    fn transcript(terminator: &str) -> String {
        [
            "event: message_start",
            "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":12,\"output_tokens\":1}}}",
            "",
            "event: content_block_start",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}",
            "",
            "event: content_block_delta",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"hello\"}}",
            "",
            "event: content_block_stop",
            "data: {\"type\":\"content_block_stop\",\"index\":0}",
            "",
            "event: message_delta",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":34}}",
            "",
            "event: message_stop",
            "data: {\"type\":\"message_stop\"}",
            "",
            "",
        ]
        .join(terminator)
    }

    fn run_decoder(bytes: &[u8]) -> Result<Vec<ProviderEvent>, ProviderError> {
        let mut decoder = SseDecoder::new();
        let mut events = Vec::new();
        for byte in bytes {
            events.extend(decoder.push(std::slice::from_ref(byte))?);
        }
        if let Some(terminal) = decoder.finish()? {
            events.push(terminal);
        }
        Ok(events)
    }

    #[test]
    fn counts_cached_prompt_tokens_as_input() {
        let bytes = b"event: message_start\n\
data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":3,\"cache_creation_input_tokens\":100,\"cache_read_input_tokens\":24000,\"output_tokens\":1}}}\n\n\
event: message_delta\n\
data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{}}\n\n\
event: message_stop\n\
data: {\"type\":\"message_stop\"}\n\n";
        let events = run_decoder(bytes).expect("decode");
        assert_eq!(
            events.first(),
            Some(&ProviderEvent::Usage {
                input_tokens: 24103,
                output_tokens: 1
            })
        );
    }

    #[test]
    fn decodes_crlf_anthropic_stream() {
        let events = run_decoder(transcript("\r\n").as_bytes()).expect("decode");
        assert_eq!(
            events,
            vec![
                ProviderEvent::Usage {
                    input_tokens: 12,
                    output_tokens: 1
                },
                ProviderEvent::TextDelta("hello".to_owned()),
                ProviderEvent::Usage {
                    input_tokens: 0,
                    output_tokens: 34
                },
                ProviderEvent::Finished {
                    stop_reason: StopReason::EndTurn
                },
            ]
        );
    }

    #[test]
    fn decodes_lf_anthropic_stream() {
        let events = run_decoder(transcript("\n").as_bytes()).expect("decode");
        assert_eq!(
            events.last(),
            Some(&ProviderEvent::Finished {
                stop_reason: StopReason::EndTurn
            })
        );
    }

    #[test]
    fn decodes_cr_anthropic_stream() {
        let events = run_decoder(transcript("\r").as_bytes()).expect("decode");
        assert_eq!(
            events.last(),
            Some(&ProviderEvent::Finished {
                stop_reason: StopReason::EndTurn
            })
        );
    }

    #[test]
    fn decodes_stream_split_at_every_byte_boundary() {
        let expected = run_decoder(transcript("\r\n").as_bytes()).expect("decode whole");
        let bytes = transcript("\r\n");
        for split in 0..bytes.len() {
            let (head, tail) = bytes.as_bytes().split_at(split);
            let mut decoder = SseDecoder::new();
            let mut events = Vec::new();
            events.extend(decoder.push(head).expect("push head"));
            events.extend(decoder.push(tail).expect("push tail"));
            if let Some(terminal) = decoder.finish().expect("finish") {
                events.push(terminal);
            }
            assert_eq!(events, expected, "split at byte {split}");
        }
    }

    #[test]
    fn preserves_utf8_split_across_chunks() {
        let text = "你好，世界🌍";
        let payload = format!(
            "event: message_start\r\ndata: {{\"type\":\"message_start\",\"message\":{{}}}}\r\n\r\n\
             data: {{\"type\":\"content_block_delta\",\"index\":0,\"delta\":{{\"type\":\"text_delta\",\"text\":\"{text}\"}}}}\r\n\r\n\
             event: message_delta\r\ndata: {{\"type\":\"message_delta\",\"delta\":{{\"stop_reason\":\"end_turn\"}},\"usage\":{{\"output_tokens\":5}}}}\r\n\r\n\
             event: message_stop\r\ndata: {{\"type\":\"message_stop\"}}\r\n\r\n"
        );
        let events = run_decoder(payload.as_bytes()).expect("decode");
        assert!(events.contains(&ProviderEvent::TextDelta(text.to_owned())));
    }

    #[test]
    fn finishes_only_on_message_stop() {
        let partial = "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"hi\"}}\n\n\
             data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":3}}\n\n";
        let mut decoder = SseDecoder::new();
        let mut events = decoder.push(partial.as_bytes()).expect("push");
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, ProviderEvent::Finished { .. }))
        );
        events.extend(
            decoder
                .push(b"data: {\"type\":\"message_stop\"}\n\n")
                .expect("push stop"),
        );
        if let Some(terminal) = decoder.finish().expect("finish") {
            events.push(terminal);
        }
        let finished: Vec<_> = events
            .iter()
            .filter(|event| matches!(event, ProviderEvent::Finished { .. }))
            .collect();
        assert_eq!(finished.len(), 1);
        assert!(events.contains(&ProviderEvent::TextDelta("hi".to_owned())));
    }

    #[test]
    fn rejects_eof_before_message_stop() {
        let result = run_decoder(
            b"data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{}}\n\n",
        );
        assert!(result.is_err());
    }

    #[test]
    fn rejects_truncated_trailing_event() {
        let result = run_decoder(b"data: {\"type\":\"message_stop\"}\n\ndata: {\"type\":\"mess");
        assert!(result.is_err());
    }

    #[test]
    fn rejects_invalid_utf8_payload() {
        let result = run_decoder(b"data: \xff\xfe\n\n");
        assert!(result.is_err());
    }

    #[test]
    fn surfaces_error_event_with_type() {
        let mut decoder = SseDecoder::new();
        let result = decoder.push(
            b"data: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}\n\n",
        );
        let error = result.expect_err("error event must fail");
        let text = error.to_string();
        assert!(text.contains("overloaded_error"), "text was: {text}");
        assert!(text.contains("Overloaded"), "text was: {text}");
    }

    #[test]
    fn ignores_ping_and_future_events_before_completion() {
        let events = run_decoder(
            b"event: ping\ndata: {\"type\":\"ping\"}\n\n\
              event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n\
              data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{}}\n\n\
              data: {\"type\":\"message_stop\"}\n\n",
        )
        .expect("decode");
        assert_eq!(
            events,
            vec![
                ProviderEvent::Usage {
                    input_tokens: 0,
                    output_tokens: 0,
                },
                ProviderEvent::Finished {
                    stop_reason: StopReason::EndTurn,
                },
            ]
        );
    }

    #[test]
    fn decodes_thinking_block_from_gateway_streams() {
        // GLM-compatible gateways emit a thinking block before the text
        // block, including signature deltas Muxi does not consume.
        let events = run_decoder(
            b"event: message_start\r\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":13,\"output_tokens\":1}}}\r\n\r\n\
              event: content_block_start\r\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"\",\"signature\":\"\"}}\r\n\r\n\
              event: content_block_delta\r\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"Let me analyze\"}}\r\n\r\n\
              event: content_block_delta\r\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"signature_delta\",\"signature\":\"abc\"}}\r\n\r\n\
              event: content_block_stop\r\ndata: {\"type\":\"content_block_stop\",\"index\":0}\r\n\r\n\
              event: content_block_start\r\ndata: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\r\n\r\n\
              event: content_block_delta\r\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\"hello\"}}\r\n\r\n\
              event: content_block_stop\r\ndata: {\"type\":\"content_block_stop\",\"index\":1}\r\n\r\n\
              event: message_delta\r\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":34}}\r\n\r\n\
              event: message_stop\r\ndata: {\"type\":\"message_stop\"}\r\n\r\n",
        )
        .expect("gateway transcript with thinking must decode");
        assert!(events.contains(&ProviderEvent::ThinkingDelta("Let me analyze".to_owned())));
        assert!(events.contains(&ProviderEvent::TextDelta("hello".to_owned())));
        assert!(matches!(
            events.last(),
            Some(ProviderEvent::Finished {
                stop_reason: StopReason::EndTurn
            })
        ));
    }

    #[test]
    fn rejects_malformed_known_event() {
        let result = run_decoder(b"data: {\"type\":\"message_delta\",\"delta\":{}}\n\n");
        assert!(result.is_err(), "known events must parse strictly");
    }

    #[test]
    fn rejects_payload_without_type() {
        let result = run_decoder(b"data: {\"no_type\":true}\n\n");
        assert!(result.is_err());
    }

    #[test]
    fn accepts_data_without_space() {
        let events = run_decoder(
            b"data:{\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{}}\n\ndata:{\"type\":\"message_stop\"}\n\n",
        )
        .expect("decode");
        assert_eq!(
            events,
            vec![
                ProviderEvent::Usage {
                    input_tokens: 0,
                    output_tokens: 0,
                },
                ProviderEvent::Finished {
                    stop_reason: StopReason::EndTurn,
                },
            ]
        );
    }

    #[test]
    fn joins_multiple_data_lines() {
        let events = run_decoder(
            b"data: {\"type\":\ndata: \"ping\"}\n\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{}}\n\ndata: {\"type\":\"message_stop\"}\n\n",
        )
        .expect("decode");
        assert!(matches!(
            events.last(),
            Some(ProviderEvent::Finished {
                stop_reason: StopReason::EndTurn
            })
        ));
    }

    #[test]
    fn ignores_comment_lines_before_completion() {
        let events = run_decoder(
            b": keep-alive\n\ndata: {\"type\":\"ping\"}\n\n\
              data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{}}\n\n\
              data: {\"type\":\"message_stop\"}\n\n",
        )
        .expect("decode");
        assert!(matches!(
            events.last(),
            Some(ProviderEvent::Finished {
                stop_reason: StopReason::EndTurn
            })
        ));
    }

    #[test]
    fn maps_all_anthropic_stop_reasons() {
        for (wire, expected) in [
            ("end_turn", StopReason::EndTurn),
            ("tool_use", StopReason::ToolUse),
            ("max_tokens", StopReason::MaxTokens),
            ("stop_sequence", StopReason::StopSequence),
            ("pause_turn", StopReason::PauseTurn),
            ("refusal", StopReason::Refusal),
            (
                "model_context_window_exceeded",
                StopReason::ModelContextWindowExceeded,
            ),
        ] {
            assert_eq!(map_stop_reason(wire).expect("map"), expected);
        }
        assert!(map_stop_reason("future_unknown_reason").is_err());
    }

    #[test]
    fn rejects_message_stop_without_stop_reason() {
        let result = run_decoder(b"data: {\"type\":\"message_stop\"}\n\n");
        assert!(result.is_err());
    }

    #[test]
    fn strips_tool_markup_printed_as_text() {
        let payload = concat!(
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"我先阅读项目的基础配置。\\n\\n<｜｜DSML｜｜ calls>\\n<｜｜DSML｜｜ invoke name=\\\"Bash\\\">\\n<｜｜DSML｜｜ parameter name=\\\"command\\\">ls</｜｜DSML｜｜ parameter>\\n</｜｜DSML｜｜ invoke>\\n</｜｜DSML｜｜ calls>\"}}\n\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":5}}\n\n",
            "data: {\"type\":\"message_stop\"}\n\n"
        );
        let events = run_decoder(payload.as_bytes()).expect("decode");
        let text: String = events
            .iter()
            .filter_map(|event| match event {
                ProviderEvent::TextDelta(text) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(text, "我先阅读项目的基础配置。\n\n");
        assert!(matches!(
            events.last(),
            Some(ProviderEvent::Finished {
                stop_reason: StopReason::EndTurn
            })
        ));
    }

    #[test]
    fn strips_tool_markup_split_across_deltas() {
        let payload = concat!(
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"before <｜\"}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"｜DSML｜｜ calls><｜｜DSML｜｜ invoke name=\\\"Read\\\">\"}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"</｜｜DSML｜｜ invoke></｜｜DSML｜｜ calls> after\"}}\n\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":5}}\n\n",
            "data: {\"type\":\"message_stop\"}\n\n"
        );
        let events = run_decoder(payload.as_bytes()).expect("decode");
        let text: String = events
            .iter()
            .filter_map(|event| match event {
                ProviderEvent::TextDelta(text) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(text, "before  after");
    }

    #[test]
    fn flushes_text_withheld_as_a_marker_prefix_at_message_stop() {
        let payload = concat!(
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"a <\"}}\n\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":3}}\n\n",
            "data: {\"type\":\"message_stop\"}\n\n"
        );
        let events = run_decoder(payload.as_bytes()).expect("decode");
        let text: String = events
            .iter()
            .filter_map(|event| match event {
                ProviderEvent::TextDelta(text) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(text, "a <");
    }

    fn test_provider() -> AnthropicProvider {
        AnthropicProvider::new(AnthropicConfig::new(
            SecretString::from("test-key".to_owned()),
            "default-model",
        ))
    }

    #[test]
    fn body_carries_system_history_and_current_prompt() {
        use crate::{ChatMessage, ChatRole};

        let body = test_provider().request_body(&ProviderRequest {
            model: "test-model".to_owned(),
            prompt: "latest question".to_owned(),
            attachments: Vec::new(),
            system: Some("You are helpful.".to_owned()),
            history: vec![
                ChatMessage {
                    role: ChatRole::User,
                    content: "first question".to_owned(),
                    blocks: Vec::new(),
                    attachments: Vec::new(),
                },
                ChatMessage {
                    role: ChatRole::Assistant,
                    content: "first answer".to_owned(),
                    blocks: Vec::new(),
                    attachments: Vec::new(),
                },
            ],
            ..Default::default()
        });
        assert_eq!(body["model"], "test-model");
        assert_eq!(body["system"], "You are helpful.");
        let messages = body["messages"].as_array().expect("messages array");
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[0]["role"], "user");
        assert_eq!(messages[0]["content"], "first question");
        assert_eq!(messages[1]["role"], "assistant");
        assert_eq!(messages[1]["content"], "first answer");
        assert_eq!(messages[2]["role"], "user");
        assert_eq!(messages[2]["content"], "latest question");
    }

    #[test]
    fn history_tool_markup_is_not_sent_back() {
        use crate::{ChatMessage, ChatRole};

        let body = test_provider().request_body(&ProviderRequest {
            model: String::new(),
            prompt: "continue".to_owned(),
            attachments: Vec::new(),
            system: None,
            history: vec![
                ChatMessage {
                    role: ChatRole::User,
                    content: "read the project".to_owned(),
                    blocks: Vec::new(),
                    attachments: Vec::new(),
                },
                ChatMessage {
                    role: ChatRole::Assistant,
                    content: "Let me look.\n\n<｜｜DSML｜｜ calls>\n<｜｜DSML｜｜ invoke name=\"Bash\">\n</｜｜DSML｜｜ invoke>\n</｜｜DSML｜｜ calls>".to_owned(),
                    blocks: Vec::new(),
                    attachments: Vec::new(),
                },
            ],
            ..Default::default()
        });
        let messages = body["messages"].as_array().expect("messages array");
        assert_eq!(messages[1]["content"], "Let me look.\n\n");
    }

    #[test]
    fn body_omits_empty_system_and_merges_repeated_roles() {
        use crate::{ChatMessage, ChatRole};

        let body = test_provider().request_body(&ProviderRequest {
            model: String::new(),
            prompt: "second".to_owned(),
            attachments: Vec::new(),
            system: Some("   ".to_owned()),
            history: vec![
                ChatMessage {
                    role: ChatRole::User,
                    content: "first".to_owned(),
                    blocks: Vec::new(),
                    attachments: Vec::new(),
                },
                ChatMessage {
                    role: ChatRole::User,
                    content: "unanswered".to_owned(),
                    blocks: Vec::new(),
                    attachments: Vec::new(),
                },
            ],
            ..Default::default()
        });
        assert!(body.get("system").is_none());
        assert_eq!(body["model"], "default-model");
        let messages = body["messages"].as_array().expect("messages array");
        assert_eq!(messages.len(), 1, "consecutive user turns are merged");
        assert_eq!(messages[0]["role"], "user");
        assert_eq!(messages[0]["content"], "first\n\nunanswered\n\nsecond");
    }

    #[test]
    fn body_sends_attachments_as_content_blocks() {
        use crate::{Attachment, AttachmentKind};

        let body = test_provider().request_body(&ProviderRequest {
            model: String::new(),
            prompt: "what is in these files?".to_owned(),
            attachments: vec![
                Attachment {
                    name: "screen.png".to_owned(),
                    media_type: "image/png".to_owned(),
                    kind: AttachmentKind::Image,
                    data: "aW1hZ2U=".to_owned(),
                },
                Attachment {
                    name: "notes.txt".to_owned(),
                    media_type: "text/plain".to_owned(),
                    kind: AttachmentKind::Text,
                    data: "hello notes".to_owned(),
                },
                Attachment {
                    name: "spec.pdf".to_owned(),
                    media_type: "application/pdf".to_owned(),
                    kind: AttachmentKind::Document,
                    data: "cGRm".to_owned(),
                },
            ],
            system: None,
            history: Vec::new(),
            ..Default::default()
        });
        let blocks = body["messages"][0]["content"]
            .as_array()
            .expect("content blocks");
        assert_eq!(blocks.len(), 4);
        assert_eq!(blocks[0]["type"], "text");
        assert_eq!(blocks[0]["text"], "what is in these files?");
        assert_eq!(blocks[1]["type"], "image");
        assert_eq!(blocks[1]["source"]["media_type"], "image/png");
        assert_eq!(blocks[1]["source"]["data"], "aW1hZ2U=");
        assert_eq!(blocks[2]["type"], "text");
        assert_eq!(blocks[2]["text"], "Attached file: notes.txt\n\nhello notes");
        assert_eq!(blocks[3]["type"], "document");
        assert_eq!(blocks[3]["source"]["media_type"], "application/pdf");
    }

    #[test]
    fn attachment_only_prompts_omit_the_empty_text_block() {
        use crate::{Attachment, AttachmentKind};

        let body = test_provider().request_body(&ProviderRequest {
            model: String::new(),
            prompt: String::new(),
            attachments: vec![Attachment {
                name: "photo.jpg".to_owned(),
                media_type: "image/jpeg".to_owned(),
                kind: AttachmentKind::Image,
                data: "cGhvdG8=".to_owned(),
            }],
            system: None,
            history: Vec::new(),
            ..Default::default()
        });
        let blocks = body["messages"][0]["content"]
            .as_array()
            .expect("content blocks");
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0]["type"], "image");
    }

    #[test]
    fn repeated_user_turns_merge_into_content_blocks() {
        use crate::{Attachment, AttachmentKind, ChatMessage, ChatRole};

        let body = test_provider().request_body(&ProviderRequest {
            model: String::new(),
            prompt: "and this one?".to_owned(),
            attachments: vec![Attachment {
                name: "chart.png".to_owned(),
                media_type: "image/png".to_owned(),
                kind: AttachmentKind::Image,
                data: "Y2hhcnQ=".to_owned(),
            }],
            system: None,
            history: vec![ChatMessage {
                role: ChatRole::User,
                content: "first".to_owned(),
                blocks: Vec::new(),
                attachments: Vec::new(),
            }],
            ..Default::default()
        });
        let messages = body["messages"].as_array().expect("messages array");
        assert_eq!(messages.len(), 1);
        let blocks = messages[0]["content"].as_array().expect("content blocks");
        assert_eq!(blocks.len(), 3);
        assert_eq!(blocks[0]["text"], "first");
        assert_eq!(blocks[1]["text"], "and this one?");
        assert_eq!(blocks[2]["type"], "image");
    }
}
