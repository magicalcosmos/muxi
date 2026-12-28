//! Provider-neutral messages, capabilities, and deterministic scripted responses.

pub mod anthropic;
pub mod tool_markup;

use std::collections::VecDeque;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio_util::sync::CancellationToken;

pub const CRATE_NAME: &str = "muxi-provider";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderCapabilities {
    pub streaming: bool,
    pub tool_use: bool,
    pub parallel_tool_use: bool,
    pub adaptive_thinking: bool,
    pub refusal_details: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContentBlock {
    Text(String),
    Thinking(String),
    ToolUse {
        id: String,
        name: String,
        input: serde_json::Value,
    },
    /// The result of one tool call, sent back as part of the next user turn.
    ToolResult {
        tool_use_id: String,
        content: String,
        is_error: bool,
    },
}

/// One tool offered to the model. `input_schema` is a JSON Schema object.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub input_schema: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProviderEvent {
    Started,
    TextDelta(String),
    ThinkingDelta(String),
    ToolCall(ContentBlock),
    Usage {
        input_tokens: u64,
        output_tokens: u64,
    },
    Finished {
        stop_reason: StopReason,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    EndTurn,
    ToolUse,
    MaxTokens,
    StopSequence,
    PauseTurn,
    Refusal,
    ModelContextWindowExceeded,
}

/// One file attached to a user turn. Images and PDFs are sent as base64
/// payloads; text files are inlined as text blocks by the provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AttachmentKind {
    Image,
    Text,
    Document,
}

/// A user-provided attachment. `data` holds base64 for images and documents,
/// and raw UTF-8 text for text attachments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub name: String,
    pub media_type: String,
    pub kind: AttachmentKind,
    pub data: String,
}

/// Role of one conversation message sent as context before the current
/// prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatRole {
    User,
    Assistant,
}

impl ChatRole {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Assistant => "assistant",
        }
    }
}

/// One earlier message in a multi-turn conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: ChatRole,
    pub content: String,
    /// Structured content (tool calls and their results) when the message is
    /// part of an agent loop. Empty for plain text turns.
    #[serde(default)]
    pub blocks: Vec<ContentBlock>,
    /// Files the user attached to this message, shown to the model again so it
    /// can refer back to them. Assistant messages have none.
    #[serde(default)]
    pub attachments: Vec<Attachment>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderRequest {
    pub model: String,
    pub prompt: String,
    /// Files attached to the current prompt.
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    /// Instructions that apply to the whole conversation (mode, workspace
    /// context, project memory, compaction summary).
    #[serde(default)]
    pub system: Option<String>,
    /// Earlier conversation messages, oldest first. The current `prompt` is
    /// appended by the provider as the last user message.
    #[serde(default)]
    pub history: Vec<ChatMessage>,
    /// Tools the client can execute for the model. Empty disables tool use.
    #[serde(default)]
    pub tools: Vec<ToolDefinition>,
}

#[derive(Debug, Error)]
pub enum ProviderError {
    #[error("provider request was cancelled")]
    Cancelled,
    #[error("provider stream failed: {0}")]
    Failed(String),
}

#[async_trait]
pub trait Provider: Send + Sync {
    fn capabilities(&self) -> ProviderCapabilities;

    /// Streams one turn into `events`.
    ///
    /// Contract: on `Ok(())` the provider must have sent exactly one
    /// [`ProviderEvent::Finished`] as the last event of the turn; every other
    /// outcome (transport failure, protocol violation, cancellation) returns
    /// `Err`. Callers may rely on this to release their busy state.
    async fn stream_turn(
        &self,
        request: ProviderRequest,
        events: tokio::sync::mpsc::Sender<ProviderEvent>,
        cancel: CancellationToken,
    ) -> Result<(), ProviderError>;
}

#[derive(Debug, Default)]
pub struct MockProvider {
    turns: std::sync::Mutex<VecDeque<Vec<ProviderEvent>>>,
}

impl MockProvider {
    pub fn new(turns: impl IntoIterator<Item = Vec<ProviderEvent>>) -> Self {
        Self {
            turns: std::sync::Mutex::new(turns.into_iter().collect()),
        }
    }
}

#[async_trait]
impl Provider for MockProvider {
    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            streaming: true,
            tool_use: true,
            parallel_tool_use: true,
            adaptive_thinking: true,
            refusal_details: true,
        }
    }

    async fn stream_turn(
        &self,
        _request: ProviderRequest,
        events: tokio::sync::mpsc::Sender<ProviderEvent>,
        cancel: CancellationToken,
    ) -> Result<(), ProviderError> {
        let turn = self
            .turns
            .lock()
            .map_err(|_| ProviderError::Failed("mock provider lock poisoned".to_owned()))?
            .pop_front()
            .unwrap_or_else(|| {
                vec![ProviderEvent::Finished {
                    stop_reason: StopReason::EndTurn,
                }]
            });
        for event in turn {
            if cancel.is_cancelled() {
                return Err(ProviderError::Cancelled);
            }
            events
                .send(event)
                .await
                .map_err(|_| ProviderError::Cancelled)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc;

    #[tokio::test]
    async fn mock_provider_replays_a_turn() {
        let provider = MockProvider::new([vec![
            ProviderEvent::Started,
            ProviderEvent::TextDelta("hello".to_owned()),
            ProviderEvent::Finished {
                stop_reason: StopReason::EndTurn,
            },
        ]]);
        let (tx, mut rx) = mpsc::channel(8);
        provider
            .stream_turn(
                ProviderRequest {
                    model: "mock".to_owned(),
                    prompt: "hi".to_owned(),
                    ..Default::default()
                },
                tx,
                CancellationToken::new(),
            )
            .await
            .expect("mock turn");
        assert_eq!(rx.recv().await, Some(ProviderEvent::Started));
        assert_eq!(
            rx.recv().await,
            Some(ProviderEvent::TextDelta("hello".to_owned()))
        );
    }
}
