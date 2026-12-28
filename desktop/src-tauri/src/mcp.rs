//! Model Context Protocol client: connects stdio MCP servers, lists their
//! tools, and forwards tool calls. One persistent child process per server.

use muxi_provider::ToolDefinition;
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, Command},
    sync::{Mutex as AsyncMutex, oneshot},
};

/// Most tools one server may contribute; extra tools are dropped so a huge
/// server cannot crowd the context window.
const MAX_TOOLS_PER_SERVER: usize = 32;
/// Longest tool description forwarded to the model.
const MAX_TOOL_DESCRIPTION: usize = 4_000;
/// Tools whose schema is larger than this are skipped.
const MAX_TOOL_SCHEMA_BYTES: usize = 16_000;
/// Longest tool output sent back to the model.
const MAX_CALL_OUTPUT: usize = 30_000;
/// Tool names must fit provider limits.
const MAX_TOOL_NAME: usize = 64;
const LIST_TIMEOUT: Duration = Duration::from_secs(20);
const CALL_TIMEOUT: Duration = Duration::from_secs(120);
const INIT_TIMEOUT: Duration = Duration::from_secs(30);

/// Connection settings for one MCP server, parsed from the store record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpConfig {
    pub id: i64,
    pub name: String,
    pub transport: String,
    pub command: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: Option<PathBuf>,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub enabled: bool,
}

impl McpConfig {
    /// Parses a store record; JSON fields that cannot be read fall back to
    /// empty values so one corrupt row does not break the settings page.
    #[must_use]
    pub fn from_record(record: &muxi_store::McpServerRecord) -> Self {
        let args = serde_json::from_str::<Vec<String>>(&record.args).unwrap_or_default();
        let env = pairs_from_json(&record.env);
        let headers = pairs_from_json(&record.headers);
        Self {
            id: record.id,
            name: record.name.clone(),
            transport: record.transport.clone(),
            command: record.command.clone(),
            args,
            env,
            cwd: (!record.cwd.trim().is_empty()).then(|| PathBuf::from(record.cwd.trim())),
            url: record.url.clone(),
            headers,
            enabled: record.enabled,
        }
    }
}

fn pairs_from_json(raw: &str) -> Vec<(String, String)> {
    serde_json::from_str::<serde_json::Map<String, Value>>(raw)
        .map(|map| {
            map.into_iter()
                .filter_map(|(key, value)| {
                    let value = match value {
                        Value::String(text) => text,
                        other => other.to_string(),
                    };
                    (!key.trim().is_empty()).then_some((key, value))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// One tool advertised by a server.
#[derive(Clone, Debug, PartialEq)]
pub struct McpTool {
    /// Name as the server knows it.
    pub raw: String,
    /// Name exposed to the model (`mcp__server__tool`).
    pub full: String,
    pub description: String,
    pub schema: Value,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct McpServerView {
    pub id: i64,
    pub name: String,
    pub transport: String,
    pub command: String,
    pub args: Vec<String>,
    pub env_keys: Vec<String>,
    pub url: String,
    pub header_keys: Vec<String>,
    pub enabled: bool,
    pub status: String,
    pub tool_count: usize,
    pub error: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct McpToolView {
    pub name: String,
    pub raw_name: String,
    pub description: String,
}

struct ServerRuntime {
    config: McpConfig,
    status: &'static str,
    error: Option<String>,
    client: Option<Arc<Client>>,
    tools: Vec<McpTool>,
}

/// All configured MCP servers and their live connections.
#[derive(Default)]
pub struct McpHub {
    servers: HashMap<i64, ServerRuntime>,
}

impl McpHub {
    /// Replaces the known configuration; live connections are kept for
    /// servers whose settings did not change.
    pub fn sync_configs(&mut self, configs: Vec<McpConfig>) {
        let mut keep = HashSet::new();
        for config in &configs {
            let unchanged = self.servers.get(&config.id).is_some_and(|runtime| {
                runtime.config.name == config.name
                    && runtime.config.command == config.command
                    && runtime.config.args == config.args
                    && runtime.config.env == config.env
                    && runtime.config.cwd == config.cwd
                    && runtime.config.url == config.url
                    && runtime.config.headers == config.headers
                    && runtime.config.transport == config.transport
                    && runtime.config.enabled == config.enabled
            });
            if unchanged {
                keep.insert(config.id);
            }
        }
        self.servers.retain(|id, _| keep.contains(id));
        for config in configs {
            if self.servers.contains_key(&config.id) {
                continue;
            }
            let status = if config.enabled {
                "disconnected"
            } else {
                "disabled"
            };
            self.servers.insert(
                config.id,
                ServerRuntime {
                    config,
                    status,
                    error: None,
                    client: None,
                    tools: Vec::new(),
                },
            );
        }
    }

    pub fn configs(&self) -> Vec<McpConfig> {
        self.servers.values().map(|runtime| runtime.config.clone()).collect()
    }

    pub async fn connect(
        &mut self,
        id: i64,
        default_cwd: Option<&Path>,
    ) -> Result<(), String> {
        let Some(runtime) = self.servers.get_mut(&id) else {
            return Err("MCP server not found".into());
        };
        if !runtime.config.enabled {
            runtime.status = "disabled";
            runtime.error = Some("This MCP server is disabled".into());
            return Err("This MCP server is disabled".into());
        }
        if runtime.config.transport == "http" {
            runtime.status = "failed";
            runtime.error = Some("HTTP MCP servers are not supported yet".into());
            return Err("HTTP MCP servers are not supported yet".into());
        }
        runtime.status = "connecting";
        runtime.error = None;
        let config = runtime.config.clone();
        let result = Client::connect_stdio(&config, default_cwd).await;
        let Some(runtime) = self.servers.get_mut(&id) else {
            return Ok(());
        };
        match result {
            Ok(client) => {
                let tools = client.list_tools(&config.name).await;
                match tools {
                    Ok(tools) => {
                        runtime.client = Some(Arc::new(client));
                        runtime.tools = tools;
                        runtime.status = "connected";
                        runtime.error = None;
                        Ok(())
                    }
                    Err(error) => {
                        runtime.status = "failed";
                        runtime.error = Some(error.clone());
                        Err(error)
                    }
                }
            }
            Err(error) => {
                runtime.status = "failed";
                runtime.error = Some(error.clone());
                Err(error)
            }
        }
    }

    pub fn disconnect(&mut self, id: i64) {
        if let Some(runtime) = self.servers.get_mut(&id) {
            runtime.client = None;
            runtime.tools.clear();
            runtime.status = if runtime.config.enabled {
                "disconnected"
            } else {
                "disabled"
            };
        }
    }

    /// Tool definitions for every connected server.
    #[must_use]
    pub fn definitions(&self) -> Vec<ToolDefinition> {
        let mut used = HashSet::new();
        let mut definitions = Vec::new();
        for runtime in self.servers.values() {
            if runtime.status != "connected" {
                continue;
            }
            for tool in &runtime.tools {
                if !used.insert(tool.full.clone()) {
                    continue;
                }
                definitions.push(ToolDefinition {
                    name: tool.full.clone(),
                    description: format!("[MCP: {}] {}", runtime.config.name, tool.description),
                    input_schema: tool.schema.clone(),
                });
            }
        }
        definitions
    }

    /// Resolves a model-supplied tool name back to its server and raw tool.
    #[must_use]
    pub fn resolve(&self, full: &str) -> Option<(i64, String)> {
        for (id, runtime) in &self.servers {
            if runtime.status != "connected" {
                continue;
            }
            for tool in &runtime.tools {
                if tool.full == full {
                    return Some((*id, tool.raw.clone()));
                }
            }
        }
        None
    }

    /// Resolves a tool name to its live client so the caller can run the
    /// request without holding the hub lock across the network round trip.
    #[must_use]
    pub(crate) fn client_for(&self, full: &str) -> Option<(Arc<Client>, String)> {
        let (id, raw) = self.resolve(full)?;
        let client = self.servers.get(&id)?.client.clone()?;
        Some((client, raw))
    }

    #[must_use]
    pub fn views(&self) -> Vec<McpServerView> {
        self.servers
            .values()
            .map(|runtime| McpServerView {
                id: runtime.config.id,
                name: runtime.config.name.clone(),
                transport: runtime.config.transport.clone(),
                command: runtime.config.command.clone(),
                args: runtime.config.args.clone(),
                env_keys: runtime
                    .config
                    .env
                    .iter()
                    .map(|(key, _)| key.clone())
                    .collect(),
                url: runtime.config.url.clone(),
                header_keys: runtime
                    .config
                    .headers
                    .iter()
                    .map(|(key, _)| key.clone())
                    .collect(),
                enabled: runtime.config.enabled,
                status: runtime.status.to_owned(),
                tool_count: runtime.tools.len(),
                error: runtime.error.clone(),
            })
            .collect()
    }

    #[must_use]
    pub fn tools(&self, id: i64) -> Vec<McpToolView> {
        self.servers
            .get(&id)
            .map(|runtime| {
                runtime
                    .tools
                    .iter()
                    .map(|tool| McpToolView {
                        name: tool.full.clone(),
                        raw_name: tool.raw.clone(),
                        description: tool.description.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

pub(crate) struct Client {
    stdin: AsyncMutex<ChildStdin>,
    pending: Arc<AsyncMutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>>,
    next_id: AtomicU64,
    stderr_tail: Arc<Mutex<String>>,
    /// Keeping the child alive keeps the process and its pipes alive; closing
    /// the hub drops it and `kill_on_drop` terminates the server.
    _child: Child,
}

impl Client {
    async fn connect_stdio(config: &McpConfig, default_cwd: Option<&Path>) -> Result<Self, String> {
        if config.command.trim().is_empty() {
            return Err("MCP server has no command".into());
        }
        let mut command = Command::new(config.command.trim());
        command
            .args(&config.args)
            .envs(config.env.iter().map(|(key, value)| (key, value)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(cwd) = config.cwd.as_deref().or(default_cwd) {
            command.current_dir(cwd);
        }
        #[cfg(windows)]
        {
            // No console window: the agent starts servers in the background.
            command.creation_flags(0x0800_0000);
        }
        let mut child = command
            .spawn()
            .map_err(|error| format!("failed to start `{}`: {error}", config.command))?;
        let stdin = child.stdin.take().ok_or("MCP server has no stdin")?;
        let stdout = child.stdout.take().ok_or("MCP server has no stdout")?;
        let stderr = child.stderr.take().ok_or("MCP server has no stderr")?;
        let pending: Arc<AsyncMutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>> =
            Arc::new(AsyncMutex::new(HashMap::new()));
        let stderr_tail = Arc::new(Mutex::new(String::new()));

        let reader_pending = Arc::clone(&pending);
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let line = line.trim();
                if line.is_empty() {
                    continue;
                }
                let Ok(value) = serde_json::from_str::<Value>(line) else {
                    continue;
                };
                let Some(id) = value.get("id").and_then(Value::as_u64) else {
                    // Notifications (list_changed, logging) need no reply.
                    continue;
                };
                let sender = reader_pending.lock().await.remove(&id);
                if let Some(sender) = sender {
                    let outcome = match value.get("error") {
                        Some(error) => Err(error_message(error)),
                        None => Ok(value.get("result").cloned().unwrap_or(Value::Null)),
                    };
                    let _ = sender.send(outcome);
                }
            }
            // The process ended: fail every waiting request instead of
            // letting callers hang until their timeout.
            let mut pending = reader_pending.lock().await;
            for (_, sender) in pending.drain() {
                let _ = sender.send(Err("MCP server exited".to_owned()));
            }
        });

        let tail = Arc::clone(&stderr_tail);
        tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            let mut buffer = String::new();
            while let Ok(Some(line)) = lines.next_line().await {
                buffer.push_str(&line);
                buffer.push('\n');
                let chars = buffer.chars().count();
                if chars > 4_000 {
                    buffer = buffer.chars().skip(chars - 2_000).collect();
                }
                // Keep the tail current while the process runs so timeout
                // errors can explain why the server went quiet.
                if let Ok(mut tail) = tail.lock() {
                    tail.clear();
                    tail.push_str(&buffer);
                }
            }
        });

        let client = Self {
            stdin: AsyncMutex::new(stdin),
            pending,
            next_id: AtomicU64::new(1),
            stderr_tail: Arc::clone(&stderr_tail),
            _child: child,
        };
        client
            .request(
                "initialize",
                json!({
                    "protocolVersion": "2025-06-18",
                    "capabilities": {},
                    "clientInfo": { "name": "muxi", "version": env!("CARGO_PKG_VERSION") }
                }),
                INIT_TIMEOUT,
            )
            .await
            .map_err(|error| format!("MCP initialize failed: {error}"))?;
        client
            .notify("notifications/initialized", json!({}))
            .await
            .map_err(|error| format!("MCP handshake failed: {error}"))?;
        Ok(client)
    }

    async fn notify(&self, method: &str, params: Value) -> Result<(), String> {
        let payload = json!({ "jsonrpc": "2.0", "method": method, "params": params });
        let mut stdin = self.stdin.lock().await;
        stdin
            .write_all(format!("{payload}\n").as_bytes())
            .await
            .map_err(|error| format!("cannot write to MCP server: {error}"))?;
        stdin
            .flush()
            .await
            .map_err(|error| format!("cannot flush MCP server: {error}"))
    }

    async fn request(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(id, tx);
        let payload = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let write = async {
            let mut stdin = self.stdin.lock().await;
            stdin
                .write_all(format!("{payload}\n").as_bytes())
                .await
                .map_err(|error| format!("cannot write to MCP server: {error}"))?;
            stdin
                .flush()
                .await
                .map_err(|error| format!("cannot flush MCP server: {error}"))
        };
        if let Err(error) = write.await {
            self.pending.lock().await.remove(&id);
            return Err(error);
        }
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(Ok(value))) => Ok(value),
            Ok(Ok(Err(error))) => Err(error),
            Ok(Err(_)) => Err("MCP server closed the request".to_owned()),
            Err(_) => {
                self.pending.lock().await.remove(&id);
                let tail = self
                    .stderr_tail
                    .lock()
                    .map(|tail| tail.trim().to_owned())
                    .unwrap_or_default();
                if tail.is_empty() {
                    Err(format!("MCP request `{method}` timed out"))
                } else {
                    let chars = tail.chars().count();
                    let tail: String = if chars > 600 {
                        tail.chars().skip(chars - 600).collect()
                    } else {
                        tail
                    };
                    Err(format!("MCP request `{method}` timed out: {tail}"))
                }
            }
        }
    }

    async fn list_tools(&self, server: &str) -> Result<Vec<McpTool>, String> {
        let result = self.request("tools/list", json!({}), LIST_TIMEOUT).await?;
        Ok(parse_tools(&result, server))
    }

    pub(crate) async fn call_tool(&self, raw: &str, input: &Value) -> Result<(String, bool), String> {
        let result = self
            .request(
                "tools/call",
                json!({ "name": raw, "arguments": input }),
                CALL_TIMEOUT,
            )
            .await?;
        let mut text = String::new();
        if let Some(content) = result.get("content").and_then(Value::as_array) {
            for block in content {
                match block.get("type").and_then(Value::as_str) {
                    Some("text") => {
                        if let Some(value) = block.get("text").and_then(Value::as_str) {
                            if !text.is_empty() {
                                text.push('\n');
                            }
                            text.push_str(value);
                        }
                    }
                    Some(kind) => {
                        text.push_str(&format!("[{kind} content omitted]"));
                    }
                    None => {}
                }
            }
        }
        if text.trim().is_empty() {
            text = result.to_string();
        }
        if text.chars().count() > MAX_CALL_OUTPUT {
            text = text.chars().take(MAX_CALL_OUTPUT).collect::<String>();
            text.push_str("\n[output truncated]");
        }
        let is_error = result
            .get("isError")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        Ok((text, is_error))
    }
}

fn error_message(error: &Value) -> String {
    let message = error
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("MCP request failed");
    match error.get("code").and_then(Value::as_i64) {
        Some(code) => format!("{message} (code {code})"),
        None => message.to_owned(),
    }
}

/// Turns a `tools/list` result into exposed tools, capping the count, the
/// description length and the schema size.
fn parse_tools(result: &Value, server: &str) -> Vec<McpTool> {
    let Some(tools) = result.get("tools").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut used = HashSet::new();
    let mut parsed = Vec::new();
    for tool in tools {
        if parsed.len() >= MAX_TOOLS_PER_SERVER {
            break;
        }
        let Some(raw) = tool.get("name").and_then(Value::as_str) else {
            continue;
        };
        let description = tool
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned();
        let mut description = description;
        if description.chars().count() > MAX_TOOL_DESCRIPTION {
            description = description.chars().take(MAX_TOOL_DESCRIPTION).collect();
        }
        if description.is_empty() {
            description = format!("MCP tool `{raw}` from server `{server}`.");
        }
        let schema = tool
            .get("inputSchema")
            .cloned()
            .unwrap_or_else(|| json!({ "type": "object", "properties": {} }));
        if schema.to_string().len() > MAX_TOOL_SCHEMA_BYTES {
            continue;
        }
        let full = tool_name(server, raw, &mut used);
        parsed.push(McpTool {
            raw: raw.to_owned(),
            full,
            description,
            schema,
        });
    }
    parsed
}

/// `mcp__<server>__<tool>`, restricted to the characters providers accept and
/// capped at 64 characters. Collisions get a numeric suffix.
fn tool_name(server: &str, tool: &str, used: &mut HashSet<String>) -> String {
    let base = format!("mcp__{}__{}", sanitize(server), sanitize(tool));
    let mut name = base.chars().take(MAX_TOOL_NAME).collect::<String>();
    let mut suffix = 2;
    while !used.insert(name.clone()) {
        let tail = format!("_{suffix}");
        let keep = MAX_TOOL_NAME - tail.len();
        name = format!("{}{tail}", base.chars().take(keep).collect::<String>());
        suffix += 1;
    }
    name
}

fn sanitize(text: &str) -> String {
    let mut out = String::new();
    for character in text.chars() {
        if character.is_ascii_alphanumeric() || character == '_' || character == '-' {
            out.push(character);
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_').to_owned();
    if trimmed.is_empty() {
        "server".to_owned()
    } else {
        trimmed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_names_are_sanitized_unique_and_bounded() {
        let mut used = HashSet::new();
        assert_eq!(tool_name("fs", "read_file", &mut used), "mcp__fs__read_file");
        assert_eq!(tool_name("fs", "read file", &mut used), "mcp__fs__read_file_2");
        assert_eq!(tool_name("my server!", "x", &mut used), "mcp__my_server__x");
        let long = "a".repeat(120);
        let name = tool_name(&long, &long, &mut used);
        assert!(name.len() <= MAX_TOOL_NAME, "{name}");
        assert_eq!(
            tool_name("srv", "über", &mut used),
            "mcp__srv__ber"
        );
    }

    #[test]
    fn tools_parse_with_caps() {
        let result = json!({
            "tools": [
                { "name": "run", "description": "Runs things", "inputSchema": { "type": "object" } },
                { "name": "run", "description": "Duplicate name" },
                { "description": "no name" },
                { "name": "huge", "inputSchema": { "type": "object", "properties": { "x": "y".repeat(20_000) } } }
            ]
        });
        let tools = parse_tools(&result, "srv");
        assert_eq!(tools.len(), 2);
        assert_eq!(tools[0].full, "mcp__srv__run");
        assert_eq!(tools[1].full, "mcp__srv__run_2");
        assert_eq!(tools[0].description, "Runs things");
        assert_eq!(tools[1].schema, json!({ "type": "object", "properties": {} }));
    }

    #[test]
    fn config_parses_json_fields_and_keeps_secrets_off_views() {
        let record = muxi_store::McpServerRecord {
            id: 3,
            name: "files".into(),
            transport: "stdio".into(),
            command: "npx".into(),
            args: r#"["-y","server-files"]"#.into(),
            env: r#"{"TOKEN":"secret"}"#.into(),
            cwd: String::new(),
            url: String::new(),
            headers: r#"{"Authorization":"Bearer x"}"#.into(),
            enabled: true,
        };
        let config = McpConfig::from_record(&record);
        assert_eq!(config.args, vec!["-y", "server-files"]);
        assert_eq!(config.env, vec![("TOKEN".to_owned(), "secret".to_owned())]);
        assert_eq!(config.cwd, None);
        let mut hub = McpHub::default();
        hub.sync_configs(vec![config]);
        let view = &hub.views()[0];
        assert_eq!(view.env_keys, vec!["TOKEN"]);
        assert_eq!(view.header_keys, vec!["Authorization"]);
        assert!(view.status == "disconnected");
    }

    #[test]
    fn error_messages_include_the_code() {
        let error = json!({ "code": -32601, "message": "Method not found" });
        assert_eq!(error_message(&error), "Method not found (code -32601)");
    }
}
