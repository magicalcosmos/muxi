#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(dead_code)]
mod ccswitch;
#[path = "../../../crates/muxi/src/config.rs"]
mod config;
mod mcp;
mod memory;
#[path = "../../../crates/muxi-tui/src/rewind.rs"]
mod rewind;
mod skills;
mod terminal;
mod tools;
#[cfg(windows)]
mod voice;
#[cfg(target_os = "macos")]
#[path = "voice_macos.rs"]
mod voice;

/// Dictation is backed by the Windows speech recogniser and the macOS Speech
/// framework only; other platforms get a stub so the frontend keeps its
/// button and reports the error.
#[cfg(not(any(windows, target_os = "macos")))]
mod voice {
    #[tauri::command]
    pub async fn voice_listen(_lang: String) -> Result<String, String> {
        Err("unavailable".into())
    }

    #[tauri::command]
    pub fn voice_cancel() {}
}

use calamine::{Data, Reader, open_workbook_auto};
use muxi_provider::{
    Attachment, AttachmentKind, ChatMessage, ChatRole, ContentBlock, MockProvider, Provider,
    ProviderEvent, ProviderRequest, StopReason,
    anthropic::{AnthropicAuthKind, AnthropicConfig, AnthropicProvider},
    tool_markup,
};
use muxi_store::{
    AgentRoute, AgentRouteStore, Conversation, ConversationMessage, ConversationStore, McpServerRecord,
    McpServerStore, RewindStore, StoredAttachment, WorkspaceGroup, WorkspaceProject, WorkspaceStore,
};
use rusqlite::{Connection, OpenFlags, types::ValueRef};
use secrecy::SecretString;
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tauri::{Emitter, Manager, State};
use tokio_util::sync::CancellationToken;

struct AppState {
    inner: Mutex<Inner>,
    db: PathBuf,
    terminals: Arc<terminal::TerminalManager>,
    /// Pending tool approvals in manual mode: tool call id → decision sender.
    tool_gates: Mutex<HashMap<String, tokio::sync::oneshot::Sender<bool>>>,
    /// Configured MCP servers and their live connections.
    mcp: tokio::sync::Mutex<mcp::McpHub>,
    /// Set once the startup connection pass has been scheduled.
    mcp_started: std::sync::atomic::AtomicBool,
    /// Cancels the running turn. The id says which turn owns the slot, so a
    /// late finish cannot clear a newer turn's token.
    turn_cancel: Mutex<Option<(u64, CancellationToken)>>,
    /// Incremented for every turn handed to `send_prompt`.
    turn_seq: std::sync::atomic::AtomicU64,
}
struct Inner {
    workspaces: Vec<WorkspaceGroup>,
    active: Option<usize>,
    busy: bool,
    reads: HashMap<PathBuf, u64>,
    rewind: rewind::RewindLog,
    prompt: Option<String>,
    response: String,
}
#[derive(Serialize)]
struct ProjectView {
    name: String,
    path: String,
}
#[derive(Serialize)]
struct WorkspaceView {
    name: String,
    projects: Vec<ProjectView>,
    active: Option<String>,
}
#[derive(Serialize)]
struct Bootstrap {
    workspaces: Vec<WorkspaceView>,
    active: Option<usize>,
    provider: String,
    model: String,
    models: Vec<ccswitch::ModelOption>,
    routes: Vec<AgentRouteView>,
    conversation: Conversation,
    #[serde(rename = "tokenUsage")]
    token_usage: TokenTotals,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TokenTotals {
    input: u64,
    output: u64,
}
/// Public description of a custom route. The API key stays in the backend and
/// is represented only by `has_key`.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct AgentRouteView {
    id: i64,
    name: String,
    base_url: String,
    model: String,
    auth: String,
    has_key: bool,
}
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct AgentRouteInput {
    id: Option<i64>,
    name: String,
    base_url: String,
    api_key: Option<String>,
    model: String,
    auth: Option<String>,
}
#[derive(Serialize, Clone)]
struct TurnEvent {
    #[serde(rename = "type")]
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    input_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    output_tokens: Option<u64>,
    /// Row id of the assistant message written when a turn completes; the
    /// chat uses it to regenerate that answer later.
    #[serde(skip_serializing_if = "Option::is_none")]
    message_id: Option<i64>,
    /// Payload of `tool_request` / `tool_result` / `tool_denied` events.
    #[serde(skip_serializing_if = "Option::is_none")]
    tool: Option<ToolEvent>,
}
/// One tool call surfaced to the chat UI.
#[derive(Serialize, Clone)]
struct ToolEvent {
    id: String,
    name: String,
    input: serde_json::Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    output: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    is_error: Option<bool>,
    /// True when the call waits for the user's approval before running.
    #[serde(skip_serializing_if = "Option::is_none")]
    requires_approval: Option<bool>,
}
#[derive(Serialize)]
struct RewindItem {
    prompt: String,
    files: Vec<String>,
    message_id: Option<i64>,
}
/// One attachment coming from the webview. Images and PDFs carry base64 in
/// `data`; text files carry their UTF-8 contents.
#[derive(serde::Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
struct AttachmentInput {
    name: String,
    media_type: String,
    kind: String,
    data: String,
}
/// One attachment sent back to the webview when the user picks a file.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct AttachmentView {
    name: String,
    media_type: String,
    kind: String,
    data: String,
}
const MAX_ATTACHMENTS: usize = 8;
const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;
const MAX_DOCUMENT_BYTES: usize = 8 * 1024 * 1024;
const MAX_TEXT_BYTES: usize = 256 * 1024;
const MAX_ATTACHMENT_TOTAL_BYTES: usize = 20 * 1024 * 1024;
/// Upper bound for the user's custom agent instructions; long enough for a
/// detailed persona, short enough not to crowd out the conversation.
const MAX_AGENT_INSTRUCTIONS: usize = 8000;
const MAX_ROUTE_NAME: usize = 60;
const MAX_ROUTE_URL: usize = 500;
const MAX_ROUTE_KEY: usize = 1000;
const MAX_ROUTE_MODEL: usize = 200;
/// Upper bound for a workspace display name.
const MAX_WORKSPACE_NAME: usize = 80;
#[derive(Serialize, Debug, PartialEq, Eq)]
struct GitInfo {
    repo: bool,
    branch: String,
    branches: Vec<String>,
}
#[derive(Serialize, Debug, PartialEq, Eq)]
struct GitChange {
    path: String,
    status: String,
    staged: bool,
    untracked: bool,
}
#[derive(Serialize, Debug, PartialEq, Eq)]
struct GitChanges {
    repo: bool,
    branch: String,
    /// Tracking branch reported by `status -b` (`origin/dev`), empty when the
    /// current branch has no upstream.
    upstream: String,
    files: Vec<GitChange>,
    insertions: u64,
    deletions: u64,
}
#[derive(Serialize, Debug, PartialEq, Eq)]
struct GitCommitEntry {
    hash: String,
    short: String,
    parents: Vec<String>,
    author: String,
    time: i64,
    refs: Vec<String>,
    subject: String,
}
#[derive(Serialize, Debug, PartialEq, Eq)]
struct GitOverview {
    repo: bool,
    branch: String,
    upstream: String,
    files: Vec<GitChange>,
    insertions: u64,
    deletions: u64,
    commits: Vec<GitCommitEntry>,
}
#[derive(Serialize, Debug, PartialEq, Eq)]
struct GitDiff {
    text: String,
    binary: bool,
}
type Result<T> = std::result::Result<T, String>;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn normalize_mode(mode: Option<&str>) -> &'static str {
    match mode {
        Some("plan") => "plan",
        Some("auto") => "auto",
        _ => "manual",
    }
}
/// Workspace modes picked in the top bar. `chat` turns the turn into a pure
/// conversation (no tools at all); `agent` and `programmer` both allow tools
/// and differ only in how much of the IDE UI the webview shows.
fn normalize_app_mode(mode: Option<&str>) -> &'static str {
    match mode {
        Some("chat") => "chat",
        Some("agent") => "agent",
        _ => "programmer",
    }
}
fn mode_instruction(mode: &str) -> &'static str {
    match mode {
        "plan" => {
            "Mode: plan. Do not modify files. Analyze the request and reply with a concrete plan: \
             ordered steps, the files that would change, risks, and open questions. Wait for \
             approval before implementing anything."
        }
        "manual" => {
            "Mode: manual. Work one small step at a time. Before each change, explain exactly what \
             you will do and ask for confirmation, then wait for approval before continuing."
        }
        _ => {
            "Mode: auto. Act autonomously: analyze the request, carry out the necessary changes, \
             and report the result concisely. Make reasonable assumptions rather than asking \
             questions unless you are blocked."
        }
    }
}
/// Conversation-wide instructions sent as the provider `system` prompt.
fn build_system(mode: &str, context: &str, memory: &str, summary: &str, app_mode: &str) -> String {
    let chat = app_mode == "chat";
    let mode_line = if chat {
        "Session mode: chat. This is a conversation-only session: answer questions, \
         explain, and analyze directly in the reply. Do not try to modify files, run \
         commands, or otherwise act on the workspace; if the answer needs information \
         you do not have, tell the user what to provide or check instead."
    } else {
        mode_instruction(mode)
    };
    let tool_rules = if chat || mode == "plan" {
        let reason = if chat { "chat mode" } else { "plan mode" };
        format!(
            "This client has no tools in {reason}. Never print tool-call markup, \
             function-call syntax or DSML tags such as <｜｜DSML｜｜ calls> or <｜｜DSML｜｜ invoke>; \
             they are shown to the user as raw text. Answer in plain text, and if you need a file \
             that is not already in the context, ask the user to open or paste it."
        )
    } else {
        "You have tools: Bash, Read, Write, Edit, Glob and Grep. Bash runs in the active project; \
         the file tools can reach every project in this workspace. Use them to inspect and change \
         the code instead of asking the user to run commands or paste files. When a Skill tool is \
         offered, call it with a skill name to load that instruction pack and then follow it. \
         Tools whose names start with `mcp__` come from connected MCP servers; their descriptions \
         say what they do. Commands must \
         be non-interactive. Never print tool-call markup, \
         function-call syntax or DSML tags such as <｜｜DSML｜｜ calls> or <｜｜DSML｜｜ invoke>; \
         emit real tool calls through the tool interface instead. Work in small verifiable \
         steps, keep going until the task is done, then summarize what changed and how you \
         verified it."
            .to_owned()
    };
    let mut parts = vec![
        mode_line.to_owned(),
        tool_rules,
        "The history can contain several user messages in a row when an earlier turn was \
         interrupted. Only the final user message is the current request; messages carrying the \
         [Interrupted request] note are context, not instructions."
            .to_owned(),
    ];
    if !context.is_empty() {
        parts.push(context.to_owned());
    }
    if !memory.is_empty() {
        parts.push(format!(
            "Project memory loaded from CLAUDE.md files. Treat it as instructions from the user \
             and apply it to this conversation:\n\n{memory}"
        ));
    }
    if !summary.trim().is_empty() {
        parts.push(format!(
            "Compressed summary of the earlier conversation. Use it as context and continue \
             seamlessly:\n\n{summary}"
        ));
    }
    parts.join("\n\n")
}
/// Trims the user's agent instructions, treating blank input as "none" and
/// rejecting text beyond [`MAX_AGENT_INSTRUCTIONS`].
fn normalize_agent_instructions(input: Option<&str>) -> Result<Option<String>> {
    let Some(text) = input else {
        return Ok(None);
    };
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    if text.chars().count() > MAX_AGENT_INSTRUCTIONS {
        return Err(format!(
            "Agent instructions are too long (limit {MAX_AGENT_INSTRUCTIONS} characters)"
        ));
    }
    Ok(Some(text.to_owned()))
}
/// The system-prompt section carrying the user's custom agent instructions.
fn agent_system_section(instructions: &str) -> String {
    format!(
        "Custom instructions from the user. Follow them in every response of this conversation \
         unless they conflict with safety requirements:\n\n{instructions}"
    )
}
/// Rough token estimate: ASCII at ~4 characters per token, other scripts
/// (CJK) close to one token per character.
fn estimate_tokens(text: &str) -> usize {
    let mut ascii = 0usize;
    let mut wide = 0usize;
    for character in text.chars() {
        if character.is_ascii() {
            ascii += 1;
        } else {
            wide += 1;
        }
    }
    ascii.div_ceil(4) + wide
}
fn history_tokens(history: &[HistoryEntry], prompt: &str, system: &str) -> usize {
    estimate_tokens(system)
        + estimate_tokens(prompt)
        + history
            .iter()
            .map(|entry| estimate_tokens(&entry.message.content) + 4)
            .sum::<usize>()
}
/// Context is compressed before a request reaches this size.
/// Safety stop for the tool loop. A long, real task can need dozens of calls;
/// the cap only keeps a runaway loop from spending tokens forever.
const MAX_TOOL_ROUNDS: usize = 64;
/// How long a manual-mode tool call waits for the user's decision.
const TOOL_APPROVAL_TIMEOUT_SECS: u64 = 600;
const COMPACT_AT_TOKENS: usize = 90_000;
/// Recent messages kept verbatim when compressing older ones.
const COMPACT_KEEP_TOKENS: usize = 12_000;
const SUMMARIZE_PROMPT: &str = "Compress the conversation above into a dense briefing for \
     another assistant that will continue the work. Preserve: the user's goals, decisions and \
     constraints, files and projects touched, important code or commands, unresolved problems \
     and the next steps. Omit pleasantries and repetition. Reply with the briefing only.";
/// One stored message waiting to be sent as context, with its row id.
struct HistoryEntry {
    id: i64,
    message: ChatMessage,
}
fn stored_role(role: &str) -> ChatRole {
    if role == "assistant" {
        ChatRole::Assistant
    } else {
        ChatRole::User
    }
}
/// Unsummarized messages of a stored conversation, oldest first.
fn history_entries(conversation: &Conversation) -> Vec<HistoryEntry> {
    let mut entries: Vec<HistoryEntry> = conversation
        .messages
        .iter()
        .filter(|message| message.id > conversation.summary_upto)
        .map(|message| HistoryEntry {
            id: message.id,
            message: ChatMessage {
                role: stored_role(&message.role),
                // Older replies may carry tool-call markup printed as plain
                // text; keep it out of both the request and its summaries.
                content: if message.role == "assistant" {
                    tool_markup::strip(&message.content)
                } else {
                    message.content.clone()
                },
                blocks: stored_blocks(&message.blocks),
                attachments: message
                    .attachments
                    .iter()
                    .map(provider_attachment)
                    .collect(),
            },
        })
        .collect();
    mark_interrupted_requests(&mut entries);
    entries
}
/// Suffix added to user messages whose turn never produced an answer.
const INTERRUPTED_NOTE: &str = "\n\n[Interrupted request: this message never received a reply because \
     the turn was stopped. Keep it as context only; do not execute it unless the latest user \
     message asks for it.]";
/// Flags user messages that never got an answer: a following user message or
/// the end of the stored history means the turn was interrupted (app closed,
/// request failed). Without the flag a model receiving several user messages in
/// a row executes the stale ones instead of the newest prompt.
fn mark_interrupted_requests(entries: &mut [HistoryEntry]) {
    for index in 0..entries.len() {
        if entries[index].message.role != ChatRole::User {
            continue;
        }
        let answered = matches!(
            entries.get(index + 1),
            Some(next) if next.message.role == ChatRole::Assistant
        );
        if !answered {
            entries[index].message.content.push_str(INTERRUPTED_NOTE);
        }
    }
}
/// Parses the tool blocks stored with a message. A damaged or legacy row
/// degrades to plain text rather than failing the whole turn.
fn stored_blocks(raw: &str) -> Vec<ContentBlock> {
    if raw.trim().is_empty() {
        return Vec::new();
    }
    serde_json::from_str::<Vec<ContentBlock>>(raw).unwrap_or_default()
}
/// Splits unsummarized history into `[prefix to summarize][verbatim tail]`.
/// Returns the tail start index and the id of the last summarized message.
/// The tail always begins at a user turn so the provider receives a valid
/// conversation; when everything would be summarized the tail is empty.
fn split_for_compaction(messages: &[HistoryEntry]) -> Option<(usize, i64)> {
    if messages.is_empty() {
        return None;
    }
    let mut start = messages.len();
    let mut kept = 0usize;
    while start > 0 {
        let tokens = estimate_tokens(&messages[start - 1].message.content) + 4;
        if kept + tokens > COMPACT_KEEP_TOKENS && start < messages.len() {
            break;
        }
        kept += tokens;
        start -= 1;
    }
    while start < messages.len() && messages[start].message.role != ChatRole::User {
        start += 1;
    }
    if start == 0 || start >= messages.len() {
        let cutoff = messages.last()?.id;
        return Some((messages.len(), cutoff));
    }
    Some((start, messages[start - 1].id))
}
fn summarize_system(previous: &str) -> String {
    let mut system = "You compress conversations for another assistant. Write a compact, \
                      factual briefing that keeps every detail needed to continue the work."
        .to_owned();
    if !previous.trim().is_empty() {
        system.push_str("\n\nThe conversation was already compressed once. Previous summary:\n\n");
        system.push_str(previous);
    }
    system
}
/// Runs one non-streaming provider turn and collects its text reply.
async fn collect_turn(
    provider: &Arc<dyn Provider>,
    request: ProviderRequest,
    cancel: CancellationToken,
) -> std::result::Result<(String, bool, u64, u64), muxi_provider::ProviderError> {
    let provider = provider.clone();
    let (tx, mut rx) = tokio::sync::mpsc::channel(64);
    let task = tauri::async_runtime::spawn(async move {
        provider.stream_turn(request, tx, cancel).await
    });
    let mut text = String::new();
    let mut finished = false;
    let mut usage_input = 0u64;
    let mut usage_output = 0u64;
    while let Some(event) = rx.recv().await {
        match event {
            ProviderEvent::TextDelta(delta) => text.push_str(&delta),
            ProviderEvent::Usage {
                input_tokens,
                output_tokens,
            } => {
                usage_input = usage_input.max(input_tokens);
                usage_output = usage_output.max(output_tokens);
            }
            ProviderEvent::Finished { .. } => finished = true,
            _ => {}
        }
    }
    task.await.map_err(|error| {
        muxi_provider::ProviderError::Failed(format!("compaction task failed: {error}"))
    })??;
    Ok((text, finished, usage_input, usage_output))
}
const CONTEXT_FILE_LIMIT: usize = 120;
const MAX_PREVIEW_IMAGE_BYTES: u64 = 20 * 1024 * 1024;
const MAX_PREVIEW_OFFICE_BYTES: u64 = 20 * 1024 * 1024;
const MAX_DOCUMENT_XML_BYTES: u64 = 20 * 1024 * 1024;
const DB_PREVIEW_ROWS: usize = 200;
const DB_CELL_CHARS: usize = 400;
const SHEET_PREVIEW_ROWS: usize = 200;
const SHEET_PREVIEW_COLUMNS: usize = 100;
const DOC_PREVIEW_BLOCKS: usize = 2_000;
const DOC_PREVIEW_ROWS: usize = 200;
const DOC_PREVIEW_COLUMNS: usize = 100;
const DOC_MAX_CHARS: usize = 500_000;
const CONTEXT_SKIPPED_DIRS: [&str; 11] = [
    ".git",
    "target",
    "node_modules",
    "dist",
    "build",
    ".next",
    "out",
    ".venv",
    "venv",
    "__pycache__",
    "vendor",
];
fn walk_context(root: &Path, dir: &Path, depth: usize, files: &mut Vec<String>) {
    if depth > 6 || files.len() >= CONTEXT_FILE_LIMIT {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.filter_map(|entry| entry.ok()).collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        if files.len() >= CONTEXT_FILE_LIMIT {
            return;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            if entry
                .file_name()
                .to_str()
                .is_some_and(|name| CONTEXT_SKIPPED_DIRS.contains(&name))
            {
                continue;
            }
            walk_context(root, &entry.path(), depth + 1, files);
        } else if kind.is_file()
            && let Ok(relative) = entry.path().strip_prefix(root)
        {
            files.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
}
fn file_listing(root: &Path) -> String {
    let mut files = Vec::new();
    walk_context(root, root, 0, &mut files);
    let mut listing = String::new();
    for file in &files {
        listing.push_str("- ");
        listing.push_str(file);
        listing.push('\n');
    }
    if files.len() >= CONTEXT_FILE_LIMIT {
        listing.push_str("- ... (listing truncated)\n");
    }
    listing
}
fn workspace_context(active: &Path, projects: &[WorkspaceProject]) -> String {
    let others: Vec<&WorkspaceProject> = projects
        .iter()
        .filter(|project| project.path != active)
        .collect();
    if others.is_empty() {
        return String::new();
    }
    let mut context = format!(
        "Active project: {}\nActive project files:\n{}",
        active.display(),
        file_listing(active)
    );
    context.push_str(
        "\nThe projects below belong to the same workspace and form one product developed \
         together. Consider all of them as one codebase: answer across projects where needed, \
         and name the affected project and file for each change.\n",
    );
    for project in others {
        context.push_str(&format!(
            "\nProject \"{}\" ({}):\n{}",
            project.name,
            project.path.display(),
            file_listing(&project.path)
        ));
    }
    context
}
fn active_group(inner: &Inner) -> Result<&WorkspaceGroup> {
    inner
        .active
        .and_then(|index| inner.workspaces.get(index))
        .ok_or_else(|| "No active workspace".into())
}
fn root(inner: &Inner) -> Result<&Path> {
    active_group(inner)?
        .active()
        .map(|project| project.path.as_path())
        .ok_or_else(|| "No active project".into())
}
fn active_workspace_key(inner: &Inner) -> Result<String> {
    Ok(active_group(inner)?.key())
}
fn other_project_roots(inner: &Inner, active: &Path) -> Result<Vec<PathBuf>> {
    Ok(active_group(inner)?
        .projects
        .iter()
        .filter(|project| project.path != active)
        .map(|project| project.path.clone())
        .collect())
}
fn load_rewind(db: &Path, workspace: &Path) -> rewind::RewindLog {
    let persisted = RewindStore::open(db)
        .and_then(|store| store.load::<rewind::RewindLog>(workspace))
        .ok()
        .flatten()
        .unwrap_or_default();
    let Ok(store) = ConversationStore::open(db) else {
        return persisted;
    };
    let Ok(conversation) = store.load(workspace) else {
        return persisted;
    };
    merge_conversation_checkpoints(persisted, &conversation.messages)
}

/// Older turns may have been stored before checkpoints were persisted. A
/// conversation-only checkpoint is rebuilt for every such user message so
/// right-click rewind stays available on restored history; a persisted
/// checkpoint with the same marker wins and keeps its tracked file changes.
fn merge_conversation_checkpoints(
    persisted: rewind::RewindLog,
    messages: &[ConversationMessage],
) -> rewind::RewindLog {
    let mut entries: Vec<(i64, rewind::Checkpoint)> = persisted
        .into_checkpoints()
        .into_iter()
        .filter_map(|checkpoint| {
            checkpoint
                .conversation_marker()
                .map(|marker| (marker, checkpoint))
        })
        .collect();
    let known: HashSet<i64> = entries.iter().map(|(marker, _)| *marker).collect();
    let mut previous_prompt: Option<String> = None;
    let mut previous_response = String::new();
    for message in messages {
        match message.role.as_str() {
            "assistant" => previous_response = message.content.clone(),
            "user" => {
                if !known.contains(&message.id) {
                    entries.push((
                        message.id,
                        rewind::Checkpoint::conversation_only(
                            &message.content,
                            previous_prompt.clone(),
                            previous_response.clone(),
                            Some(message.id),
                        ),
                    ));
                }
                previous_prompt = Some(message.content.clone());
                previous_response.clear();
            }
            _ => {}
        }
    }
    entries.sort_by_key(|(marker, _)| *marker);
    rewind::RewindLog::from_checkpoints(
        entries
            .into_iter()
            .map(|(_, checkpoint)| checkpoint)
            .collect(),
    )
}
fn save_rewind(db: &Path, workspace: &Path, log: &rewind::RewindLog) {
    if let Ok(store) = RewindStore::open(db) {
        let _ = store.save(workspace, log);
    }
}
fn clear_rewind(db: &Path, workspace: &Path) {
    if let Ok(store) = RewindStore::open(db) {
        let _ = store.clear(workspace);
    }
}
fn resolve_entry(root: &Path, input: &str) -> Result<PathBuf> {
    let input = Path::new(input);
    let path = if input.is_absolute() {
        input.to_path_buf()
    } else {
        root.join(input)
    };
    let canonical = muxi_tools::canonicalize(&path).map_err(err)?;
    let root = muxi_tools::canonicalize(root).map_err(err)?;
    if !canonical.starts_with(root) {
        return Err("Path is outside workspace".into());
    }
    Ok(canonical)
}
fn resolve(root: &Path, input: &str) -> Result<PathBuf> {
    let canonical = resolve_entry(root, input)?;
    if !canonical.is_file() {
        return Err("File is outside workspace or is not a regular file".into());
    }
    Ok(canonical)
}
/// Directory name of a path, falling back to the full path text.
fn path_label(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.to_string_lossy().into_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}
/// Shows a path relative to the workspace project that contains it.
fn relative_to_projects(path: &Path, roots: &[PathBuf]) -> String {
    roots
        .iter()
        .find_map(|root| path.strip_prefix(root).ok())
        .map(|relative| relative.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|| path.to_string_lossy().replace('\\', "/"))
}
/// Opens a file's parent folder in the system file manager, selecting the file
/// when the platform supports it. Directories open themselves.
fn reveal(path: &Path) -> Result<()> {
    #[cfg(target_os = "windows")]
    {
        let mut command = std::process::Command::new("explorer");
        if path.is_dir() {
            command.arg(path);
        } else {
            let mut select = std::ffi::OsString::from("/select,");
            select.push(path.as_os_str());
            command.arg(select);
        }
        command.spawn().map_err(err)?;
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        let mut command = std::process::Command::new("open");
        if path.is_file() {
            command.arg("-R");
        }
        command.arg(path).spawn().map_err(err)?;
        return Ok(());
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let target = if path.is_dir() {
            path.to_path_buf()
        } else {
            path.parent()
                .map_or_else(|| path.to_path_buf(), Path::to_path_buf)
        };
        std::process::Command::new("xdg-open")
            .arg(target)
            .spawn()
            .map_err(err)?;
        return Ok(());
    }
    #[allow(unreachable_code)]
    {
        let _ = path;
        Ok(())
    }
}
/// Opens a file or directory with the operating system's default handler.
fn open_external(path: &Path) -> Result<()> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("rundll32.exe")
            .arg("url.dll,FileProtocolHandler")
            .arg(path)
            .spawn()
            .map_err(err)?;
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(path)
            .spawn()
            .map_err(err)?;
        return Ok(());
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map_err(err)?;
        return Ok(());
    }
    #[allow(unreachable_code)]
    {
        let _ = path;
        Ok(())
    }
}
/// Builds a `git -C <root>` command that never flashes a console window.
/// A GUI process spawning a console program otherwise has Windows allocate a
/// fresh console host for it, which costs hundreds of milliseconds per call.
fn git_at(root: &Path) -> std::process::Command {
    let mut command = std::process::Command::new("git");
    command.arg("-C").arg(root);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command
}
fn git_stdout(root: &Path, args: &[&str]) -> Option<String> {
    let output = git_at(root).args(args).output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}
/// Returns `(prefix, toplevel)` when `root` is inside a work tree. One
/// `rev-parse` invocation replaces three separate ones.
fn git_repo_info(root: &Path) -> Option<(String, String)> {
    let output = git_at(root)
        .args([
            "rev-parse",
            "--is-inside-work-tree",
            "--show-prefix",
            "--show-toplevel",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut lines = text.lines();
    if lines.next()?.trim() != "true" {
        return None;
    }
    Some((
        lines.next().unwrap_or_default().trim().to_owned(),
        lines.next().unwrap_or_default().trim().to_owned(),
    ))
}
fn git_branch_at(root: &Path) -> String {
    git_stdout(root, &["symbolic-ref", "--short", "-q", "HEAD"])
        .or_else(|| git_stdout(root, &["rev-parse", "--short", "HEAD"]))
        .unwrap_or_default()
}
/// Parses the branch name out of the `##` header emitted by `git status -b`.
/// The header looks like `main...origin/main [ahead 1]`, `main`, or
/// `No commits yet on main`; a detached HEAD returns `None`.
fn status_branch(header: &str) -> Option<String> {
    if let Some(name) = header.strip_prefix("No commits yet on ") {
        let name = name.trim();
        return (!name.is_empty()).then(|| name.to_owned());
    }
    if header.starts_with("HEAD (no branch)") {
        return None;
    }
    let name = header.split("...").next().unwrap_or(header);
    let name = name.split(" [").next().unwrap_or(name).trim();
    (!name.is_empty()).then(|| name.to_owned())
}
/// Extracts the tracking branch from a `status -b` header, which looks like
/// `dev...origin/dev [ahead 2]`. Returns an empty string when there is none.
fn status_upstream(header: &str) -> String {
    let Some((_, rest)) = header.split_once("...") else {
        return String::new();
    };
    let name = rest.split(" [").next().unwrap_or(rest).trim();
    if name.is_empty() || name.starts_with("gone") {
        String::new()
    } else {
        name.to_owned()
    }
}
fn git_info_at(root: &Path) -> GitInfo {
    let empty = GitInfo {
        repo: false,
        branch: String::new(),
        branches: Vec::new(),
    };
    if git_repo_info(root).is_none() {
        return empty;
    }
    // `symbolic-ref` fails on a repository without commits, so fall back to
    // the detached commit id.
    let branch = git_branch_at(root);
    let branches = git_stdout(
        root,
        &["for-each-ref", "--format=%(refname:short)", "refs/heads"],
    )
    .map(|text| {
        text.lines()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect()
    })
    .unwrap_or_default();
    GitInfo {
        repo: true,
        branch,
        branches,
    }
}
/// Parses `git status --porcelain=v1 -z` output into repo-relative changes.
/// A path with edits in both the index and the working tree yields two entries.
fn parse_status_z(text: &str) -> Vec<GitChange> {
    let mut files = Vec::new();
    let mut tokens = text.split('\0');
    while let Some(token) = tokens.next() {
        if token.len() < 4 {
            continue;
        }
        let bytes = token.as_bytes();
        let staged = bytes[0] as char;
        let worktree = bytes[1] as char;
        let path = &token[3..];
        if matches!(staged, 'R' | 'C') || matches!(worktree, 'R' | 'C') {
            // Rename and copy records carry the original path as a second entry.
            let _ = tokens.next();
        }
        let mut entry = |is_staged: bool, status: char, untracked: bool| {
            files.push(GitChange {
                path: path.to_owned(),
                status: status.to_string(),
                staged: is_staged,
                untracked,
            });
        };
        if worktree == '?' {
            entry(false, 'U', true);
        } else if staged == 'U' || worktree == 'U' {
            // Unmerged entries are reported once, as an unstaged conflict.
            entry(false, 'U', false);
        } else {
            if staged != ' ' {
                entry(true, staged, false);
            }
            if worktree != ' ' {
                entry(false, worktree, false);
            }
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path).then(b.staged.cmp(&a.staged)));
    files
}
/// Reads a small, non-binary file and reports it as newly added lines.
fn untracked_lines(path: &Path) -> Option<u64> {
    const MAX_UNTRACKED_FILE_BYTES: u64 = 512 * 1024;
    let metadata = std::fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_UNTRACKED_FILE_BYTES {
        return None;
    }
    let data = std::fs::read(path).ok()?;
    if data.iter().take(8000).any(|byte| *byte == 0) {
        return None;
    }
    if data.is_empty() {
        return Some(0);
    }
    let newlines = data.iter().filter(|byte| **byte == b'\n').count() as u64;
    Some(if data.last() == Some(&b'\n') {
        newlines
    } else {
        newlines + 1
    })
}
fn parse_numstat(text: &str) -> (u64, u64) {
    let mut insertions = 0;
    let mut deletions = 0;
    for line in text.lines() {
        let mut parts = line.split('\t');
        if let (Some(added), Some(removed)) = (parts.next(), parts.next()) {
            if let Ok(value) = added.parse::<u64>() {
                insertions += value;
            }
            if let Ok(value) = removed.parse::<u64>() {
                deletions += value;
            }
        }
    }
    (insertions, deletions)
}
fn git_numstat(root: &Path, args: &[&str]) -> Option<(u64, u64)> {
    let output = git_at(root).args(args).output().ok()?;
    output
        .status
        .success()
        .then(|| parse_numstat(&String::from_utf8_lossy(&output.stdout)))
}
fn empty_git_changes() -> GitChanges {
    GitChanges {
        repo: false,
        branch: String::new(),
        upstream: String::new(),
        files: Vec::new(),
        insertions: 0,
        deletions: 0,
    }
}
fn git_changes_at(root: &Path) -> GitChanges {
    let Some((prefix, toplevel)) = git_repo_info(root) else {
        return empty_git_changes();
    };
    git_changes_with_info(root, &prefix, &toplevel)
}
fn git_changes_with_info(root: &Path, prefix: &str, toplevel: &str) -> GitChanges {
    // `status` and `--numstat` are independent; running them concurrently
    // halves the wall clock on Windows, where every git process costs ~90ms.
    let (status_output, tracked) = std::thread::scope(|scope| {
        let status = scope.spawn(|| {
            git_at(root)
                .args([
                    "status",
                    "--porcelain=v1",
                    "-b",
                    "-z",
                    "--untracked-files=all",
                ])
                .output()
                .ok()
        });
        let numstat = scope.spawn(|| {
            git_numstat(root, &["diff", "--numstat", "HEAD"]).or_else(|| {
                let mut total = (0, 0);
                for args in [
                    ["diff", "--numstat"].as_slice(),
                    ["diff", "--cached", "--numstat"].as_slice(),
                ] {
                    if let Some((add, del)) = git_numstat(root, args) {
                        total.0 += add;
                        total.1 += del;
                    }
                }
                Some(total)
            })
        });
        (
            status.join().unwrap_or(None),
            numstat.join().unwrap_or(None),
        )
    });
    let text = match status_output {
        Some(output) if output.status.success() => {
            String::from_utf8_lossy(&output.stdout).into_owned()
        }
        _ => String::new(),
    };
    // `-b` prepends a single NUL-terminated `## branch...` header token.
    let (branch, upstream, rest) = match text.split_once('\0') {
        Some((header, rest)) if header.starts_with("## ") => {
            let header = &header[3..];
            (
                status_branch(header).unwrap_or_default(),
                status_upstream(header),
                rest,
            )
        }
        _ => (String::new(), String::new(), text.as_str()),
    };
    let branch = if branch.is_empty() {
        git_branch_at(root)
    } else {
        branch
    };
    let repo_files = parse_status_z(rest);
    let files = repo_files
        .iter()
        .map(|change| GitChange {
            path: change
                .path
                .strip_prefix(prefix)
                .unwrap_or(&change.path)
                .to_owned(),
            status: change.status.clone(),
            staged: change.staged,
            untracked: change.untracked,
        })
        .collect();
    // Untracked files have no diff entry, so count their lines directly, like
    // GitLens does.
    let (mut insertions, deletions) = tracked.unwrap_or((0, 0));
    if !toplevel.is_empty() {
        let repo_root = Path::new(toplevel);
        let mut scanned = 0usize;
        for change in repo_files.iter().filter(|change| change.status == "U") {
            if scanned >= 200 {
                break;
            }
            scanned += 1;
            if let Some(lines) = untracked_lines(&repo_root.join(&change.path)) {
                insertions += lines;
            }
        }
    }
    GitChanges {
        repo: true,
        branch,
        upstream,
        files,
        insertions,
        deletions,
    }
}
/// Commits requested per graph refresh. VS Code paginates its graph; a fixed
/// window keeps the refresh cost predictable.
const GRAPH_LIMIT: usize = 200;
/// Loads the commit list drawn by the graph. `all` mirrors VS Code's "All
/// branches" range; by default it follows the checked-out branch plus its
/// upstream, like VS Code's "Auto" mode, so unrelated refs such as
/// `origin/main` side branches do not show up.
fn git_log_at(root: &Path, all: bool) -> Vec<GitCommitEntry> {
    let limit = GRAPH_LIMIT.to_string();
    let mut args = vec![
        "log",
        "--topo-order",
        "--decorate=short",
        "--pretty=format:%H%x1f%h%x1f%P%x1f%an%x1f%at%x1f%D%x1f%s%x1e",
        "-n",
        limit.as_str(),
    ];
    let text = if all {
        args.push("--all");
        git_stdout(root, &args)
    } else {
        args.push("HEAD");
        // Adding the upstream brings incoming commits into view. A branch
        // without one makes `@{upstream}` an invalid revision, so fall back
        // to HEAD alone.
        args.push("@{upstream}");
        git_stdout(root, &args).or_else(|| {
            let mut fallback = args.clone();
            fallback.pop();
            git_stdout(root, &fallback)
        })
    };
    let Some(text) = text else {
        return Vec::new();
    };
    text.split('\x1e')
        .filter_map(|record| {
            let record = record.trim_start_matches(['\n', '\r']);
            if record.is_empty() {
                return None;
            }
            let mut fields = record.split('\x1f');
            let hash = fields.next()?.to_owned();
            let short = fields.next()?.to_owned();
            let parents = fields
                .next()?
                .split_whitespace()
                .map(str::to_owned)
                .collect();
            let author = fields.next()?.to_owned();
            let time = fields.next()?.parse::<i64>().ok()?;
            let refs = fields
                .next()?
                .split(", ")
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
                .collect();
            let subject = fields.next().unwrap_or_default().to_owned();
            Some(GitCommitEntry {
                hash,
                short,
                parents,
                author,
                time,
                refs,
                subject,
            })
        })
        .collect()
}
fn git_overview_at(root: &Path, all: bool) -> GitOverview {
    let Some((prefix, toplevel)) = git_repo_info(root) else {
        return GitOverview {
            repo: false,
            branch: String::new(),
            upstream: String::new(),
            files: Vec::new(),
            insertions: 0,
            deletions: 0,
            commits: Vec::new(),
        };
    };
    // The commit log is independent of the working-tree status; overlap them.
    let (changes, commits) = std::thread::scope(|scope| {
        let changes = scope.spawn(|| git_changes_with_info(root, &prefix, &toplevel));
        let commits = scope.spawn(|| git_log_at(root, all));
        (
            changes.join().unwrap_or_else(|_| empty_git_changes()),
            commits.join().unwrap_or_default(),
        )
    });
    GitOverview {
        repo: changes.repo,
        branch: changes.branch,
        upstream: changes.upstream,
        files: changes.files,
        insertions: changes.insertions,
        deletions: changes.deletions,
        commits,
    }
}
/// Normalizes a repo-relative path and rejects anything that could escape it.
fn clean_git_path(path: &str) -> Result<PathBuf> {
    let relative = Path::new(path);
    if path.trim().is_empty() || path.contains('\0') || relative.is_absolute() {
        return Err("Invalid file path".into());
    }
    let mut clean = PathBuf::new();
    for component in relative.components() {
        match component {
            std::path::Component::Normal(part) => clean.push(part),
            std::path::Component::CurDir => {}
            _ => return Err("Invalid file path".into()),
        }
    }
    if clean.as_os_str().is_empty() {
        return Err("Invalid file path".into());
    }
    Ok(clean)
}
fn git_path_command(root: &Path, args: &[&str], path: &Path) -> Result<()> {
    let output = git_at(root)
        .args(args)
        .arg("--")
        .arg(path)
        .output()
        .map_err(err)?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let message = stderr.trim();
    Err(if message.is_empty() {
        "Git command failed".to_owned()
    } else {
        message.chars().take(2000).collect()
    })
}
fn git_stage_at(root: &Path, path: &str) -> Result<()> {
    let relative = clean_git_path(path)?;
    git_path_command(root, &["add"], &relative)
}
fn git_unstage_at(root: &Path, path: &str) -> Result<()> {
    let relative = clean_git_path(path)?;
    if git_path_command(root, &["restore", "--staged"], &relative).is_ok() {
        return Ok(());
    }
    // `restore --staged` needs a HEAD commit; fall back for a fresh repository.
    git_path_command(
        root,
        &["rm", "--cached", "-r", "-q", "-f", "--ignore-unmatch"],
        &relative,
    )
}
/// Sends a newly added file back to the untracked list: the index entry is
/// dropped while the working copy stays on disk, so the file shows up under
/// "Unversioned Files" again. Files that already exist in HEAD are refused,
/// because dropping their index entry would stage a deletion instead of
/// producing an untracked file.
fn git_rollback_at(root: &Path, path: &str) -> Result<()> {
    let relative = clean_git_path(path)?;
    let relative_text = relative.to_string_lossy();
    let in_head = git_stdout(
        root,
        &["ls-tree", "-r", "--name-only", "HEAD", "--", &relative_text],
    )
    .is_some_and(|names| !names.is_empty());
    if in_head {
        return Err("Only newly added files can be rolled back".into());
    }
    git_path_command(root, &["rm", "--cached", "-q", "--ignore-unmatch"], &relative)
}
fn git_discard_at(root: &Path, path: &str, untracked: bool, staged: bool) -> Result<()> {
    let relative = clean_git_path(path)?;
    if untracked {
        // Only delete files Git does not track, even if the caller says otherwise.
        let tracked = git_at(root)
            .args(["ls-files", "--error-unmatch"])
            .arg("--")
            .arg(&relative)
            .output()
            .map_err(err)?;
        if tracked.status.success() {
            return Err("File is tracked".into());
        }
        let full = root.join(&relative);
        let metadata = std::fs::symlink_metadata(&full).map_err(err)?;
        if metadata.is_dir() {
            return std::fs::remove_dir_all(&full).map_err(err);
        }
        return std::fs::remove_file(&full).map_err(err);
    }
    if staged {
        git_path_command(root, &["restore", "--staged", "--worktree"], &relative)
    } else {
        git_path_command(root, &["restore", "--worktree"], &relative)
    }
}
fn git_command(root: &Path, args: &[&str]) -> Result<()> {
    let output = git_at(root).args(args).output().map_err(err)?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let message = stderr.trim();
    Err(if message.is_empty() {
        "Git command failed".to_owned()
    } else {
        message.chars().take(2000).collect()
    })
}
fn git_stage_all_at(root: &Path) -> Result<()> {
    git_command(root, &["add", "--", "."])
}
fn git_unstage_all_at(root: &Path) -> Result<()> {
    if git_command(root, &["restore", "--staged", "--", "."]).is_ok() {
        return Ok(());
    }
    git_command(
        root,
        &[
            "rm",
            "--cached",
            "-r",
            "-q",
            "-f",
            "--ignore-unmatch",
            "--",
            ".",
        ],
    )
}
fn git_discard_all_at(root: &Path) -> Result<()> {
    // Restore tracked files from the index, then delete untracked files; the
    // pathspec keeps both limited to the project folder.
    git_command(root, &["restore", "--worktree", "--", "."])?;
    git_command(root, &["clean", "-fd", "--", "."])
}
fn git_stash_at(root: &Path) -> Result<()> {
    git_command(
        root,
        &[
            "stash",
            "push",
            "--include-untracked",
            "-m",
            "muxi: stash",
            "--",
            ".",
        ],
    )
}
fn git_diff_command(
    root: &Path,
    relative: &Path,
    extra: &[&str],
    context: Option<u32>,
) -> Result<String> {
    let mut command = git_at(root);
    command.args(["diff", "--no-color", "--no-ext-diff"]);
    if let Some(lines) = context {
        command.arg(format!("-U{lines}"));
    }
    let output = command
        .args(extra)
        .arg("--")
        .arg(relative)
        .output()
        .map_err(err)?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let message = stderr.trim();
        return Err(if message.is_empty() {
            "Git command failed".to_owned()
        } else {
            message.chars().take(2000).collect()
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn finish_git_diff(mut text: String) -> GitDiff {
    let binary = text.contains("Binary files ") || text.contains("GIT binary patch");
    if text.chars().count() > 2_000_000 {
        text = text.chars().take(2_000_000).collect();
    }
    GitDiff { text, binary }
}

/// Presents an untracked file as a new-file diff; returns `None` when the file
/// is tracked or cannot be read.
fn untracked_git_diff(root: &Path, relative: &Path) -> Result<Option<GitDiff>> {
    let tracked = git_at(root)
        .args(["ls-files", "--error-unmatch"])
        .arg("--")
        .arg(relative)
        .output()
        .map_err(err)?;
    if tracked.status.success() {
        return Ok(None);
    }
    let full = root.join(relative);
    let Ok(data) = std::fs::read(&full) else {
        return Ok(None);
    };
    if data.iter().take(8000).any(|byte| *byte == 0) {
        return Ok(Some(GitDiff {
            text: String::new(),
            binary: true,
        }));
    }
    let content = String::from_utf8_lossy(&data);
    let lines: Vec<&str> = content.lines().collect();
    let name = relative.to_string_lossy().replace('\\', "/");
    let mut diff = format!(
        "diff --git a/{name} b/{name}\nnew file mode 100644\n--- /dev/null\n+++ b/{name}\n@@ -0,0 +1,{} @@\n",
        lines.len()
    );
    for line in &lines {
        diff.push('+');
        diff.push_str(line);
        diff.push('\n');
    }
    if !content.is_empty() && !content.ends_with('\n') {
        diff.push_str("\\ No newline at end of file\n");
    }
    Ok(Some(finish_git_diff(diff)))
}

fn git_diff_at(root: &Path, path: &str, staged: bool) -> Result<GitDiff> {
    let relative = clean_git_path(path)?;
    let text = git_diff_command(
        root,
        &relative,
        if staged { &["--cached"] } else { &[] },
        None,
    )?;
    if text.is_empty() && !staged {
        if let Some(diff) = untracked_git_diff(root, &relative)? {
            return Ok(diff);
        }
    }
    Ok(finish_git_diff(text))
}

/// Full-context diff used by the side-by-side commit viewer. `base` is either
/// `head` (working tree versus HEAD, staged and unstaged changes together) or
/// `index` (index versus HEAD).
fn git_diff_full_at(root: &Path, path: &str, base: &str) -> Result<GitDiff> {
    let relative = clean_git_path(path)?;
    let extra: &[&str] = if base == "index" { &["--cached"] } else { &["HEAD"] };
    let text = git_diff_command(root, &relative, extra, Some(1_000_000))?;
    if text.is_empty() && base != "index" {
        if let Some(diff) = untracked_git_diff(root, &relative)? {
            return Ok(diff);
        }
    }
    Ok(finish_git_diff(text))
}

/// Splits text into lines and reports whether it ended with a newline. The
/// returned slices keep their `\r` for CRLF files so re-joining with `\n`
/// reproduces the original encoding.
fn split_file_lines(text: &str) -> (Vec<&str>, bool) {
    if text.is_empty() {
        return (Vec::new(), false);
    }
    let trailing_newline = text.ends_with('\n');
    let body = if trailing_newline {
        &text[..text.len() - 1]
    } else {
        text
    };
    (body.split('\n').collect(), trailing_newline)
}

/// Reverts a single change block shown by the side-by-side commit viewer by
/// replacing the working-tree lines with their HEAD counterparts. `old_start`
/// is 1-based and only meaningful when `old_count > 0`; `new_start` is the
/// 0-based index of the block in the working file.
fn git_revert_block_at(
    root: &Path,
    path: &str,
    old_start: u32,
    old_count: u32,
    new_start: u32,
    new_count: u32,
) -> Result<()> {
    let relative = clean_git_path(path)?;
    let target = root.join(&relative);
    let metadata = std::fs::metadata(&target).map_err(err)?;
    if !metadata.is_file() {
        return Err("Only regular files can be reverted".to_owned());
    }
    if metadata.len() > 10 * 1024 * 1024 {
        return Err("File is too large to revert".to_owned());
    }
    let working = std::fs::read_to_string(&target).map_err(err)?;
    let spec = format!("HEAD:{}", relative.to_string_lossy().replace('\\', "/"));
    let head_output = git_at(root)
        .args(["show", &spec])
        .output()
        .map_err(err)?;
    let head = if head_output.status.success() {
        String::from_utf8_lossy(&head_output.stdout).into_owned()
    } else {
        // No HEAD revision yet (initial commit) or the file is untracked;
        // reverting an addition then simply removes the added lines.
        String::new()
    };
    let (working_lines, trailing_newline) = split_file_lines(&working);
    let (head_lines, _) = split_file_lines(&head);
    let old_start = old_start as usize;
    let old_count = old_count as usize;
    let new_start = new_start as usize;
    let new_count = new_count as usize;
    if new_start + new_count > working_lines.len() {
        return Err("The change is no longer present".to_owned());
    }
    if old_count > 0 && (old_start == 0 || old_start - 1 + old_count > head_lines.len()) {
        return Err("The change no longer matches HEAD".to_owned());
    }
    let mut lines = Vec::with_capacity(working_lines.len() + old_count);
    lines.extend_from_slice(&working_lines[..new_start]);
    if old_count > 0 {
        let first = old_start - 1;
        lines.extend_from_slice(&head_lines[first..first + old_count]);
    }
    lines.extend_from_slice(&working_lines[new_start + new_count..]);
    let mut updated = lines.join("\n");
    if trailing_newline && !updated.is_empty() {
        updated.push('\n');
    }
    std::fs::write(&target, updated).map_err(err)?;
    Ok(())
}
fn agent_route_views(routes: &[AgentRoute]) -> Vec<AgentRouteView> {
    routes
        .iter()
        .map(|route| AgentRouteView {
            id: route.id,
            name: route.name.clone(),
            base_url: route.base_url.clone(),
            model: route.model.clone(),
            auth: route.auth.clone(),
            has_key: !route.api_key.is_empty(),
        })
        .collect()
}

fn agent_route_models(routes: &[AgentRoute]) -> Vec<ccswitch::ModelOption> {
    routes
        .iter()
        .map(|route| ccswitch::ModelOption {
            id: format!("route:{}", route.id),
            name: route.name.clone(),
            model: route.model.clone(),
        })
        .collect()
}

fn route_auth_kind(auth: &str) -> AnthropicAuthKind {
    match auth {
        "api_key" => AnthropicAuthKind::ApiKey,
        _ => AnthropicAuthKind::Bearer,
    }
}

fn route_field(value: &str, field: &str, max: usize) -> Result<String> {
    let value = value.trim();
    if value.is_empty() {
        return Err(format!("{field} is required"));
    }
    if value.chars().count() > max {
        return Err(format!("{field} is too long"));
    }
    Ok(value.to_owned())
}

/// Keeps room for the `/v1/messages` path the Anthropic client appends, so a
/// pasted full endpoint or an `/v1` base URL still works.
fn normalize_route_url(raw: &str) -> Result<String> {
    let value = raw.trim().trim_end_matches('/');
    let lower = value.to_ascii_lowercase();
    let without_suffix = if lower.ends_with("/v1/messages") {
        value[..value.len() - "/v1/messages".len()].to_owned()
    } else if lower.ends_with("/v1") {
        value[..value.len() - "/v1".len()].to_owned()
    } else {
        value.to_owned()
    };
    let base = without_suffix.trim_end_matches('/');
    let lower = base.to_ascii_lowercase();
    let scheme_len = if lower.starts_with("https://") {
        8
    } else if lower.starts_with("http://") {
        7
    } else {
        return Err("Route URL must start with http:// or https://".into());
    };
    if base.len() <= scheme_len || base[scheme_len..].trim_matches('/').is_empty() {
        return Err("Route URL is invalid".into());
    }
    if base.len() > MAX_ROUTE_URL {
        return Err("Route URL is too long".into());
    }
    Ok(base.to_owned())
}

fn route_provider(route: AgentRoute) -> (Arc<dyn Provider>, String, String) {
    let model = route.model.clone();
    let provider = AnthropicProvider::new(
        AnthropicConfig::new(SecretString::from(route.api_key), model.clone())
            .with_base_url(route.base_url)
            .with_auth_kind(route_auth_kind(&route.auth)),
    );
    (Arc::new(provider), "anthropic".into(), model)
}

/// Builds the provider for one request. `selected` is a CC Switch provider id
/// or a custom `route:<id>` chosen in the model picker; when it is empty the
/// normal Muxi configuration is used. Credentials are resolved in the backend
/// and never cross the IPC boundary.
fn provider(
    root: &Path,
    db: &Path,
    selected: Option<&str>,
) -> Result<(Arc<dyn Provider>, String, String)> {
    if let Some(id) = selected
        .map(str::trim)
        .filter(|id| !id.is_empty() && *id != "default")
    {
        if let Some(route_id) = id.strip_prefix("route:") {
            let route_id = route_id
                .parse::<i64>()
                .map_err(|_| "The selected model is no longer available")?;
            let route = AgentRouteStore::open(db)
                .map_err(err)?
                .get(route_id)
                .map_err(err)?
                .ok_or("The selected model is no longer available")?;
            return Ok(route_provider(route));
        }
        let Some(cc) = ccswitch::resolve(id) else {
            return Err("The selected model is no longer available".into());
        };
        let p = AnthropicProvider::new(
            AnthropicConfig::new(cc.token, cc.model.clone())
                .with_base_url(cc.base_url)
                .with_auth_kind(cc.auth_kind),
        );
        return Ok((Arc::new(p), "anthropic".into(), cc.model));
    }
    match config::load(root).map_err(err)? {
        config::ResolvedProvider::Mock => {
            Ok((Arc::new(MockProvider::default()), "mock".into(), "-".into()))
        }
        config::ResolvedProvider::Anthropic {
            model,
            base_url,
            api_key,
            auth_kind,
        } => {
            let p = AnthropicProvider::new(
                AnthropicConfig::new(api_key, model.clone())
                    .with_base_url(base_url)
                    .with_auth_kind(auth_kind),
            );
            Ok((Arc::new(p), "anthropic".into(), model))
        }
    }
}
#[tauri::command(async)]
fn bootstrap(app: tauri::AppHandle, state: State<'_, AppState>) -> Result<Bootstrap> {
    let inner = state.inner.lock().map_err(err)?;
    let workspaces = inner
        .workspaces
        .iter()
        .map(|group| WorkspaceView {
            name: group.name.clone(),
            projects: group
                .projects
                .iter()
                .map(|project| ProjectView {
                    name: project.name.clone(),
                    path: project.path.to_string_lossy().into_owned(),
                })
                .collect(),
            active: group
                .active()
                .map(|project| project.path.to_string_lossy().into_owned()),
        })
        .collect();
    let (label, model) = match root(&inner) {
        Ok(r) => {
            let (_, l, m) = provider(r, &state.db, None)?;
            (l, m)
        }
        Err(_) => ("mock".into(), "-".into()),
    };
    let routes = AgentRouteStore::open(&state.db)
        .and_then(|store| store.list())
        .map_err(err)?;
    let mut models = ccswitch::options();
    models.extend(agent_route_models(&routes));
    let mut conversation = match active_group(&inner) {
        Ok(group) => ConversationStore::open(&state.db)
            .and_then(|store| store.load(Path::new(&group.key())))
            .map_err(err)?,
        Err(_) => Conversation::default(),
    };
    // Strip tool-call markup that older versions stored verbatim.
    for message in &mut conversation.messages {
        if message.role == "assistant" {
            message.content = tool_markup::strip(&message.content);
        }
    }
    conversation.summary = tool_markup::strip(&conversation.summary);
    let token_usage = ConversationStore::open(&state.db)
        .and_then(|store| store.token_totals())
        .map(|(input, output)| TokenTotals { input, output })
        .unwrap_or(TokenTotals {
            input: 0,
            output: 0,
        });
    let active_index = inner.active;
    drop(inner);
    // Connect the configured MCP servers once, in the background, so the
    // first prompt already sees their tools.
    if !state
        .mcp_started
        .swap(true, std::sync::atomic::Ordering::SeqCst)
    {
        let handle = app.clone();
        tauri::async_runtime::spawn(connect_mcp_on_startup(handle));
    }
    Ok(Bootstrap {
        workspaces,
        active: active_index,
        provider: label,
        model,
        models,
        routes: agent_route_views(&routes),
        conversation,
        token_usage,
    })
}
#[tauri::command]
fn token_usage(state: State<'_, AppState>) -> Result<TokenTotals> {
    let (input, output) = ConversationStore::open(&state.db)
        .and_then(|store| store.token_totals())
        .map_err(err)?;
    Ok(TokenTotals { input, output })
}
#[tauri::command]
fn agent_routes(state: State<'_, AppState>) -> Result<Vec<AgentRouteView>> {
    let routes = AgentRouteStore::open(&state.db)
        .and_then(|store| store.list())
        .map_err(err)?;
    Ok(agent_route_views(&routes))
}

#[tauri::command]
fn save_agent_route(
    state: State<'_, AppState>,
    route: AgentRouteInput,
) -> Result<Vec<AgentRouteView>> {
    let name = route_field(&route.name, "Route name", MAX_ROUTE_NAME)?;
    let base_url = normalize_route_url(&route.base_url)?;
    let model = route_field(&route.model, "Model name", MAX_ROUTE_MODEL)?;
    let api_key = route.api_key.unwrap_or_default().trim().to_owned();
    if api_key.chars().count() > MAX_ROUTE_KEY {
        return Err("API key is too long".into());
    }
    let auth = match route.auth.as_deref().unwrap_or("bearer") {
        "bearer" => "bearer",
        "api_key" => "api_key",
        _ => return Err("Unknown route authentication".into()),
    };
    let store = AgentRouteStore::open(&state.db).map_err(err)?;
    match route.id {
        Some(id) => {
            let key = (!api_key.is_empty()).then_some(api_key.as_str());
            if !store
                .update(id, &name, &base_url, key, &model, auth)
                .map_err(err)?
            {
                return Err("Route not found".into());
            }
        }
        None => {
            if api_key.is_empty() {
                return Err("API key is required".into());
            }
            store
                .insert(&name, &base_url, &api_key, &model, auth)
                .map_err(err)?;
        }
    }
    let routes = store.list().map_err(err)?;
    Ok(agent_route_views(&routes))
}

#[tauri::command]
fn delete_agent_route(state: State<'_, AppState>, id: i64) -> Result<Vec<AgentRouteView>> {
    let store = AgentRouteStore::open(&state.db).map_err(err)?;
    store.delete(id).map_err(err)?;
    let routes = store.list().map_err(err)?;
    Ok(agent_route_views(&routes))
}

// --- Skills ---------------------------------------------------------------

/// Roots of the active workspace, used to discover project skills.
fn skill_roots(state: &AppState) -> Result<(PathBuf, Vec<PathBuf>)> {
    let inner = state.inner.lock().map_err(err)?;
    let root = root(&inner)?.to_path_buf();
    let linked = other_project_roots(&inner, &root)?;
    Ok((root, linked))
}

#[tauri::command]
fn skills_list(state: State<'_, AppState>) -> Result<Vec<skills::SkillView>> {
    let (root, linked) = skill_roots(&state)?;
    Ok(skills::Skills::discover(&root, &linked).views())
}

#[tauri::command]
fn skills_create(name: String, description: String) -> Result<skills::SkillView> {
    skills::create(&name, &description)
}

/// Opens the skill's `SKILL.md` in the default editor.
#[tauri::command]
fn skills_open(state: State<'_, AppState>, name: String) -> Result<()> {
    let (root, linked) = skill_roots(&state)?;
    open_skill(&skills::Skills::discover(&root, &linked), &name, false)
}

/// Shows the skill directory in the system file manager.
#[tauri::command]
fn skills_reveal(state: State<'_, AppState>, name: String) -> Result<()> {
    let (root, linked) = skill_roots(&state)?;
    open_skill(&skills::Skills::discover(&root, &linked), &name, true)
}

fn open_skill(skills: &skills::Skills, name: &str, directory: bool) -> Result<()> {
    let view = skills
        .views()
        .into_iter()
        .find(|view| view.name == name)
        .ok_or("Skill not found")?;
    if directory {
        reveal(Path::new(&view.directory))
    } else {
        open_external(Path::new(&view.file))
    }
}

// --- MCP ------------------------------------------------------------------

const MAX_MCP_NAME: usize = 60;
const MAX_MCP_ARGUMENTS: usize = 16;
const MAX_MCP_ARGUMENT_CHARS: usize = 500;
const MAX_MCP_PAIRS: usize = 32;

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct McpServerInput {
    id: Option<i64>,
    name: String,
    transport: Option<String>,
    command: Option<String>,
    args: Option<Vec<String>>,
    /// Key → value. An empty value keeps the stored secret for that key.
    env: Option<std::collections::BTreeMap<String, String>>,
    cwd: Option<String>,
    url: Option<String>,
    headers: Option<std::collections::BTreeMap<String, String>>,
    enabled: Option<bool>,
}

fn mcp_configs(db: &Path) -> Result<Vec<mcp::McpConfig>> {
    let store = McpServerStore::open(db).map_err(err)?;
    let records = store.list().map_err(err)?;
    Ok(records.iter().map(mcp::McpConfig::from_record).collect())
}

/// Builds the stored key/value list from the form. Empty values keep the
/// existing secret so the UI never has to send it back.
fn merge_pairs(
    existing: &[(String, String)],
    input: Option<std::collections::BTreeMap<String, String>>,
) -> Vec<(String, String)> {
    let Some(input) = input else {
        return existing.to_vec();
    };
    input
        .into_iter()
        .filter_map(|(key, value)| {
            let key = key.trim().to_owned();
            if key.is_empty() {
                return None;
            }
            let value = if value.is_empty() {
                existing
                    .iter()
                    .find(|(stored, _)| *stored == key)
                    .map(|(_, stored)| stored.clone())
                    .unwrap_or_default()
            } else {
                value
            };
            Some((key, value))
        })
        .take(MAX_MCP_PAIRS)
        .collect()
}

fn pairs_json(pairs: &[(String, String)]) -> String {
    let map: std::collections::BTreeMap<&str, &str> = pairs
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    serde_json::to_string(&map).unwrap_or_else(|_| "{}".to_owned())
}

/// The active project root, used as the default working directory for MCP
/// servers that do not pin one.
fn active_root_path(state: &AppState) -> Option<PathBuf> {
    let inner = state.inner.lock().ok()?;
    root(&inner).ok().map(Path::to_path_buf)
}

#[tauri::command(async)]
async fn mcp_servers(state: State<'_, AppState>) -> Result<Vec<mcp::McpServerView>> {
    let configs = mcp_configs(&state.db)?;
    let mut hub = state.mcp.lock().await;
    hub.sync_configs(configs);
    Ok(hub.views())
}

#[tauri::command(async)]
async fn mcp_save_server(
    state: State<'_, AppState>,
    server: McpServerInput,
) -> Result<Vec<mcp::McpServerView>> {
    let name = server.name.trim().to_owned();
    if name.is_empty() {
        return Err("MCP server name is empty".into());
    }
    if name.chars().count() > MAX_MCP_NAME {
        return Err(format!(
            "MCP server name is too long (limit {MAX_MCP_NAME} characters)"
        ));
    }
    let transport = match server.transport.as_deref().unwrap_or("stdio") {
        "stdio" => "stdio",
        "http" => "http",
        _ => return Err("Unknown MCP transport".into()),
    };
    let args = server.args.unwrap_or_default();
    if args.len() > MAX_MCP_ARGUMENTS {
        return Err(format!(
            "Too many arguments (limit {MAX_MCP_ARGUMENTS})"
        ));
    }
    if args.iter().any(|arg| arg.chars().count() > MAX_MCP_ARGUMENT_CHARS) {
        return Err("An argument is too long".into());
    }
    let store = McpServerStore::open(&state.db).map_err(err)?;
    let existing = match server.id {
        Some(id) => Some(store.get(id).map_err(err)?.ok_or("MCP server not found")?),
        None => None,
    };
    let existing_env = existing
        .as_ref()
        .map(|record| mcp::McpConfig::from_record(record).env)
        .unwrap_or_default();
    let existing_headers = existing
        .as_ref()
        .map(|record| mcp::McpConfig::from_record(record).headers)
        .unwrap_or_default();
    let env = merge_pairs(&existing_env, server.env);
    let headers = merge_pairs(&existing_headers, server.headers);
    let record = McpServerRecord {
        id: server.id.unwrap_or(0),
        name: name.clone(),
        transport: transport.to_owned(),
        command: server.command.unwrap_or_default().trim().to_owned(),
        args: serde_json::to_string(&args).unwrap_or_else(|_| "[]".to_owned()),
        env: pairs_json(&env),
        cwd: server.cwd.unwrap_or_default().trim().to_owned(),
        url: server.url.unwrap_or_default().trim().to_owned(),
        headers: pairs_json(&headers),
        enabled: server.enabled.unwrap_or(true),
    };
    let id = match server.id {
        Some(id) => {
            if !store.update(&record).map_err(err)? {
                return Err("MCP server not found".into());
            }
            id
        }
        None => store.insert(&record).map_err(|error| {
            if error.to_string().contains("UNIQUE") {
                format!("An MCP server named `{name}` already exists")
            } else {
                err(error)
            }
        })?,
    };
    let configs = mcp_configs(&state.db)?;
    let cwd = active_root_path(&state);
    let mut hub = state.mcp.lock().await;
    hub.sync_configs(configs);
    if record.enabled {
        let _ = hub.connect(id, cwd.as_deref()).await;
    } else {
        hub.disconnect(id);
    }
    Ok(hub.views())
}

#[tauri::command(async)]
async fn mcp_delete_server(
    state: State<'_, AppState>,
    id: i64,
) -> Result<Vec<mcp::McpServerView>> {
    let store = McpServerStore::open(&state.db).map_err(err)?;
    store.delete(id).map_err(err)?;
    let configs = mcp_configs(&state.db)?;
    let mut hub = state.mcp.lock().await;
    hub.disconnect(id);
    hub.sync_configs(configs);
    Ok(hub.views())
}

#[tauri::command(async)]
async fn mcp_connect(state: State<'_, AppState>, id: i64) -> Result<Vec<mcp::McpServerView>> {
    let configs = mcp_configs(&state.db)?;
    let cwd = active_root_path(&state);
    let mut hub = state.mcp.lock().await;
    hub.sync_configs(configs);
    let _ = hub.connect(id, cwd.as_deref()).await;
    Ok(hub.views())
}

#[tauri::command(async)]
async fn mcp_disconnect(state: State<'_, AppState>, id: i64) -> Result<Vec<mcp::McpServerView>> {
    let mut hub = state.mcp.lock().await;
    hub.disconnect(id);
    Ok(hub.views())
}

#[tauri::command(async)]
async fn mcp_tools(state: State<'_, AppState>, id: i64) -> Result<Vec<mcp::McpToolView>> {
    let hub = state.mcp.lock().await;
    Ok(hub.tools(id))
}

/// Connects the enabled servers in the background at startup so the first
/// prompt already sees their tools.
async fn connect_mcp_on_startup(app: tauri::AppHandle) {
    let state = app.state::<AppState>();
    let Ok(configs) = mcp_configs(&state.db) else {
        return;
    };
    let cwd = active_root_path(&state);
    let ids: Vec<i64> = configs
        .iter()
        .filter(|config| config.enabled)
        .map(|config| config.id)
        .collect();
    {
        let mut hub = state.mcp.lock().await;
        hub.sync_configs(configs);
    }
    for id in ids {
        let mut hub = state.mcp.lock().await;
        let _ = hub.connect(id, cwd.as_deref()).await;
        let views = hub.views();
        drop(hub);
        let _ = app.emit("mcp-status", views);
    }
}

#[tauri::command]
fn create_workspace(state: State<'_, AppState>, name: String) -> Result<()> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Workspace name is empty".into());
    }
    if name.chars().count() > MAX_WORKSPACE_NAME {
        return Err(format!(
            "Workspace name is too long (limit {MAX_WORKSPACE_NAME} characters)"
        ));
    }
    let mut inner = state.inner.lock().map_err(err)?;
    if inner.busy {
        return Err("A request is in progress".into());
    }
    let store = WorkspaceStore::open(&state.db).map_err(err)?;
    let id = store.create_group(name).map_err(err)?;
    let groups = store.groups().map_err(err)?;
    let index = groups
        .iter()
        .position(|group| group.id == id)
        .ok_or("Created workspace is missing")?;
    inner.workspaces = groups;
    inner.active = Some(index);
    inner.reads.clear();
    inner.rewind = Default::default();
    inner.prompt = None;
    inner.response.clear();
    Ok(())
}
#[tauri::command]
fn delete_workspace(state: State<'_, AppState>, index: usize) -> Result<()> {
    let mut inner = state.inner.lock().map_err(err)?;
    if inner.busy {
        return Err("A request is in progress".into());
    }
    let group = inner
        .workspaces
        .get(index)
        .ok_or("Invalid workspace index")?
        .clone();
    let previous_active = inner.active;
    let store = WorkspaceStore::open(&state.db).map_err(err)?;
    store.delete_group(group.id).map_err(err)?;
    inner.workspaces = store.groups().map_err(err)?;
    let active = match previous_active {
        Some(current) if current == index => {
            if inner.workspaces.is_empty() {
                None
            } else if index < inner.workspaces.len() {
                Some(index)
            } else {
                Some(inner.workspaces.len() - 1)
            }
        }
        Some(current) if current > index => Some(current - 1),
        other => other,
    };
    let changed = active != previous_active;
    inner.active = active;
    if changed {
        inner.reads.clear();
        inner.prompt = None;
        inner.response.clear();
        inner.rewind = active
            .and_then(|index| inner.workspaces.get(index))
            .map(|group| load_rewind(&state.db, Path::new(&group.key())))
            .unwrap_or_default();
    }
    if let Ok(store) = ConversationStore::open(&state.db) {
        let _ = store.clear(Path::new(&group.key()));
    }
    if let Ok(store) = RewindStore::open(&state.db) {
        let _ = store.clear(Path::new(&group.key()));
    }
    Ok(())
}
#[tauri::command]
fn switch_workspace(state: State<'_, AppState>, index: usize) -> Result<()> {
    let mut inner = state.inner.lock().map_err(err)?;
    if inner.busy {
        return Err("A request is in progress".into());
    }
    let (key, project) = {
        let group = inner
            .workspaces
            .get(index)
            .ok_or("Invalid workspace index")?;
        (
            group.key(),
            group.active().map(|project| project.path.clone()),
        )
    };
    if let Some(path) = project.as_deref() {
        if !path.is_dir() {
            return Err("Workspace is unavailable".into());
        }
        provider(path, &state.db, None)?;
    }
    if inner.active != Some(index) {
        inner.active = Some(index);
        inner.reads.clear();
        inner.rewind = load_rewind(&state.db, Path::new(&key));
        inner.prompt = None;
        inner.response.clear();
    }
    Ok(())
}
#[tauri::command]
fn add_project(
    state: State<'_, AppState>,
    index: usize,
    path: String,
    name: String,
) -> Result<bool> {
    let target = muxi_tools::canonicalize(&path).map_err(err)?;
    if !target.is_dir() {
        return Err("Project must be a directory".into());
    }
    let mut inner = state.inner.lock().map_err(err)?;
    if inner.busy {
        return Err("A request is in progress".into());
    }
    let group_id = inner
        .workspaces
        .get(index)
        .ok_or("Invalid workspace index")?
        .id;
    let label = name.trim();
    let label = if label.is_empty() {
        path_label(&target)
    } else {
        label.to_owned()
    };
    let store = WorkspaceStore::open(&state.db).map_err(err)?;
    let added = store.add_project(group_id, &label, &target).map_err(err)?;
    if added {
        inner.workspaces = store.groups().map_err(err)?;
        if inner.active == Some(index) {
            inner.reads.clear();
        }
    }
    Ok(added)
}
#[tauri::command]
fn remove_project(state: State<'_, AppState>, index: usize, path: String) -> Result<()> {
    let mut inner = state.inner.lock().map_err(err)?;
    if inner.busy {
        return Err("A request is in progress".into());
    }
    let group_id = inner
        .workspaces
        .get(index)
        .ok_or("Invalid workspace index")?
        .id;
    let store = WorkspaceStore::open(&state.db).map_err(err)?;
    store
        .remove_project(group_id, Path::new(&path))
        .map_err(err)?;
    inner.workspaces = store.groups().map_err(err)?;
    if inner.active == Some(index) {
        inner.reads.clear();
    }
    Ok(())
}
#[tauri::command]
fn switch_project(state: State<'_, AppState>, index: usize, path: String) -> Result<()> {
    let mut inner = state.inner.lock().map_err(err)?;
    if inner.busy {
        return Err("A request is in progress".into());
    }
    let (group_id, key, target) = {
        let group = inner
            .workspaces
            .get(index)
            .ok_or("Invalid workspace index")?;
        let target = group
            .projects
            .iter()
            .find(|project| project.path.as_path() == Path::new(&path))
            .map(|project| project.path.clone())
            .ok_or("Invalid project")?;
        (group.id, group.key(), target)
    };
    if !target.is_dir() {
        return Err("Project is unavailable".into());
    }
    provider(&target, &state.db, None)?;
    let changed_workspace = inner.active != Some(index);
    let changed_project = inner
        .workspaces
        .get(index)
        .and_then(|group| group.active())
        .map(|project| project.path != target)
        .unwrap_or(true);
    if changed_workspace || changed_project {
        let store = WorkspaceStore::open(&state.db).map_err(err)?;
        if !store.set_active_project(group_id, &target).map_err(err)? {
            return Err("Invalid project".into());
        }
        inner.workspaces = store.groups().map_err(err)?;
        inner.active = Some(index);
        inner.reads.clear();
        if changed_workspace {
            inner.rewind = load_rewind(&state.db, Path::new(&key));
            inner.prompt = None;
            inner.response.clear();
        }
    }
    Ok(())
}
#[tauri::command]
fn absolute_path(state: State<'_, AppState>, path: String) -> Result<String> {
    let inner = state.inner.lock().map_err(err)?;
    let path = resolve_entry(root(&inner)?, &path)?;
    Ok(path.to_string_lossy().into_owned())
}
#[tauri::command]
fn reveal_path(state: State<'_, AppState>, path: String) -> Result<()> {
    let path = {
        let inner = state.inner.lock().map_err(err)?;
        resolve_entry(root(&inner)?, &path)?
    };
    reveal(&path)
}
#[tauri::command]
fn open_path(state: State<'_, AppState>, path: String) -> Result<()> {
    let path = {
        let inner = state.inner.lock().map_err(err)?;
        resolve_entry(root(&inner)?, &path)?
    };
    open_external(&path)
}
#[tauri::command]
fn terminal_open(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    kind: String,
    cols: Option<u16>,
    rows: Option<u16>,
) -> Result<terminal::TerminalOpened> {
    let cwd = {
        let inner = state.inner.lock().map_err(err)?;
        root(&inner)?.to_path_buf()
    };
    state.terminals.open(
        &app,
        &cwd,
        &kind,
        rows.unwrap_or(24).clamp(2, 300),
        cols.unwrap_or(80).clamp(2, 500),
    )
}
#[tauri::command]
fn terminal_write(state: State<'_, AppState>, id: String, data: String) -> Result<()> {
    state.terminals.write(&id, &data)
}
#[tauri::command]
fn terminal_resize(state: State<'_, AppState>, id: String, rows: u16, cols: u16) -> Result<()> {
    state
        .terminals
        .resize(&id, rows.clamp(2, 300), cols.clamp(2, 500))
}
#[tauri::command]
fn terminal_close(state: State<'_, AppState>, id: String) -> Result<()> {
    state.terminals.close(&id)
}
#[tauri::command(async)]
fn git_info(state: State<'_, AppState>) -> Result<GitInfo> {
    let root = {
        let inner = state.inner.lock().map_err(err)?;
        root(&inner)?.to_path_buf()
    };
    Ok(git_info_at(&root))
}
#[tauri::command(async)]
fn git_changes(state: State<'_, AppState>) -> Result<GitChanges> {
    let root = {
        let inner = state.inner.lock().map_err(err)?;
        match root(&inner) {
            Ok(path) => path.to_path_buf(),
            Err(_) => return Ok(empty_git_changes()),
        }
    };
    Ok(git_changes_at(&root))
}
#[tauri::command(async)]
fn git_overview(state: State<'_, AppState>, mode: Option<String>) -> Result<GitOverview> {
    let root = {
        let inner = state.inner.lock().map_err(err)?;
        match root(&inner) {
            Ok(path) => path.to_path_buf(),
            Err(_) => {
                return Ok(GitOverview {
                    repo: false,
                    branch: String::new(),
                    upstream: String::new(),
                    files: Vec::new(),
                    insertions: 0,
                    deletions: 0,
                    commits: Vec::new(),
                });
            }
        }
    };
    Ok(git_overview_at(
        &root,
        mode.as_deref() == Some("all"),
    ))
}

/// Opens the commit view in its own window. It reuses the main frontend with a
/// startup flag that hides the app shell, so the popup keeps every source-control
/// feature without duplicating markup. Clicking the expand button again focuses
/// the existing window instead of opening a duplicate. The command is async on
/// purpose: building a webview from a sync command runs on the event-loop thread
/// and deadlocks WebView2 window creation on Windows.
#[tauri::command(async)]
fn open_scm_window(app: tauri::AppHandle) -> Result<()> {
    if let Some(window) = app.get_webview_window("scm") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return Ok(());
    }
    tauri::WebviewWindowBuilder::new(&app, "scm", tauri::WebviewUrl::App("index.html".into()))
        .title("Muxi — Source Control")
        .inner_size(1080.0, 760.0)
        .min_inner_size(720.0, 480.0)
        .center()
        .initialization_script("window.__MUXI_SCM_WINDOW__ = true;")
        .build()
        .map(|_| ())
        .map_err(|error| error.to_string())
}
#[tauri::command(async)]
fn git_commit(state: State<'_, AppState>, message: String, amend: bool) -> Result<()> {
    let root = {
        let inner = state.inner.lock().map_err(err)?;
        root(&inner)?.to_path_buf()
    };
    git_commit_at(&root, &message, amend)
}
#[tauri::command(async)]
fn git_stage(state: State<'_, AppState>, path: String) -> Result<()> {
    let root = {
        let inner = state.inner.lock().map_err(err)?;
        root(&inner)?.to_path_buf()
    };
    git_stage_at(&root, &path)
}
#[tauri::command(async)]
fn git_unstage(state: State<'_, AppState>, path: String) -> Result<()> {
    let root = {
        let inner = state.inner.lock().map_err(err)?;
        root(&inner)?.to_path_buf()
    };
    git_unstage_at(&root, &path)
}
#[tauri::command(async)]
fn git_rollback(state: State<'_, AppState>, path: String) -> Result<()> {
    let root = {
        let inner = state.inner.lock().map_err(err)?;
        root(&inner)?.to_path_buf()
    };
    git_rollback_at(&root, &path)
}
#[tauri::command(async)]
fn git_discard(
    state: State<'_, AppState>,
    path: String,
    untracked: bool,
    staged: bool,
) -> Result<()> {
    let root = {
        let inner = state.inner.lock().map_err(err)?;
        root(&inner)?.to_path_buf()
    };
    git_discard_at(&root, &path, untracked, staged)
}
#[tauri::command(async)]
fn git_stage_all(state: State<'_, AppState>) -> Result<()> {
    let root = {
        let inner = state.inner.lock().map_err(err)?;
        root(&inner)?.to_path_buf()
    };
    git_stage_all_at(&root)
}
#[tauri::command(async)]
fn git_unstage_all(state: State<'_, AppState>) -> Result<()> {
    let root = {
        let inner = state.inner.lock().map_err(err)?;
        root(&inner)?.to_path_buf()
    };
    git_unstage_all_at(&root)
}
#[tauri::command(async)]
fn git_discard_all(state: State<'_, AppState>) -> Result<()> {
    let root = {
        let inner = state.inner.lock().map_err(err)?;
        root(&inner)?.to_path_buf()
    };
    git_discard_all_at(&root)
}
#[tauri::command(async)]
fn git_stash(state: State<'_, AppState>) -> Result<()> {
    let root = {
        let inner = state.inner.lock().map_err(err)?;
        root(&inner)?.to_path_buf()
    };
    git_stash_at(&root)
}
#[tauri::command(async)]
fn git_diff(state: State<'_, AppState>, path: String, staged: bool) -> Result<GitDiff> {
    let root = {
        let inner = state.inner.lock().map_err(err)?;
        root(&inner)?.to_path_buf()
    };
    git_diff_at(&root, &path, staged)
}
#[tauri::command(async)]
fn git_diff_full(state: State<'_, AppState>, path: String, base: String) -> Result<GitDiff> {
    let root = {
        let inner = state.inner.lock().map_err(err)?;
        root(&inner)?.to_path_buf()
    };
    git_diff_full_at(&root, &path, &base)
}
#[tauri::command(async)]
fn git_revert_block(
    state: State<'_, AppState>,
    path: String,
    old_start: u32,
    old_count: u32,
    new_start: u32,
    new_count: u32,
) -> Result<()> {
    let root = {
        let inner = state.inner.lock().map_err(err)?;
        root(&inner)?.to_path_buf()
    };
    git_revert_block_at(&root, &path, old_start, old_count, new_start, new_count)
}
#[tauri::command]
fn create_file(state: State<'_, AppState>, path: String) -> Result<()> {
    let inner = state.inner.lock().map_err(err)?;
    let workspace = root(&inner)?;
    let relative = clean_git_path(&path)?;
    let target = workspace.join(&relative);
    if target.exists() {
        return Err("File already exists".into());
    }
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(err)?;
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .map_err(err)?;
    Ok(())
}
fn git_commit_at(root: &Path, message: &str, amend: bool) -> Result<()> {
    let message = message.trim();
    if message.is_empty() {
        return Err("Commit message is required".into());
    }
    if message.chars().count() > 5000 {
        return Err("Commit message is too long".into());
    }
    if !git_info_at(root).repo {
        return Err("Not a Git repository".into());
    }
    let git_failure = |output: &std::process::Output| {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let message = stderr.trim();
        if message.is_empty() {
            "Git command failed".to_owned()
        } else {
            message.chars().take(2000).collect()
        }
    };
    // An amend may only rewrite the message, so the staged-change check is
    // skipped; a normal commit still needs something in the index.
    if !amend {
        let staged = git_at(root)
            .args(["diff", "--cached", "--quiet"])
            .output()
            .map_err(err)?;
        if staged.status.success() {
            return Err("No staged changes to commit".into());
        }
        if staged.status.code() != Some(1) {
            return Err(git_failure(&staged));
        }
    }
    let mut command = git_at(root);
    command.args(["commit", "-m", message]);
    if amend {
        command.arg("--amend");
    }
    let commit = command.output().map_err(err)?;
    if !commit.status.success() {
        return Err(git_failure(&commit));
    }
    Ok(())
}
#[tauri::command(async)]
fn switch_git_branch(state: State<'_, AppState>, branch: String) -> Result<()> {
    let mut inner = state.inner.lock().map_err(err)?;
    if inner.busy {
        return Err("A request is in progress".into());
    }
    if branch.is_empty()
        || branch.starts_with('-')
        || branch.contains('\n')
        || branch.contains('\r')
    {
        return Err("Invalid branch name".into());
    }
    let root = root(&inner)?.to_path_buf();
    let info = git_info_at(&root);
    if !info.repo {
        return Err("Not a Git repository".into());
    }
    if !info.branches.iter().any(|name| name == &branch) {
        return Err("Unknown branch".into());
    }
    if info.branch == branch {
        return Ok(());
    }
    let output = git_at(&root)
        .arg("checkout")
        .arg(&branch)
        .arg("--")
        .output()
        .map_err(err)?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let message = stderr.trim();
        return Err(if message.is_empty() {
            "Git checkout failed".into()
        } else {
            message.to_owned()
        });
    }
    let workspace_key = active_workspace_key(&inner)?;
    inner.reads.clear();
    clear_rewind(&state.db, Path::new(&workspace_key));
    inner.rewind = Default::default();
    inner.prompt = None;
    inner.response.clear();
    Ok(())
}
/// Directories that pollute the file tree and can contain tens of thousands
/// of files. The git-backed listing already honors `.gitignore`; this list is
/// the fallback for projects that are not repositories.
const WORKSPACE_SKIPPED_DIRS: [&str; 15] = [
    ".git",
    "target",
    "node_modules",
    "dist",
    "build",
    "out",
    ".venv",
    "venv",
    "__pycache__",
    ".next",
    ".nuxt",
    ".turbo",
    "coverage",
    ".gradle",
    ".idea",
];
fn walk(root: &Path, dir: &Path, depth: usize, files: &mut Vec<String>) -> std::io::Result<()> {
    if depth > 32 {
        return Ok(());
    }
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        if ty.is_symlink() {
            continue;
        }
        if ty.is_dir() {
            if entry
                .file_name()
                .to_str()
                .is_none_or(|name| !WORKSPACE_SKIPPED_DIRS.contains(&name))
            {
                walk(root, &entry.path(), depth + 1, files)?;
            }
        } else if ty.is_file() {
            files.push(
                entry
                    .path()
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/"),
            );
        }
    }
    Ok(())
}
/// Lists tracked plus untracked-but-not-ignored files in one git process.
/// This is dramatically faster than walking the directory tree and keeps
/// generated output such as `node_modules` out of the tree.
fn git_list_files(root: &Path) -> Option<Vec<String>> {
    let output = git_at(root)
        .args([
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "-z",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(
        String::from_utf8_lossy(&output.stdout)
            .split('\0')
            .filter(|path| !path.is_empty())
            .map(str::to_owned)
            .collect(),
    )
}
#[tauri::command(async)]
fn list_files(state: State<'_, AppState>) -> Result<Vec<String>> {
    let root = {
        let inner = state.inner.lock().map_err(err)?;
        root(&inner)?.to_path_buf()
    };
    if let Some(files) = git_list_files(&root) {
        return Ok(files);
    }
    let mut files = Vec::new();
    walk(&root, &root, 0, &mut files).map_err(err)?;
    files.sort();
    Ok(files)
}
/// Fast non-cryptographic fingerprint of a file's contents. Storing this
/// instead of a full copy keeps the read cache from mirroring every opened
/// file in memory.
fn content_hash(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}
#[tauri::command(async)]
fn read_file(state: State<'_, AppState>, path: String) -> Result<String> {
    let mut inner = state.inner.lock().map_err(err)?;
    let p = resolve(root(&inner)?, &path)?;
    let data = std::fs::read_to_string(&p).map_err(err)?;
    inner.reads.insert(p, content_hash(&data));
    Ok(data)
}
#[tauri::command(async)]
fn save_file(state: State<'_, AppState>, path: String, content: String) -> Result<()> {
    let mut inner = state.inner.lock().map_err(err)?;
    let p = resolve(root(&inner)?, &path)?;
    let before = std::fs::read_to_string(&p).map_err(err)?;
    if inner.reads.get(&p).copied() != Some(content_hash(&before)) {
        return Err("File changed on disk or has not been read; reload before saving".into());
    }
    std::fs::write(&p, &content).map_err(err)?;
    let workspace = root(&inner)?.to_path_buf();
    inner.rewind.record_write(&p, &before, &content);
    save_rewind(&state.db, &workspace, &inner.rewind);
    inner.reads.insert(p, content_hash(&content));
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ImagePreview {
    media_type: String,
    data: String,
    size: u64,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct DbColumn {
    name: String,
    kind: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DbTable {
    name: String,
    kind: String,
    columns: Vec<DbColumn>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DbTableData {
    name: String,
    columns: Vec<DbColumn>,
    rows: Vec<Vec<Option<String>>>,
    total: u64,
    truncated: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DatabasePreview {
    size: u64,
    tables: Vec<DbTable>,
    table: Option<DbTableData>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SpreadsheetPreview {
    size: u64,
    sheets: Vec<String>,
    sheet: Option<SheetData>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SheetData {
    name: String,
    start_row: u64,
    start_column: u64,
    total_rows: u64,
    total_columns: u64,
    rows: Vec<Vec<Option<String>>>,
    truncated: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
enum DocBlock {
    Paragraph { text: String, level: u8 },
    Table { rows: Vec<Vec<String>> },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DocumentPreview {
    size: u64,
    blocks: Vec<DocBlock>,
    truncated: bool,
}

/// Lowercase extension without the leading dot.
fn preview_extension(path: &Path) -> String {
    path.extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

fn is_spreadsheet_path(path: &Path) -> bool {
    matches!(
        preview_extension(path).as_str(),
        "xlsx" | "xls" | "xlsm" | "xlsb" | "ods"
    )
}

/// Spreadsheet-style column label: A, B, ... Z, AA, AB, ...
fn sheet_column_label(mut index: usize) -> String {
    let mut label = String::new();
    loop {
        label.insert(0, (b'A' + (index % 26) as u8) as char);
        if index < 26 {
            return label;
        }
        index = index / 26 - 1;
    }
}

fn clip_preview_text(text: String) -> String {
    let mut chars = text.chars();
    let mut shown: String = chars.by_ref().take(DB_CELL_CHARS).collect();
    if chars.next().is_some() {
        shown.push('…');
    }
    shown
}

fn sheet_cell(value: &Data) -> Option<String> {
    match value {
        Data::Empty => None,
        Data::DateTime(datetime) => {
            let text = if datetime.is_duration() {
                datetime.as_duration().map(|duration| {
                    let seconds = duration.num_seconds().max(0);
                    format!(
                        "{}:{:02}:{:02}",
                        seconds / 3600,
                        (seconds % 3600) / 60,
                        seconds % 60
                    )
                })
            } else {
                let (year, month, day, hour, minute, second, _) =
                    datetime.to_ymd_hms_milli();
                Some(if year == 1899 && month == 12 {
                    format!("{hour:02}:{minute:02}:{second:02}")
                } else if hour == 0 && minute == 0 && second == 0 {
                    format!("{year:04}-{month:02}-{day:02}")
                } else {
                    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
                })
            };
            Some(clip_preview_text(
                text.unwrap_or_else(|| value.to_string()),
            ))
        }
        other => Some(clip_preview_text(other.to_string())),
    }
}

fn spreadsheet_preview(path: &Path, sheet: Option<&str>) -> Result<SpreadsheetPreview> {
    if !is_spreadsheet_path(path) {
        return Err(
            "Unsupported spreadsheet type. Use .xlsx, .xls, .xlsm, .xlsb or .ods.".into(),
        );
    }
    let size = std::fs::metadata(path).map_err(err)?.len();
    if size > MAX_PREVIEW_OFFICE_BYTES {
        return Err("Spreadsheet is too large to preview (limit 20 MB)".into());
    }
    let mut workbook = open_workbook_auto(path)
        .map_err(|error| format!("Unable to read spreadsheet: {error}"))?;
    let sheets = workbook.sheet_names();
    let selected = sheet
        .filter(|requested| sheets.iter().any(|candidate| candidate == requested))
        .map(str::to_owned)
        .or_else(|| sheets.first().cloned());
    let data = match selected {
        Some(name) => {
            let index = sheets
                .iter()
                .position(|candidate| *candidate == name)
                .unwrap_or(0);
            let range = workbook
                .worksheet_range_at(index)
                .ok_or_else(|| format!("Worksheet “{name}” is not available"))?
                .map_err(|error| format!("Unable to read worksheet: {error}"))?;
            let (start_column, start_row) = range.start().unwrap_or((0, 0));
            let (total_rows, total_columns) = range.get_size();
            let rows: Vec<Vec<Option<String>>> = range
                .rows()
                .take(SHEET_PREVIEW_ROWS)
                .map(|row| {
                    row.iter()
                        .take(SHEET_PREVIEW_COLUMNS)
                        .map(sheet_cell)
                        .collect()
                })
                .collect();
            let truncated =
                total_rows > rows.len() || total_columns > SHEET_PREVIEW_COLUMNS;
            Some(SheetData {
                name,
                start_row: u64::from(start_row),
                start_column: u64::from(start_column),
                total_rows: total_rows as u64,
                total_columns: total_columns as u64,
                rows,
                truncated,
            })
        }
        None => None,
    };
    Ok(SpreadsheetPreview {
        size,
        sheets,
        sheet: data,
    })
}

fn attribute_value(
    element: &quick_xml::events::BytesStart<'_>,
    key: &str,
) -> Option<String> {
    element
        .attributes()
        .flatten()
        .find(|attribute| attribute.key.local_name().as_ref() == key)
        .and_then(|attribute| {
            quick_xml::escape::unescape(attribute.value.as_ref())
                .ok()
                .map(|value| value.into_owned())
        })
}

fn heading_level(style: Option<&str>, outline: Option<u8>) -> u8 {
    if let Some(style) = style {
        let lower = style.to_ascii_lowercase();
        if lower == "title" {
            return 1;
        }
        if let Some(rest) = lower.strip_prefix("heading")
            && let Ok(level) = rest.trim().parse::<u8>()
        {
            return level.clamp(1, 6);
        }
        if let Ok(level) = lower.parse::<u8>()
            && (1..=6).contains(&level)
        {
            return level;
        }
    }
    outline.map_or(0, |level| level.saturating_add(1).clamp(1, 6))
}

#[derive(Default)]
struct DocxState {
    blocks: Vec<DocBlock>,
    table: Option<Vec<Vec<String>>>,
    row: Option<Vec<String>>,
    cell: Option<String>,
    paragraph: Option<(String, Option<String>, Option<u8>)>,
    in_text: bool,
    table_depth: usize,
    chars: usize,
    truncated: bool,
}

impl DocxState {
    fn start(&mut self, name: &str, element: &quick_xml::events::BytesStart<'_>) {
        match name {
            "tbl" => {
                if self.table_depth == 0 {
                    self.table = Some(Vec::new());
                }
                self.table_depth += 1;
            }
            "tr" if self.table_depth == 1 => self.row = Some(Vec::new()),
            "tc" if self.table_depth == 1 => self.cell = Some(String::new()),
            "p" if self.table_depth == 0 && self.paragraph.is_none() => {
                self.paragraph = Some((String::new(), None, None));
            }
            "pStyle" | "outlineLvl" => self.style_attribute(name, element),
            "t" => self.in_text = true,
            _ => {}
        }
    }

    fn style_attribute(
        &mut self,
        name: &str,
        element: &quick_xml::events::BytesStart<'_>,
    ) {
        let Some(value) = attribute_value(element, "val") else {
            return;
        };
        match name {
            "pStyle" => {
                if let Some((_, style, _)) = self.paragraph.as_mut() {
                    *style = Some(value);
                }
            }
            "outlineLvl" => {
                if let Ok(level) = value.parse::<u8>()
                    && let Some((_, _, outline)) = self.paragraph.as_mut()
                {
                    *outline = Some(level);
                }
            }
            _ => {}
        }
    }

    fn empty(&mut self, name: &str, element: &quick_xml::events::BytesStart<'_>) {
        match name {
            "pStyle" | "outlineLvl" => self.style_attribute(name, element),
            "tab" => self.push_text("\t"),
            "br" | "cr" => self.push_text("\n"),
            _ => {}
        }
    }

    fn push_text(&mut self, text: &str) {
        if self.chars >= DOC_MAX_CHARS {
            self.truncated = true;
            return;
        }
        let mut clipped = String::new();
        for character in text.chars() {
            if self.chars >= DOC_MAX_CHARS {
                self.truncated = true;
                break;
            }
            clipped.push(character);
            self.chars += 1;
        }
        if clipped.is_empty() {
            return;
        }
        if let Some(cell) = self.cell.as_mut() {
            cell.push_str(&clipped);
        } else if let Some((paragraph, _, _)) = self.paragraph.as_mut() {
            paragraph.push_str(&clipped);
        }
    }

    fn end(&mut self, name: &str) {
        match name {
            "t" => self.in_text = false,
            "p" => {
                if self.table_depth == 0 {
                    if let Some((text, style, outline)) = self.paragraph.take() {
                        let text = text.trim_end().to_owned();
                        if !text.is_empty() {
                            self.push_paragraph(text, style.as_deref(), outline);
                        }
                    }
                } else if let Some(cell) = self.cell.as_mut()
                    && !cell.is_empty()
                    && !cell.ends_with('\n')
                {
                    cell.push('\n');
                }
            }
            "tc" if self.table_depth == 1 => {
                if let Some(cell) = self.cell.take()
                    && let Some(row) = self.row.as_mut()
                {
                    row.push(cell.trim_end().to_owned());
                }
            }
            "tr" if self.table_depth == 1 => {
                if let Some(row) = self.row.take()
                    && let Some(table) = self.table.as_mut()
                {
                    if table.len() < DOC_PREVIEW_ROWS {
                        let mut row = row;
                        row.truncate(DOC_PREVIEW_COLUMNS);
                        table.push(row);
                    } else {
                        self.truncated = true;
                    }
                }
            }
            "tbl" => {
                if self.table_depth > 0 {
                    self.table_depth -= 1;
                }
                if self.table_depth == 0 {
                    if let Some(table) = self.table.take()
                        && !table.is_empty()
                    {
                        if self.blocks.len() < DOC_PREVIEW_BLOCKS {
                            self.blocks.push(DocBlock::Table { rows: table });
                        } else {
                            self.truncated = true;
                        }
                    }
                    self.row = None;
                    self.cell = None;
                    self.in_text = false;
                }
            }
            _ => {}
        }
    }

    fn push_paragraph(&mut self, text: String, style: Option<&str>, outline: Option<u8>) {
        if self.blocks.len() >= DOC_PREVIEW_BLOCKS {
            self.truncated = true;
            return;
        }
        self.blocks.push(DocBlock::Paragraph {
            text,
            level: heading_level(style, outline),
        });
    }

    fn finish(&mut self) {
        if let Some((text, style, outline)) = self.paragraph.take() {
            let text = text.trim_end().to_owned();
            if !text.is_empty() {
                self.push_paragraph(text, style.as_deref(), outline);
            }
        }
        if let Some(table) = self.table.take()
            && !table.is_empty()
        {
            if self.blocks.len() < DOC_PREVIEW_BLOCKS {
                self.blocks.push(DocBlock::Table { rows: table });
            } else {
                self.truncated = true;
            }
        }
    }
}

fn document_blocks(xml: &str) -> Result<(Vec<DocBlock>, bool)> {
    let mut reader = quick_xml::Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut state = DocxState::default();
    loop {
        let event = reader
            .read_event()
            .map_err(|error| format!("Unable to parse Word document: {error}"))?;
        match event {
            quick_xml::events::Event::Start(element) => {
                state.start(element.local_name().as_ref(), &element);
            }
            quick_xml::events::Event::Empty(element) => {
                state.empty(element.local_name().as_ref(), &element);
            }
            quick_xml::events::Event::Text(text) => {
                if state.in_text {
                    let value = quick_xml::escape::unescape(text.as_ref())
                        .map(|value| value.into_owned())
                        .unwrap_or_else(|_| text.as_ref().to_owned());
                    state.push_text(&value);
                }
            }
            quick_xml::events::Event::GeneralRef(reference) => {
                if state.in_text {
                    let name = reference.xml10_content();
                    let value = name
                        .strip_prefix("#x")
                        .or_else(|| name.strip_prefix("#X"))
                        .and_then(|digits| u32::from_str_radix(digits, 16).ok())
                        .or_else(|| {
                            name.strip_prefix('#')
                                .and_then(|digits| digits.parse::<u32>().ok())
                        })
                        .and_then(char::from_u32)
                        .or_else(|| {
                            quick_xml::escape::resolve_predefined_entity(&name)
                                .and_then(|value| value.chars().next())
                        });
                    if let Some(character) = value {
                        state.push_text(&character.to_string());
                    }
                }
            }
            quick_xml::events::Event::End(element) => {
                state.end(element.local_name().as_ref());
            }
            quick_xml::events::Event::Eof => break,
            _ => {}
        }
    }
    state.finish();
    Ok((state.blocks, state.truncated))
}

fn document_preview(path: &Path) -> Result<DocumentPreview> {
    let extension = preview_extension(path);
    if extension == "doc" {
        return Err(
            "Legacy Word .doc files cannot be previewed. Use the default application instead."
                .into(),
        );
    }
    if extension != "docx" && extension != "docm" {
        return Err("Unsupported document type. Use .docx or .docm.".into());
    }
    let size = std::fs::metadata(path).map_err(err)?.len();
    if size > MAX_PREVIEW_OFFICE_BYTES {
        return Err("Document is too large to preview (limit 20 MB)".into());
    }
    let file = std::fs::File::open(path).map_err(err)?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|_| "File is not a valid Word document".to_owned())?;
    let entry = archive
        .by_name("word/document.xml")
        .map_err(|_| "Word document is missing word/document.xml".to_owned())?;
    let mut xml = String::new();
    entry
        .take(MAX_DOCUMENT_XML_BYTES)
        .read_to_string(&mut xml)
        .map_err(|_| "Unable to read Word document text".to_owned())?;
    if xml.len() as u64 >= MAX_DOCUMENT_XML_BYTES {
        return Err("Word document text is too large to preview".into());
    }
    let (blocks, truncated) = document_blocks(&xml)?;
    Ok(DocumentPreview {
        size,
        blocks,
        truncated,
    })
}

fn image_media_type(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    match extension.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        "bmp" => Some("image/bmp"),
        "ico" => Some("image/x-icon"),
        "avif" => Some("image/avif"),
        _ => None,
    }
}

fn image_preview(path: &Path) -> Result<ImagePreview> {
    let media_type = image_media_type(path).ok_or(
        "Unsupported image type. Use PNG, JPEG, GIF, WebP, BMP, ICO or AVIF.",
    )?;
    let size = std::fs::metadata(path).map_err(err)?.len();
    if size > MAX_PREVIEW_IMAGE_BYTES {
        return Err("Image is too large to preview (limit 20 MB)".into());
    }
    let bytes = std::fs::read(path).map_err(err)?;
    Ok(ImagePreview {
        media_type: media_type.to_owned(),
        data: base64_encode(&bytes),
        size,
    })
}

/// Quote a table or column name for interpolation into a PRAGMA or SELECT.
/// Names come from `sqlite_master`, but quoting keeps unusual names harmless.
fn quote_identifier(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn db_columns(connection: &Connection, table: &str) -> Vec<DbColumn> {
    let Ok(mut statement) =
        connection.prepare(&format!("PRAGMA table_info({})", quote_identifier(table)))
    else {
        return Vec::new();
    };
    let Ok(rows) = statement.query_map([], |row| {
        Ok(DbColumn {
            name: row.get(1)?,
            kind: row.get(2)?,
        })
    }) else {
        return Vec::new();
    };
    rows.filter_map(std::result::Result::ok).collect()
}

fn preview_cell(value: ValueRef<'_>) -> Option<String> {
    match value {
        ValueRef::Null => None,
        ValueRef::Integer(value) => Some(value.to_string()),
        ValueRef::Real(value) => Some(value.to_string()),
        ValueRef::Text(value) => {
            let text = String::from_utf8_lossy(value);
            let mut shown: String = text.chars().take(DB_CELL_CHARS).collect();
            if text.chars().count() > DB_CELL_CHARS {
                shown.push('…');
            }
            Some(shown)
        }
        ValueRef::Blob(value) => Some(format!("<blob {} bytes>", value.len())),
    }
}

fn db_table_data(connection: &Connection, table: &str) -> Result<DbTableData> {
    let quoted = quote_identifier(table);
    let total: u64 = connection
        .query_row(&format!("SELECT COUNT(*) FROM {quoted}"), [], |row| {
            row.get::<_, i64>(0)
        })
        .map(|count| count.max(0) as u64)
        .map_err(err)?;
    let mut statement = connection
        .prepare(&format!("SELECT * FROM {quoted} LIMIT {DB_PREVIEW_ROWS}"))
        .map_err(err)?;
    let column_count = statement.column_count();
    let rows = statement
        .query_map([], |row| {
            let mut cells = Vec::with_capacity(column_count);
            for index in 0..column_count {
                cells.push(preview_cell(row.get_ref(index)?));
            }
            Ok(cells)
        })
        .map_err(err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(err)?;
    let truncated = total > rows.len() as u64;
    Ok(DbTableData {
        name: table.to_owned(),
        columns: db_columns(connection, table),
        rows,
        total,
        truncated,
    })
}

fn database_preview(path: &Path, table: Option<&str>) -> Result<DatabasePreview> {
    let size = std::fs::metadata(path).map_err(err)?.len();
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(err)?;
    let _ = connection.execute_batch("PRAGMA query_only = ON;");
    let mut statement = connection
        .prepare(
            "SELECT name, type FROM sqlite_master \
             WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite_%' \
             ORDER BY type, name",
        )
        .map_err(err)?;
    let names = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(err)?;
    drop(statement);
    let tables: Vec<DbTable> = names
        .iter()
        .map(|(name, kind)| DbTable {
            name: name.clone(),
            kind: kind.clone(),
            columns: db_columns(&connection, name),
        })
        .collect();
    let selected = table
        .filter(|requested| tables.iter().any(|candidate| candidate.name == *requested))
        .map(str::to_owned)
        .or_else(|| tables.first().map(|candidate| candidate.name.clone()));
    let table = match selected {
        Some(name) => Some(db_table_data(&connection, &name)?),
        None => None,
    };
    Ok(DatabasePreview { size, tables, table })
}

#[tauri::command(async)]
fn read_image(state: State<'_, AppState>, path: String) -> Result<ImagePreview> {
    let target = {
        let inner = state.inner.lock().map_err(err)?;
        resolve(root(&inner)?, &path)?
    };
    image_preview(&target)
}

#[tauri::command(async)]
fn read_database(
    state: State<'_, AppState>,
    path: String,
    table: Option<String>,
) -> Result<DatabasePreview> {
    let target = {
        let inner = state.inner.lock().map_err(err)?;
        resolve(root(&inner)?, &path)?
    };
    database_preview(&target, table.as_deref())
}

#[tauri::command(async)]
fn read_spreadsheet(
    state: State<'_, AppState>,
    path: String,
    sheet: Option<String>,
) -> Result<SpreadsheetPreview> {
    let target = {
        let inner = state.inner.lock().map_err(err)?;
        resolve(root(&inner)?, &path)?
    };
    spreadsheet_preview(&target, sheet.as_deref())
}

#[tauri::command(async)]
fn read_document(state: State<'_, AppState>, path: String) -> Result<DocumentPreview> {
    let target = {
        let inner = state.inner.lock().map_err(err)?;
        resolve(root(&inner)?, &path)?
    };
    document_preview(&target)
}

#[tauri::command(async)]
fn rewind_list(state: State<'_, AppState>) -> Result<Vec<RewindItem>> {
    let inner = state.inner.lock().map_err(err)?;
    let roots: Vec<PathBuf> = active_group(&inner)?
        .projects
        .iter()
        .map(|project| project.path.clone())
        .collect();
    Ok((0..inner.rewind.len())
        .map(|i| RewindItem {
            prompt: inner.rewind.checkpoint(i).prompt.clone(),
            files: inner
                .rewind
                .restore_targets(i)
                .into_iter()
                .map(|(p, _)| relative_to_projects(&p, &roots))
                .collect(),
            message_id: inner.rewind.checkpoint(i).conversation_marker(),
        })
        .collect())
}
#[tauri::command(async)]
fn rewind_apply(
    state: State<'_, AppState>,
    index: usize,
    code: bool,
    conversation: bool,
) -> Result<()> {
    let mut inner = state.inner.lock().map_err(err)?;
    if inner.busy {
        return Err("A request is in progress".into());
    }
    if index >= inner.rewind.len() {
        return Err("Invalid checkpoint index".into());
    }
    if !code && !conversation {
        return Ok(());
    }
    let workspace = PathBuf::from(active_workspace_key(&inner)?);
    if code {
        let roots: Vec<PathBuf> = active_group(&inner)?
            .projects
            .iter()
            .map(|project| project.path.clone())
            .collect();
        let targets = inner.rewind.restore_targets(index);
        for (p, _) in &targets {
            let checked = muxi_tools::canonicalize(p).map_err(err)?;
            if !roots.iter().any(|root| checked.starts_with(root)) {
                return Err("File path changed".into());
            }
        }
        let conflicts = inner
            .rewind
            .conflicts(index, &|p: &Path| std::fs::read_to_string(p).ok());
        if !conflicts.is_empty() {
            return Err(format!(
                "Rewind conflict: {}",
                conflicts
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        for (p, content) in targets {
            std::fs::write(&p, &content).map_err(err)?;
            inner.reads.insert(p, content_hash(&content));
        }
    }
    if conversation {
        let checkpoint = inner.rewind.checkpoint(index);
        let prompt = checkpoint.prompt_before.clone();
        let response = checkpoint.response_before.clone();
        let marker = checkpoint.conversation_marker();
        if let Some(marker) = marker {
            ConversationStore::open(&state.db)
                .and_then(|store| store.truncate_from(&workspace, marker))
                .map_err(err)?;
        }
        inner.prompt = prompt;
        inner.response = response;
    }
    inner.rewind.truncate(index);
    save_rewind(&state.db, &workspace, &inner.rewind);
    Ok(())
}
#[tauri::command]
fn read_attachment(path: String) -> Result<AttachmentView> {
    let file = PathBuf::from(&path);
    let metadata = std::fs::metadata(&file).map_err(err)?;
    if !metadata.is_file() {
        return Err("Attachment is not a file".into());
    }
    let name = sanitize_attachment_name(
        file.file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("attachment"),
    );
    let extension = file
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let (kind, media_type, limit) = match extension.as_str() {
        "png" => ("image", "image/png", MAX_IMAGE_BYTES),
        "jpg" | "jpeg" => ("image", "image/jpeg", MAX_IMAGE_BYTES),
        "gif" => ("image", "image/gif", MAX_IMAGE_BYTES),
        "webp" => ("image", "image/webp", MAX_IMAGE_BYTES),
        "pdf" => ("document", "application/pdf", MAX_DOCUMENT_BYTES),
        _ => ("text", "text/plain", MAX_TEXT_BYTES),
    };
    if metadata.len() > u64::try_from(limit).unwrap_or(u64::MAX) {
        return Err(format!(
            "Attachment is too large (limit {} KB)",
            limit / 1024
        ));
    }
    let bytes = std::fs::read(&file).map_err(err)?;
    if kind == "text" {
        let text = String::from_utf8(bytes).map_err(|_| {
            "Unsupported attachment type. Attach images, PDFs or UTF-8 text files.".to_owned()
        })?;
        return Ok(AttachmentView {
            name,
            media_type: media_type.to_owned(),
            kind: kind.to_owned(),
            data: text,
        });
    }
    Ok(AttachmentView {
        name,
        media_type: media_type.to_owned(),
        kind: kind.to_owned(),
        data: base64_encode(&bytes),
    })
}

fn sanitize_attachment_name(name: &str) -> String {
    let base = Path::new(name)
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("attachment")
        .trim();
    if base.is_empty() {
        "attachment".to_owned()
    } else {
        base.chars().take(120).collect()
    }
}

/// Standard base64 with padding. Kept local so the desktop app does not need
/// an extra dependency just to inline picked images.
fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut encoded = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0];
        let second = chunk.get(1).copied().unwrap_or(0);
        let third = chunk.get(2).copied().unwrap_or(0);
        encoded.push(TABLE[usize::from(first >> 2)] as char);
        encoded.push(TABLE[usize::from((first & 0b11) << 4 | second >> 4)] as char);
        if chunk.len() > 1 {
            encoded.push(TABLE[usize::from((second & 0b1111) << 2 | third >> 6)] as char);
        } else {
            encoded.push('=');
        }
        if chunk.len() > 2 {
            encoded.push(TABLE[usize::from(third & 0b111111)] as char);
        } else {
            encoded.push('=');
        }
    }
    encoded
}

fn encoded_size(data: &str) -> usize {
    data.len().saturating_mul(3) / 4
}

/// Validates webview-provided attachments (types, per-file and total sizes)
/// and converts them to provider attachments.
fn validate_attachments(inputs: &[AttachmentInput]) -> Result<Vec<Attachment>> {
    if inputs.len() > MAX_ATTACHMENTS {
        return Err(format!(
            "Attach at most {MAX_ATTACHMENTS} files per message"
        ));
    }
    let mut total = 0usize;
    let mut attachments = Vec::with_capacity(inputs.len());
    for input in inputs {
        let name = sanitize_attachment_name(&input.name);
        let media_type = input.media_type.trim().to_ascii_lowercase();
        let (kind, size, limit) = match input.kind.as_str() {
            "image" => {
                let size = encoded_size(&input.data);
                if !matches!(
                    media_type.as_str(),
                    "image/png" | "image/jpeg" | "image/gif" | "image/webp"
                ) {
                    return Err("Unsupported image type. Use PNG, JPEG, GIF or WebP.".into());
                }
                (AttachmentKind::Image, size, MAX_IMAGE_BYTES)
            }
            "document" => {
                if media_type != "application/pdf" {
                    return Err("Unsupported document type. Use PDF.".into());
                }
                (
                    AttachmentKind::Document,
                    encoded_size(&input.data),
                    MAX_DOCUMENT_BYTES,
                )
            }
            "text" => (AttachmentKind::Text, input.data.len(), MAX_TEXT_BYTES),
            _ => return Err("Unsupported attachment type".into()),
        };
        if size > limit {
            return Err(format!("{} is too large (limit {} KB)", name, limit / 1024));
        }
        total = total.saturating_add(size);
        attachments.push(Attachment {
            name,
            media_type: if input.kind == "text" {
                "text/plain".to_owned()
            } else {
                media_type
            },
            kind,
            data: input.data.clone(),
        });
    }
    if total > MAX_ATTACHMENT_TOTAL_BYTES {
        return Err(format!(
            "Attachments are too large together (limit {} MB)",
            MAX_ATTACHMENT_TOTAL_BYTES / (1024 * 1024)
        ));
    }
    Ok(attachments)
}

fn stored_attachment(attachment: &Attachment) -> StoredAttachment {
    StoredAttachment {
        name: attachment.name.clone(),
        media_type: attachment.media_type.clone(),
        kind: match attachment.kind {
            AttachmentKind::Image => "image",
            AttachmentKind::Text => "text",
            AttachmentKind::Document => "document",
        }
        .to_owned(),
        data: attachment.data.clone(),
    }
}

fn provider_attachment(attachment: &StoredAttachment) -> Attachment {
    Attachment {
        name: attachment.name.clone(),
        media_type: attachment.media_type.clone(),
        kind: match attachment.kind.as_str() {
            "image" => AttachmentKind::Image,
            "document" => AttachmentKind::Document,
            _ => AttachmentKind::Text,
        },
        data: attachment.data.clone(),
    }
}

/// What a regeneration request reuses from the stored conversation.
struct RegenerateSource {
    prompt: String,
    attachments: Vec<Attachment>,
    history: Vec<HistoryEntry>,
    summary: String,
    user_id: i64,
    assistant_id: i64,
}

/// Locates the prompt that produced `target` (or the newest answer when
/// `target` is 0) and builds the request context from the messages before it.
/// The caller removes the answer and every later turn from the store.
fn regenerate_source(conversation: &Conversation, target: i64) -> Result<RegenerateSource> {
    let assistant_index = if target > 0 {
        conversation
            .messages
            .iter()
            .position(|message| message.id == target && message.role == "assistant")
    } else {
        conversation
            .messages
            .iter()
            .rposition(|message| message.role == "assistant")
    }
    .ok_or("Message not found")?;
    let assistant_id = conversation.messages[assistant_index].id;
    let user_index = conversation.messages[..assistant_index]
        .iter()
        .rposition(|message| message.role == "user")
        .ok_or("No prompt to regenerate")?;
    let user = &conversation.messages[user_index];
    let attachments: Vec<Attachment> = user.attachments.iter().map(provider_attachment).collect();
    let mut summary = tool_markup::strip(&conversation.summary);
    // The summary may have been built from the answer being replaced; keeping
    // it would feed the regenerated turn stale context.
    if conversation.summary_upto >= assistant_id {
        summary.clear();
    }
    let prefix = Conversation {
        summary: conversation.summary.clone(),
        summary_upto: conversation.summary_upto,
        messages: conversation.messages[..user_index].to_vec(),
    };
    Ok(RegenerateSource {
        prompt: user.content.clone(),
        attachments,
        history: history_entries(&prefix),
        summary,
        user_id: user.id,
        assistant_id,
    })
}
#[tauri::command]
// Tauri command arguments mirror the webview call; grouping them would change
// the IPC contract.
#[allow(clippy::too_many_arguments)]
fn send_prompt(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    prompt: String,
    mode: Option<String>,
    app_mode: Option<String>,
    model: Option<String>,
    attachments: Option<Vec<AttachmentInput>>,
    agent: Option<String>,
    regenerate: Option<i64>,
) -> Result<i64> {
    let attachments = validate_attachments(attachments.as_deref().unwrap_or_default())?;
    let agent = normalize_agent_instructions(agent.as_deref())?;
    let model_choice = model
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    if regenerate.is_none() && prompt.trim().is_empty() && attachments.is_empty() {
        return Err("Prompt is empty".into());
    }
    let mode = normalize_mode(mode.as_deref());
    let app_mode = normalize_app_mode(app_mode.as_deref());
    let db = state.db.clone();
    let (
        provider,
        model,
        system_base,
        prompt,
        attachments,
        history,
        summary,
        conversation_key,
        workspace_root,
        other_roots,
        marker,
        skills,
    ) = {
        let mut inner = state.inner.lock().map_err(err)?;
        if inner.busy {
            return Err("A request is in progress".into());
        }
        // Nothing is running, so a leftover marker from a stop clicked while
        // idle would otherwise cancel this turn before it starts.
        if let Ok(mut slot) = state.turn_cancel.lock()
            && slot.as_ref().map(|(owner, _)| *owner) == Some(STOP_PLACEHOLDER)
        {
            *slot = None;
        }
        let workspace_root = root(&inner)?.to_path_buf();
        let (p, _, m) = provider(&workspace_root, &db, model_choice.as_deref())?;
        let projects = active_group(&inner)?.projects.clone();
        let context = workspace_context(&workspace_root, &projects);
        let other_roots = other_project_roots(&inner, &workspace_root)?;
        let memory = memory::load_for(&workspace_root, &other_roots);
        let skills = skills::Skills::discover(&workspace_root, &other_roots);
        let mut system_base = build_system(mode, &context, &memory, "", app_mode);
        let skill_index = skills.index_section();
        if !skill_index.is_empty() {
            system_base.push_str("\n\n");
            system_base.push_str(&skill_index);
        }
        let conversation_key = PathBuf::from(active_workspace_key(&inner)?);
        let store = ConversationStore::open(&db).map_err(err)?;
        let conversation = store.load(&conversation_key).map_err(err)?;
        let (prompt, attachments, history, summary, marker) = if let Some(target) = regenerate {
            // Regenerating reuses the prompt that produced the answer, adds no
            // new user message, and removes that answer plus every later turn
            // so the stored conversation matches the new reply. A target of
            // `0` means the newest answer, used for a reply that has just
            // finished streaming and has no stored id yet.
            let source = regenerate_source(&conversation, target)?;
            let display_prompt = if source.prompt.trim().is_empty() {
                source
                    .attachments
                    .iter()
                    .map(|attachment| attachment.name.clone())
                    .collect::<Vec<_>>()
                    .join(", ")
            } else {
                source.prompt.clone()
            };
            store
                .truncate_from(&conversation_key, source.assistant_id)
                .map_err(err)?;
            inner.rewind.discard_from_marker(source.assistant_id);
            save_rewind(&db, &conversation_key, &inner.rewind);
            inner.prompt = Some(display_prompt);
            inner.response.clear();
            (
                source.prompt,
                source.attachments,
                source.history,
                source.summary,
                source.user_id,
            )
        } else {
            let history = history_entries(&conversation);
            let summary = tool_markup::strip(&conversation.summary);
            let stored_attachments: Vec<StoredAttachment> =
                attachments.iter().map(stored_attachment).collect();
            let display_prompt = if prompt.trim().is_empty() {
                attachments
                    .iter()
                    .map(|attachment| attachment.name.clone())
                    .collect::<Vec<_>>()
                    .join(", ")
            } else {
                prompt.clone()
            };
            let marker = store
                .append_with_attachments(&conversation_key, "user", &prompt, &stored_attachments)
                .map_err(err)?;
            let old_prompt = inner.prompt.clone();
            let old_response = inner.response.clone();
            inner.rewind.push_checkpoint_marked(
                &display_prompt,
                old_prompt,
                old_response,
                Some(marker),
            );
            save_rewind(&db, &conversation_key, &inner.rewind);
            inner.prompt = Some(display_prompt);
            inner.response.clear();
            (prompt, attachments, history, summary, marker)
        };
        // A leading `/skill` token loads that skill's instructions into the
        // system prompt and leaves the rest of the message as the request.
        let mut prompt = prompt;
        if let Some((skill_name, rest)) = skills.slash(&prompt)
            && let Some(section) = skills.body(&skill_name)
        {
            system_base.push_str("\n\nThe user invoked this skill explicitly:\n\n");
            system_base.push_str(&section);
            prompt = rest;
        }
        inner.busy = true;
        (
            p,
            m,
            system_base,
            prompt,
            attachments,
            history,
            summary,
            conversation_key,
            workspace_root,
            other_roots,
            marker,
            skills,
        )
    };
    // A turn can be stopped from the composer while it streams: the token is
    // handed to the provider, to every tool wait, and kept so `stop_turn` can
    // reach it.
    let turn = state
        .turn_seq
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        .wrapping_add(1);
    let cancel = CancellationToken::new();
    if let Ok(mut slot) = state.turn_cancel.lock() {
        // A stop clicked while this command was still setting up is honoured
        // here, so the turn ends before it streams anything.
        let stopped_during_setup = slot.as_ref().map(|(owner, _)| *owner) == Some(STOP_PLACEHOLDER);
        *slot = Some((turn, cancel.clone()));
        if stopped_during_setup {
            cancel.cancel();
        }
    }
    tauri::async_runtime::spawn(async move {
        let mut history = history;
        let mut summary = summary;
        // Compress older turns before the request when the estimated context
        // is close to the model window. Recent turns stay verbatim.
        if !history.is_empty()
            && history_tokens(&history, &prompt, &system_base) + estimate_tokens(&summary)
                > COMPACT_AT_TOKENS
            && let Some((split, cutoff)) = split_for_compaction(&history)
        {
            let _ = app.emit(
                "turn-event",
                TurnEvent {
                    kind: "compacting",
                    tool: None,
                    text: None,
                    input_tokens: None,
                    output_tokens: None,
                    message_id: None,
                },
            );
            let prefix: Vec<ChatMessage> = history[..split]
                .iter()
                .map(|entry| ChatMessage {
                    role: entry.message.role,
                    content: entry.message.content.clone(),
                    // Summaries are plain text: tool blocks stay in the
                    // transcript, where the model reads them verbatim.
                    blocks: Vec::new(),
                    // Summarizing does not need image bytes; text files are
                    // cheap and carry the information the summary should keep.
                    attachments: entry
                        .message
                        .attachments
                        .iter()
                        .filter(|attachment| attachment.kind == AttachmentKind::Text)
                        .cloned()
                        .collect(),
                })
                .collect();
            let request = ProviderRequest {
                model: model.clone(),
                prompt: SUMMARIZE_PROMPT.to_owned(),
                attachments: Vec::new(),
                system: Some(summarize_system(&summary)),
                history: prefix,
                tools: Vec::new(),
            };
            let compaction = collect_turn(&provider, request, cancel.clone()).await;
            if let Ok((_, _, usage_input, usage_output)) = &compaction
                && (*usage_input > 0 || *usage_output > 0)
                && let Ok(store) = ConversationStore::open(&db)
            {
                let _ = store.add_token_usage(*usage_input, *usage_output);
            }
            match compaction {
                Ok((text, true, _, _)) if !text.trim().is_empty() => {
                    let text = text.trim().to_owned();
                    if let Ok(store) = ConversationStore::open(&db) {
                        let _ = store.save_summary(&conversation_key, &text, cutoff);
                    }
                    history.drain(..split);
                    summary = text.clone();
                    let _ = app.emit(
                        "turn-event",
                        TurnEvent {
                            kind: "compacted",
                            tool: None,
                            text: Some(text),
                            input_tokens: None,
                            output_tokens: None,
                            message_id: None,
                        },
                    );
                }
                _ => {
                    // A user stop is not a compaction failure; the main loop
                    // reports the stop instead.
                    if !cancel.is_cancelled() {
                        let _ = app.emit(
                            "turn-event",
                            TurnEvent {
                                kind: "compaction_failed",
                                tool: None,
                                text: None,
                                input_tokens: None,
                                output_tokens: None,
                                message_id: None,
                            },
                        );
                    }
                }
            }
        }
        let mut system = system_base;
        if !summary.trim().is_empty() {
            system.push_str(
                "\n\nCompressed summary of the earlier conversation. Use it as context and \
                 continue seamlessly:\n\n",
            );
            system.push_str(&summary);
        }
        if let Some(agent) = agent.as_deref() {
            system.push_str("\n\n");
            system.push_str(&agent_system_section(agent));
        }
        let tool_definitions = if mode == "plan" || app_mode == "chat" {
            Vec::new()
        } else {
            let mut definitions = tools::definitions();
            if !skills.is_empty() {
                definitions.push(tools::skill_definition());
            }
            let mcp_definitions = app.state::<AppState>().mcp.lock().await.definitions();
            definitions.extend(mcp_definitions);
            definitions
        };
        let mut messages: Vec<ChatMessage> = history
            .iter()
            .map(|entry| entry.message.clone())
            .collect();
        // Tool calls and their results, in execution order, persisted with the
        // reply so the transcript survives restarts.
        let mut transcript: Vec<ContentBlock> = Vec::new();
        let mut response = String::new();
        let mut step_prompt = prompt;
        let mut step_attachments = attachments;
        let mut completed = false;
        let mut stopped = false;
        let mut usage_input = 0u64;
        let mut usage_output = 0u64;
        let mut rounds = 0usize;
        while rounds < MAX_TOOL_ROUNDS {
            rounds += 1;
            let request = ProviderRequest {
                model: model.clone(),
                prompt: std::mem::take(&mut step_prompt),
                attachments: std::mem::take(&mut step_attachments),
                system: Some(system.clone()),
                history: messages.clone(),
                tools: tool_definitions.clone(),
            };
            let (tx, mut rx) = tokio::sync::mpsc::channel(64);
            let provider = provider.clone();
            let cancel_round = cancel.clone();
            let task = tauri::async_runtime::spawn(async move {
                provider
                    .stream_turn(request, tx, cancel_round)
                    .await
            });
            let mut step_text = String::new();
            let mut calls: Vec<(String, String, serde_json::Value)> = Vec::new();
            let mut stop_reason = None;
            let mut saw_finished = false;
            let mut stream_cancelled = false;
            loop {
                let event = tokio::select! {
                    // Stop waiting as soon as the user asks; the provider is
                    // aborted below if it has not noticed the token yet.
                    biased;
                    _ = cancel.cancelled() => { stream_cancelled = true; break; }
                    event = rx.recv() => event,
                };
                let Some(event) = event else { break };
                match event {
                    ProviderEvent::TextDelta(text) => {
                        step_text.push_str(&text);
                        let _ = app.emit(
                            "turn-event",
                            TurnEvent {
                                kind: "text",
                                tool: None,
                                text: Some(text),
                                input_tokens: None,
                                output_tokens: None,
                                message_id: None,
                            },
                        );
                    }
                    ProviderEvent::ToolCall(ContentBlock::ToolUse { id, name, input }) => {
                        calls.push((id, name, input));
                    }
                    ProviderEvent::Usage {
                        input_tokens,
                        output_tokens,
                    } => {
                        usage_input = usage_input.max(input_tokens);
                        usage_output = usage_output.max(output_tokens);
                        let _ = app.emit(
                            "turn-event",
                            TurnEvent {
                                kind: "usage",
                                tool: None,
                                text: None,
                                input_tokens: Some(input_tokens),
                                output_tokens: Some(output_tokens),
                                message_id: None,
                            },
                        );
                    }
                    ProviderEvent::Finished {
                        stop_reason: reason,
                    } => {
                        saw_finished = true;
                        stop_reason = Some(reason);
                    }
                    _ => {}
                }
            }
            if stream_cancelled || cancel.is_cancelled() {
                stopped = true;
                task.abort();
            }
            let streamed = task.await;
            if stopped {
                break;
            }
            if !matches!(streamed, Ok(Ok(()))) || !saw_finished {
                break;
            }
            response.push_str(&step_text);
            if stop_reason != Some(StopReason::ToolUse) || calls.is_empty() {
                completed = true;
                break;
            }
            // The assistant message that asked for the tools, then one user
            // message carrying every result: the shape the API expects.
            let mut assistant_blocks: Vec<ContentBlock> = Vec::new();
            if !step_text.is_empty() {
                assistant_blocks.push(ContentBlock::Text(step_text.clone()));
            }
            for (id, name, input) in &calls {
                let block = ContentBlock::ToolUse {
                    id: id.clone(),
                    name: name.clone(),
                    input: input.clone(),
                };
                assistant_blocks.push(block.clone());
                transcript.push(block);
            }
            messages.push(ChatMessage {
                role: ChatRole::Assistant,
                content: step_text,
                blocks: assistant_blocks,
                attachments: Vec::new(),
            });
            let mut results: Vec<ContentBlock> = Vec::new();
            for (id, name, input) in calls {
                if cancel.is_cancelled() {
                    stopped = true;
                    break;
                }
                let event = |requires_approval: bool| TurnEvent {
                    kind: "tool_request",
                    tool: Some(ToolEvent {
                        id: id.clone(),
                        name: name.clone(),
                        input: input.clone(),
                        output: None,
                        is_error: None,
                        requires_approval: Some(requires_approval),
                    }),
                    text: None,
                    input_tokens: None,
                    output_tokens: None,
                    message_id: None,
                };
                let approved = match mode {
                    "auto" => {
                        let _ = app.emit("turn-event", event(false));
                        true
                    }
                    "manual" => {
                        let (gate_tx, gate_rx) = tokio::sync::oneshot::channel();
                        if let Ok(mut gates) = app.state::<AppState>().tool_gates.lock() {
                            gates.insert(id.clone(), gate_tx);
                        }
                        let _ = app.emit("turn-event", event(true));
                        let decision = tokio::select! {
                            _ = cancel.cancelled() => false,
                            result = tokio::time::timeout(
                                std::time::Duration::from_secs(TOOL_APPROVAL_TIMEOUT_SECS),
                                gate_rx,
                            ) => result
                                .ok()
                                .and_then(std::result::Result::ok)
                                .unwrap_or(false),
                        };
                        if let Ok(mut gates) = app.state::<AppState>().tool_gates.lock() {
                            gates.remove(&id);
                        }
                        if cancel.is_cancelled() {
                            stopped = true;
                            break;
                        }
                        decision
                    }
                    // Plan mode never offers tools; anything that slips
                    // through there is denied rather than run unasked.
                    _ => false,
                };
                if !approved {
                    let _ = app.emit(
                        "turn-event",
                        TurnEvent {
                            kind: "tool_denied",
                            tool: Some(ToolEvent {
                                id: id.clone(),
                                name: name.clone(),
                                input: input.clone(),
                                output: None,
                                is_error: Some(true),
                                requires_approval: None,
                            }),
                            text: None,
                            input_tokens: None,
                            output_tokens: None,
                            message_id: None,
                        },
                    );
                    results.push(ContentBlock::ToolResult {
                        tool_use_id: id,
                        content: "The user denied this tool call.".to_owned(),
                        is_error: true,
                    });
                    continue;
                }
                let root = workspace_root.clone();
                let extras = other_roots.clone();
                let exec_name = name.clone();
                let exec_input = input.clone();
                let outcome = tokio::select! {
                    outcome = async {
                        if exec_name == "Skill" {
                    // Skills are plain files: read the requested pack, which
                    // already caps its length.
                    let skill_name = exec_input
                        .get("skill")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                    let skills = skills.clone();
                    tokio::task::spawn_blocking(move || match skills.body(&skill_name) {
                        Some(text) => tools::ToolOutput::ok(text),
                        None => tools::ToolOutput::failed(format!("unknown skill `{skill_name}`")),
                    })
                    .await
                    .unwrap_or_else(|error| tools::ToolOutput {
                        text: format!("tool failed to run: {error}"),
                        is_error: true,
                    })
                } else if exec_name.starts_with("mcp__") {
                    // Resolve to a live client first, then call without the
                    // hub lock: MCP round trips can take a while.
                    let state = app.state::<AppState>();
                    let target = {
                        let hub = state.mcp.lock().await;
                        hub.client_for(&exec_name)
                    };
                    match target {
                        Some((client, raw)) => match client.call_tool(&raw, &exec_input).await {
                            Ok((text, is_error)) => tools::ToolOutput { text, is_error },
                            Err(error) => tools::ToolOutput::failed(error),
                        },
                        None => tools::ToolOutput::failed(format!(
                            "MCP tool `{exec_name}` is not available"
                        )),
                    }
                } else {
                    tokio::task::spawn_blocking(move || {
                        tools::execute(&root, &extras, &exec_name, &exec_input)
                    })
                    .await
                    .unwrap_or_else(|error| tools::ToolOutput {
                        text: format!("tool failed to run: {error}"),
                        is_error: true,
                    })
                        }
                    } => outcome,
                    // Tools cannot be aborted midway; stop waiting for this
                    // one and drop whatever it returns.
                    _ = cancel.cancelled() => {
                        stopped = true;
                        break;
                    }
                };
                let _ = app.emit(
                    "turn-event",
                    TurnEvent {
                        kind: "tool_result",
                        tool: Some(ToolEvent {
                            id: id.clone(),
                            name: name.clone(),
                            input: input.clone(),
                            output: Some(outcome.text.clone()),
                            is_error: Some(outcome.is_error),
                            requires_approval: None,
                        }),
                        text: None,
                        input_tokens: None,
                        output_tokens: None,
                        message_id: None,
                    },
                );
                results.push(ContentBlock::ToolResult {
                    tool_use_id: id,
                    content: outcome.text,
                    is_error: outcome.is_error,
                });
            }
            if stopped {
                break;
            }
            for result in &results {
                transcript.push(result.clone());
            }
            messages.push(ChatMessage {
                role: ChatRole::User,
                content: String::new(),
                blocks: results,
                attachments: Vec::new(),
            });
        }
        if !completed && rounds >= MAX_TOOL_ROUNDS {
            // Out of rounds while still working: keep everything done so far
            // and let the user ask for the rest instead of reporting a
            // provider failure after real progress.
            response.push_str(&format!(
                "\n\n[Stopped after {MAX_TOOL_ROUNDS} tool rounds. Send “continue” to keep going.]"
            ));
            completed = true;
        }
        // The ANSI decoder already filters markup; this guards providers that
        // deliver deltas through another path.
        let response = tool_markup::strip(&response);
        // A stopped turn keeps what it already produced, but only complete
        // tool pairs: an unanswered tool call would make the next request
        // invalid.
        if stopped {
            match transcript
                .iter()
                .rposition(|block| matches!(block, ContentBlock::ToolResult { .. }))
            {
                Some(last) => transcript.truncate(last + 1),
                None => transcript.clear(),
            }
        }
        let answered = completed
            || (stopped && (!response.trim().is_empty() || !transcript.is_empty()));
        let mut message_id = None;
        if answered && let Ok(store) = ConversationStore::open(&db) {
            message_id = if transcript.is_empty() {
                store.append(&conversation_key, "assistant", &response).ok()
            } else {
                let blocks =
                    serde_json::to_string(&transcript).unwrap_or_else(|_| "[]".to_owned());
                store
                    .append_turn(&conversation_key, "assistant", &response, &blocks, &[])
                    .ok()
            };
        }
        // Failed or interrupted turns still consume tokens the provider
        // reported, so the totals are stored before the terminal event.
        if usage_input > 0 || usage_output > 0 {
            if let Ok(store) = ConversationStore::open(&db) {
                let _ = store.add_token_usage(usage_input, usage_output);
            }
        }
        let state = app.state::<AppState>();
        if let Ok(mut inner) = state.inner.lock() {
            inner.response = response;
            inner.busy = false;
        }
        if let Ok(mut slot) = state.turn_cancel.lock()
            && slot.as_ref().map(|(owner, _)| *owner) == Some(turn)
        {
            *slot = None;
        }
        let kind = if stopped {
            "stopped"
        } else if completed {
            "finished"
        } else {
            "error"
        };
        let _ = app.emit(
            "turn-event",
            TurnEvent {
                kind,
                tool: None,
                text: if kind == "error" {
                    Some("Provider request failed".into())
                } else {
                    None
                },
                input_tokens: None,
                output_tokens: None,
                message_id,
            },
        );
    });
    Ok(marker)
}
/// Marks a stop request that arrived before the turn installed its token.
const STOP_PLACEHOLDER: u64 = u64::MAX;

/// Stops the running turn: the provider stream ends, pending tool waits are
/// released, and the UI receives a terminal `stopped` event.
#[tauri::command]
fn stop_turn(state: State<'_, AppState>) -> Result<()> {
    let mut slot = state.turn_cancel.lock().map_err(err)?;
    match slot.as_ref().map(|(owner, _)| *owner) {
        Some(owner) if owner != STOP_PLACEHOLDER => {
            if let Some((_, token)) = slot.as_ref() {
                token.cancel();
            }
        }
        // No turn has its token in place yet (the send command may still be
        // setting up): leave a marker the turn adopts when it installs one.
        _ if slot.is_none() => *slot = Some((STOP_PLACEHOLDER, CancellationToken::new())),
        _ => {}
    }
    Ok(())
}
/// Resolves a manual-mode tool call waiting for the user. Unknown or already
/// resolved ids are ignored, so a double click cannot approve twice.
#[tauri::command]
fn approve_tool(state: State<'_, AppState>, tool_id: String, approved: bool) -> Result<()> {
    let sender = state.tool_gates.lock().map_err(err)?.remove(&tool_id);
    if let Some(sender) = sender {
        let _ = sender.send(approved);
    }
    Ok(())
}
/// Flashes the taskbar button (and restores a minimized window) so an approval
/// requested while the user is in another app is noticed.
#[tauri::command]
fn request_attention(app: tauri::AppHandle) -> Result<()> {
    let Some(window) = app.get_webview_window("main") else {
        return Ok(());
    };
    if window.is_minimized().unwrap_or(false) || !window.is_visible().unwrap_or(true) {
        let _ = window.show();
        let _ = window.unminimize();
    }
    window
        .request_user_attention(Some(tauri::UserAttentionType::Critical))
        .map_err(err)?;
    Ok(())
}
/// Brings the main window back from the tray.
fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}
/// Adds the tray icon: left click reopens the window, right click offers
/// "open" and "quit". Closing the window only hides it, so work in progress
/// keeps running until the tray menu quits for real.
fn setup_tray(app: &tauri::App) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    let open = MenuItem::with_id(app, "show", "打开主窗口", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出 Muxi", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip("Muxi")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main_window(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}
fn main() {
    let db = directories::BaseDirs::new()
        .map(|b| b.home_dir().join(".muxi").join("muxi.db"))
        .unwrap_or_else(|| PathBuf::from("muxi.db"));
    if let Some(parent) = db.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).expect("state directory");
    }
    let workspaces = WorkspaceStore::open(&db)
        .and_then(|store| store.groups())
        .expect("workspace database");
    let active = (!workspaces.is_empty()).then_some(0);
    let rewind = active
        .and_then(|index| workspaces.get(index))
        .map(|group| load_rewind(&db, Path::new(&group.key())))
        .unwrap_or_default();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            setup_tray(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            // Only the main window minimizes to the tray; the source-control
            // window still closes normally.
            if window.label() == "main"
                && let tauri::WindowEvent::CloseRequested { api, .. } = event
            {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .manage(AppState {
            inner: Mutex::new(Inner {
                workspaces,
                active,
                busy: false,
                reads: HashMap::new(),
                rewind,
                prompt: None,
                response: String::new(),
            }),
            db,
            terminals: Arc::new(terminal::TerminalManager::default()),
            tool_gates: Mutex::new(HashMap::new()),
            mcp: tokio::sync::Mutex::new(mcp::McpHub::default()),
            mcp_started: std::sync::atomic::AtomicBool::new(false),
            turn_cancel: Mutex::new(None),
            turn_seq: std::sync::atomic::AtomicU64::new(0),
        })
        .invoke_handler(tauri::generate_handler![
            bootstrap,
            token_usage,
            agent_routes,
            save_agent_route,
            delete_agent_route,
            skills_list,
            skills_create,
            skills_open,
            skills_reveal,
            mcp_servers,
            mcp_save_server,
            mcp_delete_server,
            mcp_connect,
            mcp_disconnect,
            mcp_tools,
            create_workspace,
            delete_workspace,
            switch_workspace,
            add_project,
            remove_project,
            switch_project,
            absolute_path,
            reveal_path,
            open_path,
            terminal_open,
            terminal_write,
            terminal_resize,
            terminal_close,
            git_info,
            git_changes,
            git_overview,
            open_scm_window,
            git_commit,
            git_stage,
            git_unstage,
            git_rollback,
            git_discard,
            git_stage_all,
            git_unstage_all,
            git_discard_all,
            git_stash,
            git_diff,
            git_diff_full,
            git_revert_block,
            create_file,
            switch_git_branch,
            list_files,
            read_file,
            read_attachment,
            read_image,
            read_database,
            read_spreadsheet,
            read_document,
            save_file,
            send_prompt,
            stop_turn,
            approve_tool,
            request_attention,
            rewind_list,
            rewind_apply,
            voice::voice_listen,
            voice::voice_cancel
        ])
        .run(tauri::generate_context!())
        .expect("desktop application");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_modes_fall_back_to_manual() {
        assert_eq!(normalize_mode(None), "manual");
        assert_eq!(normalize_mode(Some("bogus")), "manual");
        assert_eq!(normalize_mode(Some("plan")), "plan");
        assert_eq!(normalize_mode(Some("auto")), "auto");
    }

    #[test]
    fn unknown_app_modes_fall_back_to_programmer() {
        assert_eq!(normalize_app_mode(None), "programmer");
        assert_eq!(normalize_app_mode(Some("bogus")), "programmer");
        assert_eq!(normalize_app_mode(Some("chat")), "chat");
        assert_eq!(normalize_app_mode(Some("agent")), "agent");
        assert_eq!(normalize_app_mode(Some("programmer")), "programmer");
    }

    #[test]
    fn composed_system_carries_mode_memory_and_summary() {
        let auto = build_system("auto", "", "", "", "programmer");
        assert!(auto.contains("Mode: auto"));
        let plan = build_system("plan", "workspace context", "", "", "programmer");
        assert!(plan.contains("Mode: plan"));
        assert!(plan.contains("Do not modify files"));
        assert!(plan.contains("workspace context"));
        let manual = build_system("manual", "", "Use tabs.", "Earlier work.", "programmer");
        assert!(manual.contains("Mode: manual"));
        assert!(manual.contains("wait for approval"));
        assert!(manual.contains("Use tabs."));
        assert!(manual.contains("Earlier work."));
        assert!(!build_system("auto", "", "", "", "programmer").contains("Compressed summary"));
    }

    #[test]
    fn chat_app_mode_omits_tools_but_agent_keeps_them() {
        let chat = build_system("manual", "", "", "", "chat");
        assert!(chat.contains("no tools in chat mode"));
        assert!(chat.contains("Session mode: chat"));
        assert!(!chat.contains("You have tools"));
        let agent = build_system("manual", "", "", "", "agent");
        assert!(agent.contains("Mode: manual"));
        assert!(agent.contains("You have tools"));
        let programmer = build_system("plan", "", "", "", "programmer");
        assert!(programmer.contains("no tools in plan mode"));
    }

    #[test]
    fn regeneration_reuses_the_prior_prompt_and_prefix() {
        let stored = |id: i64, role: &str, content: &str| ConversationMessage {
            id,
            role: role.to_owned(),
            content: content.to_owned(),
            blocks: "[]".to_owned(),
            attachments: Vec::new(),
            created_at: 0,
        };
        let conversation = Conversation {
            summary: "earlier context".into(),
            summary_upto: 0,
            messages: vec![
                stored(1, "user", "first prompt"),
                stored(2, "assistant", "first answer"),
                stored(3, "user", "second prompt"),
                stored(4, "assistant", "second answer"),
            ],
        };

        let source = regenerate_source(&conversation, 2).expect("older target");
        assert_eq!(source.prompt, "first prompt");
        assert_eq!(source.user_id, 1);
        assert_eq!(source.assistant_id, 2);
        assert!(source.history.is_empty());
        assert_eq!(source.summary, "earlier context");

        // A zero target means the newest answer.
        let source = regenerate_source(&conversation, 0).expect("newest target");
        assert_eq!(source.prompt, "second prompt");
        assert_eq!(source.user_id, 3);
        assert_eq!(source.assistant_id, 4);
        assert_eq!(source.history.len(), 2);
        assert_eq!(source.history[0].message.content, "first prompt");

        assert!(regenerate_source(&conversation, 99).is_err());
        let orphan = Conversation {
            summary: String::new(),
            summary_upto: 0,
            messages: vec![stored(7, "assistant", "orphan answer")],
        };
        assert!(regenerate_source(&orphan, 0).is_err());

        // A summary that covers the replaced answer must not leak into the
        // regenerated request.
        let summarized = Conversation {
            summary: "covers both turns".into(),
            summary_upto: 4,
            messages: vec![stored(1, "user", "q"), stored(2, "assistant", "a")],
        };
        let source = regenerate_source(&summarized, 0).expect("summarized target");
        assert!(source.summary.is_empty());
        assert!(source.history.is_empty());
    }

    #[test]
    fn unanswered_user_messages_are_flagged() {
        let entry = |id, role, content: &str| HistoryEntry {
            id,
            message: ChatMessage {
                role,
                content: content.to_owned(),
                blocks: Vec::new(),
                attachments: Vec::new(),
            },
        };
        let mut messages = vec![
            entry(1, ChatRole::User, "stale ask"),
            entry(2, ChatRole::User, "another stale ask"),
            entry(3, ChatRole::User, "answered ask"),
            entry(4, ChatRole::Assistant, "answer"),
            entry(5, ChatRole::User, "interrupted tail"),
        ];
        mark_interrupted_requests(&mut messages);
        assert!(messages[0].message.content.ends_with(INTERRUPTED_NOTE));
        assert!(messages[1].message.content.ends_with(INTERRUPTED_NOTE));
        assert_eq!(messages[2].message.content, "answered ask");
        assert_eq!(messages[3].message.content, "answer");
        assert!(messages[4].message.content.ends_with(INTERRUPTED_NOTE));
    }

    #[test]
    fn token_estimate_counts_wide_characters() {
        assert_eq!(estimate_tokens("abcdefgh"), 2);
        assert_eq!(estimate_tokens("中文字符"), 4);
        assert_eq!(estimate_tokens("abcd中文"), 3);
        assert_eq!(estimate_tokens(""), 0);
    }

    #[test]
    fn compaction_splits_before_the_recent_user_turn() {
        let entry = |id, role, content: String| HistoryEntry {
            id,
            message: ChatMessage {
                role,
                content,
                blocks: Vec::new(),
                attachments: Vec::new(),
            },
        };
        let mut messages = vec![
            entry(1, ChatRole::User, "alpha ".repeat(10_000)),
            entry(2, ChatRole::Assistant, "beta ".repeat(10_000)),
            entry(3, ChatRole::User, "recent question".to_owned()),
            entry(4, ChatRole::Assistant, "recent answer".to_owned()),
        ];
        let (split, cutoff) = split_for_compaction(&messages).expect("split");
        assert_eq!(cutoff, 2, "the two oldest messages are summarized");
        assert_eq!(split, 2);
        assert_eq!(messages[split].id, 3, "the tail starts at a user turn");

        // A tail that would start with an assistant turn is pulled into the
        // summary so the kept history starts cleanly at a user message.
        messages = vec![
            entry(1, ChatRole::User, "short".to_owned()),
            entry(2, ChatRole::Assistant, "x".repeat(COMPACT_KEEP_TOKENS * 4)),
            entry(3, ChatRole::User, "next".to_owned()),
            entry(4, ChatRole::Assistant, "answer".to_owned()),
        ];
        let (split, cutoff) = split_for_compaction(&messages).expect("split");
        assert_eq!(messages[split].message.role, ChatRole::User);
        assert!(cutoff < messages[split].id);

        assert!(split_for_compaction(&[]).is_none());
        let all = vec![entry(
            1,
            ChatRole::User,
            "x".repeat(COMPACT_KEEP_TOKENS * 4),
        )];
        assert_eq!(
            split_for_compaction(&all),
            Some((1, 1)),
            "an oversized single message is summarized entirely"
        );
    }

    #[test]
    fn workspace_context_lists_the_other_projects() {
        let base = std::env::temp_dir().join(format!("muxi-context-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let app = base.join("app");
        let web = base.join("web");
        std::fs::create_dir_all(app.join("src")).expect("app dir");
        std::fs::create_dir_all(web.join("node_modules/pkg")).expect("web dir");
        std::fs::write(app.join("src/main.rs"), "fn main() {}").expect("app file");
        std::fs::write(web.join("package.json"), "{}").expect("web file");
        std::fs::write(web.join("node_modules/pkg/index.js"), "").expect("noise file");

        let projects = vec![
            WorkspaceProject {
                name: "agent".to_owned(),
                path: app.clone(),
            },
            WorkspaceProject {
                name: "frontend".to_owned(),
                path: web.clone(),
            },
        ];
        let context = workspace_context(&app, &projects);
        assert!(context.contains("Active project:"));
        assert!(context.contains("src/main.rs"));
        assert!(context.contains("Project \"frontend\""));
        assert!(context.contains("package.json"));
        assert!(
            !context.contains("node_modules"),
            "dependency directories are skipped"
        );
        let system = build_system("auto", &context, "", "", "programmer");
        assert!(system.contains("one product developed together"));
        assert!(system.contains("Mode: auto"));

        assert!(
            workspace_context(&app, &projects[..1]).is_empty(),
            "a single project needs no cross-project context"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn git_info_reports_repo_branches() {
        if std::process::Command::new("git")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let base = std::env::temp_dir().join(format!("muxi-git-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("dir");
        assert!(!git_info_at(&base).repo, "plain directory is not a repo");
        std::process::Command::new("git")
            .arg("-C")
            .arg(&base)
            .args(["init", "-q"])
            .output()
            .expect("git init");
        std::process::Command::new("git")
            .arg("-C")
            .arg(&base)
            .args(["checkout", "-q", "-b", "topic"])
            .output()
            .expect("git checkout");
        let unborn = git_info_at(&base);
        assert!(unborn.repo, "a repository without commits is still a repo");
        assert_eq!(unborn.branch, "topic");
        assert!(unborn.branches.is_empty());
        std::process::Command::new("git")
            .arg("-C")
            .arg(&base)
            .args([
                "-c",
                "user.email=test@example.com",
                "-c",
                "user.name=Test",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "init",
            ])
            .output()
            .expect("git commit");
        let info = git_info_at(&base);
        assert!(info.repo);
        assert_eq!(info.branch, "topic");
        assert!(info.branches.iter().any(|branch| branch == "topic"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn status_header_yields_the_branch_name() {
        assert_eq!(status_branch("main").as_deref(), Some("main"));
        assert_eq!(
            status_branch("todo-monitor...origin/todo-monitor").as_deref(),
            Some("todo-monitor")
        );
        assert_eq!(
            status_branch("main...origin/main [ahead 2, behind 1]").as_deref(),
            Some("main")
        );
        assert_eq!(status_branch("main [ahead 3]").as_deref(), Some("main"));
        assert_eq!(
            status_branch("No commits yet on trunk").as_deref(),
            Some("trunk")
        );
        assert_eq!(status_branch("HEAD (no branch)"), None);
        assert_eq!(status_branch(""), None);
    }

    #[test]
    fn status_parser_marks_untracked_and_renames() {
        let parsed = parse_status_z(
            " M src/main.rs\0?? notes.txt\0R  src/new.rs\0src/old.rs\0MM both.txt\0",
        );
        assert_eq!(
            parsed,
            vec![
                GitChange {
                    path: "both.txt".into(),
                    status: "M".into(),
                    staged: true,
                    untracked: false
                },
                GitChange {
                    path: "both.txt".into(),
                    status: "M".into(),
                    staged: false,
                    untracked: false
                },
                GitChange {
                    path: "notes.txt".into(),
                    status: "U".into(),
                    staged: false,
                    untracked: true
                },
                GitChange {
                    path: "src/main.rs".into(),
                    status: "M".into(),
                    staged: false,
                    untracked: false
                },
                GitChange {
                    path: "src/new.rs".into(),
                    status: "R".into(),
                    staged: true,
                    untracked: false
                },
            ]
        );
        assert_eq!(parse_numstat("3\t1\tsrc/a.rs\n-\t-\tlogo.png\n"), (3, 1));
    }

    #[test]
    fn git_changes_and_commit_track_the_working_tree() {
        if std::process::Command::new("git")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let base = std::env::temp_dir().join(format!("muxi-git-changes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("dir");
        let git = |args: &[&str]| {
            std::process::Command::new("git")
                .arg("-C")
                .arg(&base)
                .args(args)
                .output()
                .expect("git command")
        };
        git(&["init", "-q"]);
        std::fs::write(base.join("tracked.txt"), "one\ntwo\n").expect("tracked");
        git(&["add", "."]);
        assert!(
            git(&[
                "-c",
                "user.email=test@example.com",
                "-c",
                "user.name=Test",
                "commit",
                "-q",
                "-m",
                "init",
            ])
            .status
            .success()
        );
        std::fs::write(base.join("tracked.txt"), "one\nthree\nfour\n").expect("edit");
        std::fs::write(base.join("untracked.txt"), "a\nb\nc\n").expect("untracked");

        let changes = git_changes_at(&base);
        assert!(changes.repo);
        assert_eq!(changes.files.len(), 2);
        assert_eq!(changes.insertions, 5);
        assert_eq!(changes.deletions, 1);
        assert!(changes.files.iter().any(|file| {
            file.path == "untracked.txt" && file.status == "U" && file.untracked && !file.staged
        }));
        assert!(changes.files.iter().any(|file| file.path == "tracked.txt"
            && file.status == "M"
            && !file.staged
            && !file.untracked));

        assert!(
            git_commit_at(&base, "snapshot", false).is_err(),
            "nothing is staged yet"
        );
        git_stage_at(&base, "tracked.txt").expect("stage tracked");
        git_stage_at(&base, "untracked.txt").expect("stage untracked");
        let staged = git_changes_at(&base);
        assert_eq!(staged.files.len(), 2);
        assert!(staged.files.iter().all(|file| file.staged));
        git_unstage_at(&base, "untracked.txt").expect("unstage untracked");
        assert!(git_changes_at(&base)
            .files
            .iter()
            .any(|file| file.path == "untracked.txt" && !file.staged));
        git_stage_at(&base, "untracked.txt").expect("stage untracked again");

        git_commit_at(&base, "snapshot", false).expect("commit staged changes");
        let clean = git_changes_at(&base);
        assert!(clean.files.is_empty());
        assert_eq!(clean.insertions, 0);
        assert_eq!(clean.deletions, 0);
        let log = git_log_at(&base, false);
        assert_eq!(log.first().map(|entry| entry.subject.as_str()), Some("snapshot"));
        // Amending rewrites the message even without staged changes.
        let before = git_log_at(&base, false).len();
        git_commit_at(&base, "amended snapshot", true).expect("amend message");
        let amended = git_log_at(&base, false);
        assert_eq!(
            amended.first().map(|entry| entry.subject.as_str()),
            Some("amended snapshot")
        );
        assert_eq!(amended.len(), before, "amend must replace the commit");

        // Discard restores tracked files and deletes untracked ones.
        std::fs::write(base.join("tracked.txt"), "rewritten\n").expect("edit again");
        git_discard_at(&base, "tracked.txt", false, false).expect("discard tracked");
        assert_eq!(
            std::fs::read_to_string(base.join("tracked.txt"))
                .expect("read")
                .replace("\r\n", "\n"),
            "one\nthree\nfour\n"
        );
        std::fs::write(base.join("scratch.txt"), "temp\n").expect("scratch");
        git_discard_at(&base, "scratch.txt", true, false).expect("discard untracked");
        assert!(!base.join("scratch.txt").exists());
        assert!(
            git_discard_at(&base, "tracked.txt", true, false).is_err(),
            "tracked files are never deleted as untracked"
        );

        // A staged edit is discarded back to HEAD as well.
        std::fs::write(base.join("tracked.txt"), "staged edit\n").expect("edit again");
        git_stage_at(&base, "tracked.txt").expect("stage edit");
        git_discard_at(&base, "tracked.txt", false, true).expect("discard staged");
        assert!(git_changes_at(&base).files.is_empty());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn git_rollback_returns_new_files_to_untracked() {
        if std::process::Command::new("git")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let base = std::env::temp_dir().join(format!("muxi-git-rollback-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("dir");
        let git = |args: &[&str]| {
            std::process::Command::new("git")
                .arg("-C")
                .arg(&base)
                .args(args)
                .output()
                .expect("git command")
        };
        git(&["init", "-q"]);
        std::fs::write(base.join("tracked.txt"), "one\n").expect("tracked");
        git(&["add", "."]);
        assert!(
            git(&[
                "-c",
                "user.email=test@example.com",
                "-c",
                "user.name=Test",
                "commit",
                "-q",
                "-m",
                "init",
            ])
            .status
            .success()
        );

        // A staged new file is listed under changes until it is rolled back.
        std::fs::write(base.join("added.txt"), "new\n").expect("added");
        git(&["add", "added.txt"]);
        let staged = git_changes_at(&base);
        assert!(staged.files.iter().any(|file| file.path == "added.txt"
            && file.staged
            && !file.untracked
            && file.status == "A"));

        git_rollback_at(&base, "added.txt").expect("rollback new file");
        let after = git_changes_at(&base);
        assert!(
            after
                .files
                .iter()
                .any(|file| file.path == "added.txt" && file.untracked),
            "rolled-back files become untracked"
        );
        assert_eq!(
            std::fs::read_to_string(base.join("added.txt"))
                .expect("read")
                .replace("\r\n", "\n"),
            "new\n",
            "rollback must keep the working copy"
        );

        // Files that exist in HEAD cannot become untracked without staging a
        // deletion, so rollback refuses them.
        std::fs::write(base.join("tracked.txt"), "two\n").expect("edit");
        assert!(git_rollback_at(&base, "tracked.txt").is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn git_diff_and_bulk_actions_cover_the_working_tree() {
        if std::process::Command::new("git")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let base = std::env::temp_dir().join(format!("muxi-git-diff-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("dir");
        let git = |args: &[&str]| {
            std::process::Command::new("git")
                .arg("-C")
                .arg(&base)
                .args(args)
                .output()
                .expect("git command")
        };
        git(&["init", "-q"]);
        std::fs::write(base.join("tracked.txt"), "one\ntwo\n").expect("tracked");
        git(&["add", "."]);
        assert!(
            git(&[
                "-c",
                "user.email=test@example.com",
                "-c",
                "user.name=Test",
                "commit",
                "-q",
                "-m",
                "init",
            ])
            .status
            .success()
        );
        std::fs::write(base.join("tracked.txt"), "one\nthree\n").expect("edit");
        std::fs::write(base.join("untracked.txt"), "a\nb\n").expect("untracked");

        let working = git_diff_at(&base, "tracked.txt", false).expect("working diff");
        assert!(working.text.contains("-two"), "{}", working.text);
        assert!(working.text.contains("+three"));
        assert!(!working.binary);
        let added = git_diff_at(&base, "untracked.txt", false).expect("untracked diff");
        assert!(added.text.contains("new file mode"));
        assert!(added.text.contains("+a"));
        assert!(git_diff_at(&base, "untracked.txt", true)
            .expect("staged diff")
            .text
            .is_empty());

        // Full-context diffs keep the untouched file body for side-by-side view.
        let long_text: String = format!(
            "{}\n",
            (1..=40)
                .map(|line| format!("line-{line:02}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
        std::fs::write(base.join("tracked.txt"), &long_text).expect("long file");
        git_stage_at(&base, "tracked.txt").expect("stage long file");
        git_commit_at(&base, "long file", false).expect("commit long file");
        std::fs::write(
            base.join("tracked.txt"),
            long_text.replace("line-20\n", "line-20-changed\n"),
        )
        .expect("edit long file");
        let full = git_diff_full_at(&base, "tracked.txt", "head").expect("full diff");
        assert!(full.text.contains(" line-01"), "{}", full.text);
        assert!(full.text.contains("-line-20\n"));
        assert!(full.text.contains("+line-20-changed"));
        assert!(
            !git_diff_at(&base, "tracked.txt", false)
                .expect("compact diff")
                .text
                .contains("line-01"),
            "the default diff keeps only three context lines"
        );
        let full_untracked =
            git_diff_full_at(&base, "untracked.txt", "head").expect("full untracked diff");
        assert!(full_untracked.text.contains("new file mode"));
        assert!(full_untracked.text.contains("+a"));

        git_stage_all_at(&base).expect("stage all");
        assert!(git_changes_at(&base).files.iter().all(|file| file.staged));
        assert!(git_diff_at(&base, "tracked.txt", true)
            .expect("cached diff")
            .text
            .contains("+line-20-changed"));
        git_unstage_all_at(&base).expect("unstage all");
        assert!(git_changes_at(&base).files.iter().all(|file| !file.staged));

        git_discard_all_at(&base).expect("discard all");
        assert!(git_changes_at(&base).files.is_empty());
        assert!(!base.join("untracked.txt").exists());

        std::fs::write(base.join("tracked.txt"), "one\nstash\n").expect("edit again");
        std::fs::write(base.join("scratch.txt"), "temp\n").expect("scratch");
        git_stash_at(&base).expect("stash");
        assert!(git_changes_at(&base).files.is_empty());
        assert!(!base.join("scratch.txt").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn git_revert_block_restores_a_single_change() {
        if std::process::Command::new("git")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let base = std::env::temp_dir().join(format!("muxi-git-revert-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("dir");
        let git = |args: &[&str]| {
            std::process::Command::new("git")
                .arg("-C")
                .arg(&base)
                .args(args)
                .output()
                .expect("git command")
        };
        git(&["init", "-q"]);
        let file = base.join("tracked.txt");
        let original = "a\nb\nc\nd\n";
        std::fs::write(&file, original).expect("tracked");
        git(&["add", "."]);
        assert!(
            git(&[
                "-c",
                "user.email=test@example.com",
                "-c",
                "user.name=Test",
                "commit",
                "-q",
                "-m",
                "init",
            ])
            .status
            .success()
        );

        // Modified line: replace the working "B" with HEAD's "b".
        std::fs::write(&file, "a\nB\nc\nd\n").expect("modify");
        git_revert_block_at(&base, "tracked.txt", 2, 1, 1, 1).expect("revert modify");
        assert_eq!(std::fs::read_to_string(&file).expect("read"), original);

        // Pure addition: drop the inserted line, keeping the rest untouched.
        std::fs::write(&file, "a\nb\nb2\nc\nd\n").expect("insert");
        git_revert_block_at(&base, "tracked.txt", 0, 0, 2, 1).expect("revert insert");
        assert_eq!(std::fs::read_to_string(&file).expect("read"), original);

        // Pure deletion: put the removed line back before "c".
        std::fs::write(&file, "a\nc\nd\n").expect("delete");
        git_revert_block_at(&base, "tracked.txt", 2, 1, 1, 0).expect("revert delete");
        assert_eq!(std::fs::read_to_string(&file).expect("read"), original);

        // A missing final newline survives the round trip.
        std::fs::write(&file, "a\nb\nc\nd").expect("no newline");
        git_revert_block_at(&base, "tracked.txt", 4, 1, 3, 1).expect("revert last line");
        assert_eq!(std::fs::read_to_string(&file).expect("read"), "a\nb\nc\nd");

        // Untracked files can have their added lines reverted to nothing.
        std::fs::write(base.join("new.txt"), "x\ny\n").expect("new file");
        git_revert_block_at(&base, "new.txt", 0, 0, 0, 2).expect("revert new file");
        assert_eq!(std::fs::read_to_string(base.join("new.txt")).expect("read"), "");

        // Stale blocks and paths outside the project are rejected.
        assert!(git_revert_block_at(&base, "tracked.txt", 2, 1, 999, 1).is_err());
        assert!(git_revert_block_at(&base, "../outside.txt", 0, 0, 0, 1).is_err());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn path_resolution_accepts_directories_and_rejects_escape() {
        let base = std::env::temp_dir().join(format!("muxi-resolve-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("root");
        std::fs::create_dir_all(root.join("src")).expect("src dir");
        std::fs::write(root.join("src/main.rs"), "fn main() {}").expect("file");
        std::fs::write(base.join("outside.txt"), "").expect("outside file");

        assert!(resolve(&root, "src/main.rs").is_ok());
        assert!(resolve_entry(&root, "src").is_ok(), "directories resolve");
        assert!(resolve(&root, "src").is_err(), "resolve is files only");
        assert!(resolve_entry(&root, "../outside.txt").is_err());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn rewind_targets_display_relative_to_the_containing_project() {
        let roots = vec![
            PathBuf::from("C:\\work\\agent"),
            PathBuf::from("C:\\work\\web"),
        ];
        assert_eq!(
            relative_to_projects(Path::new("C:\\work\\web\\src\\main.ts"), &roots),
            "src/main.ts",
            "the project that contains the file wins"
        );
        assert_eq!(
            relative_to_projects(Path::new("C:\\work\\other\\file.txt"), &roots),
            "C:/work/other/file.txt",
            "paths outside the workspace stay absolute"
        );
    }

    #[test]
    fn rewind_history_survives_a_reload_per_workspace() {
        let base = std::env::temp_dir().join(format!("muxi-rewind-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("temp dir");
        let db = base.join("muxi.db");
        let first = Path::new("C:/work/a");
        let second = Path::new("C:/work/b");

        let mut log = rewind::RewindLog::default();
        log.push_checkpoint_marked("reload me", Some("earlier".into()), "reply".into(), Some(7));
        log.record_write(Path::new("C:/work/a/src/main.rs"), "old", "new");
        save_rewind(&db, first, &log);

        let restored = load_rewind(&db, first);
        assert_eq!(restored.len(), 1, "checkpoints are restored after restart");
        assert_eq!(restored.checkpoint(0).prompt, "reload me");
        assert_eq!(restored.checkpoint(0).conversation_marker(), Some(7));
        assert_eq!(
            restored.restore_targets(0),
            vec![(PathBuf::from("C:/work/a/src/main.rs"), "old".to_owned())]
        );
        assert!(
            load_rewind(&db, second).is_empty(),
            "history is per project"
        );

        clear_rewind(&db, first);
        assert!(
            load_rewind(&db, first).is_empty(),
            "branch switches clear it"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn older_turns_get_conversation_only_checkpoints() {
        let messages = vec![
            ConversationMessage {
                id: 1,
                role: "user".into(),
                content: "first".into(),
                blocks: "[]".to_owned(),
                attachments: Vec::new(),
                created_at: 0,
            },
            ConversationMessage {
                id: 2,
                role: "assistant".into(),
                content: "answer".into(),
                blocks: "[]".to_owned(),
                attachments: Vec::new(),
                created_at: 0,
            },
            ConversationMessage {
                id: 3,
                role: "user".into(),
                content: "second".into(),
                blocks: "[]".to_owned(),
                attachments: Vec::new(),
                created_at: 0,
            },
        ];
        let mut persisted = rewind::RewindLog::default();
        persisted.push_checkpoint_marked("second", Some("first".into()), "answer".into(), Some(3));
        persisted.record_write(Path::new("a.txt"), "old", "new");

        let merged = merge_conversation_checkpoints(persisted, &messages);
        assert_eq!(merged.len(), 2, "each user turn is rewindable");
        assert_eq!(merged.checkpoint(0).prompt, "first");
        assert_eq!(merged.checkpoint(0).conversation_marker(), Some(1));
        assert_eq!(
            merged.restore_targets(0),
            vec![(PathBuf::from("a.txt"), "old".to_owned())],
            "rewinding to the first turn undoes later tracked writes too"
        );
        assert_eq!(merged.checkpoint(1).prompt, "second");
        assert_eq!(
            merged.restore_targets(1),
            vec![(PathBuf::from("a.txt"), "old".to_owned())],
            "a persisted checkpoint keeps its tracked changes"
        );
        let only_history = merge_conversation_checkpoints(rewind::RewindLog::default(), &messages);
        assert_eq!(only_history.len(), 2);
        assert!(
            only_history.restore_targets(0).is_empty(),
            "rebuilt history has no tracked writes"
        );
    }

    #[test]
    fn stored_history_is_rewindable_after_reload() {
        let base = std::env::temp_dir().join(format!("muxi-reload-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("temp dir");
        let db = base.join("muxi.db");
        let workspace = Path::new("C:/work/history");
        let store = ConversationStore::open(&db).expect("conversation store");
        let first = store.append(workspace, "user", "one").expect("first");
        store
            .append(workspace, "assistant", "reply")
            .expect("reply");
        let second = store.append(workspace, "user", "two").expect("second");

        let log = load_rewind(&db, workspace);
        assert_eq!(log.len(), 2, "every stored user turn becomes a checkpoint");
        assert_eq!(log.checkpoint(0).conversation_marker(), Some(first));
        assert_eq!(log.checkpoint(1).conversation_marker(), Some(second));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn base64_encoding_matches_reference_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foob"), "Zm9vYg==");
        assert_eq!(base64_encode(b"fooba"), "Zm9vYmE=");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64_encode(&[0, 255, 16]), "AP8Q");
    }

    #[test]
    fn attachments_are_validated_before_sending() {
        let image = |name: &str, media_type: &str, data: &str| AttachmentInput {
            name: name.to_owned(),
            media_type: media_type.to_owned(),
            kind: "image".to_owned(),
            data: data.to_owned(),
        };
        let converted = validate_attachments(&[AttachmentInput {
            name: "../secret/screen.png".to_owned(),
            media_type: "IMAGE/PNG".to_owned(),
            kind: "image".to_owned(),
            data: "aW1n".to_owned(),
        }])
        .expect("valid image");
        assert_eq!(converted.len(), 1);
        assert_eq!(converted[0].name, "screen.png");
        assert_eq!(converted[0].kind, AttachmentKind::Image);
        assert_eq!(converted[0].media_type, "image/png");

        let text = validate_attachments(&[AttachmentInput {
            name: "notes.txt".to_owned(),
            media_type: "text/plain".to_owned(),
            kind: "text".to_owned(),
            data: "hello".to_owned(),
        }])
        .expect("valid text");
        assert_eq!(text[0].kind, AttachmentKind::Text);

        assert!(validate_attachments(&[image("a.svg", "image/svg+xml", "x")]).is_err());
        assert!(
            validate_attachments(&[AttachmentInput {
                name: "bad.bin".to_owned(),
                media_type: "application/octet-stream".to_owned(),
                kind: "binary".to_owned(),
                data: "x".to_owned(),
            }])
            .is_err()
        );
        let too_many: Vec<AttachmentInput> = (0..=MAX_ATTACHMENTS)
            .map(|index| image(&format!("{index}.png"), "image/png", "aW1n"))
            .collect();
        assert!(validate_attachments(&too_many).is_err());
        let oversized = image(
            "big.png",
            "image/png",
            &"A".repeat(MAX_IMAGE_BYTES / 3 * 4 + 4),
        );
        assert!(validate_attachments(&[oversized]).is_err());
    }

    #[test]
    fn stored_history_carries_attachments_to_the_provider() {
        let conversation = Conversation {
            summary: String::new(),
            summary_upto: 0,
            messages: vec![ConversationMessage {
                id: 7,
                role: "user".to_owned(),
                content: "look".to_owned(),
                blocks: "[]".to_owned(),
                created_at: 0,
                attachments: vec![
                    StoredAttachment {
                        name: "screen.png".to_owned(),
                        media_type: "image/png".to_owned(),
                        kind: "image".to_owned(),
                        data: "aW1n".to_owned(),
                    },
                    StoredAttachment {
                        name: "notes.txt".to_owned(),
                        media_type: "text/plain".to_owned(),
                        kind: "text".to_owned(),
                        data: "hi".to_owned(),
                    },
                ],
            }],
        };
        let history = history_entries(&conversation);
        assert_eq!(history.len(), 1);
        let attachments = &history[0].message.attachments;
        assert_eq!(attachments.len(), 2);
        assert_eq!(attachments[0].kind, AttachmentKind::Image);
        assert_eq!(attachments[1].kind, AttachmentKind::Text);
        assert_eq!(attachments[1].data, "hi");
    }

    #[test]
    fn agent_instructions_are_optional_trimmed_and_capped() {
        assert_eq!(normalize_agent_instructions(None).expect("none"), None);
        assert_eq!(
            normalize_agent_instructions(Some("   ")).expect("blank"),
            None
        );
        assert_eq!(
            normalize_agent_instructions(Some("  Answer in Chinese.  ")).expect("trimmed"),
            Some("Answer in Chinese.".to_owned())
        );
        let too_long = "a".repeat(MAX_AGENT_INSTRUCTIONS + 1);
        assert!(normalize_agent_instructions(Some(&too_long)).is_err());
        let at_limit = "a".repeat(MAX_AGENT_INSTRUCTIONS);
        assert!(normalize_agent_instructions(Some(&at_limit)).is_ok());
    }

    #[test]
    fn agent_instructions_become_a_system_section() {
        let section = agent_system_section("Always answer in Chinese.");
        assert!(section.contains("Custom instructions from the user"));
        assert!(section.ends_with("Always answer in Chinese."));
        let mut system = build_system("manual", "", "", "", "programmer");
        system.push_str("\n\n");
        system.push_str(&section);
        assert!(system.contains("Mode: manual"));
        assert!(system.contains("Always answer in Chinese."));
    }

    #[test]
    fn stored_assistant_markup_is_stripped_from_history() {
        let conversation = Conversation {
            summary: String::new(),
            summary_upto: 0,
            messages: vec![ConversationMessage {
                id: 3,
                role: "assistant".to_owned(),
                content: "Let me look.\n\n<｜｜DSML｜｜ calls>\n<｜｜DSML｜｜ invoke name=\"Bash\">\n</｜｜DSML｜｜ invoke>\n</｜｜DSML｜｜ calls>".to_owned(),
                blocks: "[]".to_owned(),
                attachments: Vec::new(),
                created_at: 0,
            }],
        };
        let history = history_entries(&conversation);
        assert_eq!(history[0].message.content, "Let me look.\n\n");
    }

    #[test]
    fn system_prompt_forbids_tool_markup() {
        let system = build_system("manual", "", "", "", "programmer");
        assert!(system.contains("Never print tool-call markup"), "{system}");
        assert!(system.contains("DSML"), "{system}");
        assert!(system.contains("You have tools"), "{system}");
        let plan = build_system("plan", "", "", "", "programmer");
        assert!(plan.contains("no tools in plan mode"), "{plan}");
    }

    #[test]
    fn route_urls_are_normalized_to_a_base() {
        assert_eq!(
            normalize_route_url(" https://api.example/ ").unwrap(),
            "https://api.example"
        );
        assert_eq!(
            normalize_route_url("https://api.example/v1").unwrap(),
            "https://api.example"
        );
        assert_eq!(
            normalize_route_url("https://api.example/v1/messages/").unwrap(),
            "https://api.example"
        );
        assert_eq!(
            normalize_route_url("http://localhost:8080/anthropic/").unwrap(),
            "http://localhost:8080/anthropic"
        );
        for bad in ["", "api.example", "ftp://x", "https://", "https:///v1"] {
            assert!(normalize_route_url(bad).is_err(), "accepted {bad}");
        }
    }

    #[test]
    fn route_views_and_model_options_never_contain_the_key() {
        let routes = vec![AgentRoute {
            id: 7,
            name: "Vendor".into(),
            base_url: "https://vendor.example".into(),
            api_key: "super-secret-key".into(),
            model: "vendor-model".into(),
            auth: "bearer".into(),
        }];
        let json = serde_json::to_string(&agent_route_views(&routes)).expect("serialize");
        assert!(!json.contains("super-secret-key"), "{json}");
        assert!(!json.contains("apiKey"), "{json}");
        assert!(json.contains(r#""hasKey":true"#), "{json}");
        let options = agent_route_models(&routes);
        assert_eq!(options[0].id, "route:7");
        assert_eq!(options[0].name, "Vendor");
        assert_eq!(options[0].model, "vendor-model");
    }

    #[test]
    fn a_custom_route_resolves_to_its_own_model() {
        let base = std::env::temp_dir().join(format!("muxi-route-provider-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("temp dir");
        let db = base.join("muxi.db");
        let id = AgentRouteStore::open(&db)
            .and_then(|store| {
                store.insert(
                    "Vendor",
                    "https://vendor.example",
                    "route-secret",
                    "vendor-model",
                    "bearer",
                )
            })
            .expect("route");

        let (_, label, model) =
            provider(Path::new("."), &db, Some(&format!("route:{id}"))).expect("provider");
        assert_eq!(label, "anthropic");
        assert_eq!(model, "vendor-model");
        assert!(
            provider(Path::new("."), &db, Some("route:999")).is_err(),
            "missing routes must not fall back silently"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn image_previews_expose_a_browser_mime_type() {
        assert_eq!(image_media_type(Path::new("a/b/Pic.PNG")), Some("image/png"));
        assert_eq!(image_media_type(Path::new("photo.jpeg")), Some("image/jpeg"));
        assert_eq!(image_media_type(Path::new("icon.ico")), Some("image/x-icon"));
        assert_eq!(image_media_type(Path::new("notes.txt")), None);
        assert_eq!(image_media_type(Path::new("noext")), None);
    }

    #[test]
    fn database_preview_reads_tables_rows_and_views() {
        let base = std::env::temp_dir().join(format!("muxi-db-preview-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("temp dir");
        let path = base.join("demo.db");
        {
            let connection = Connection::open(&path).expect("db");
            connection
                .execute_batch(
                    "CREATE TABLE people (id INTEGER PRIMARY KEY, name TEXT, score REAL, photo BLOB);
                     INSERT INTO people (name, score, photo) VALUES ('Ada', 9.5, NULL), ('Lin', 8.0, x'0102');
                     CREATE VIEW scorers AS SELECT name, score FROM people;",
                )
                .expect("schema");
        }
        let preview = database_preview(&path, None).expect("preview");
        assert_eq!(preview.tables.len(), 2);
        let people = preview.table.expect("selected table");
        assert_eq!(people.name, "people");
        assert_eq!(
            people
                .columns
                .iter()
                .map(|column| column.name.as_str())
                .collect::<Vec<_>>(),
            ["id", "name", "score", "photo"]
        );
        assert_eq!(people.total, 2);
        assert!(!people.truncated);
        assert!(
            people
                .rows
                .iter()
                .any(|row| row[1].as_deref() == Some("Ada"))
        );
        assert!(
            people
                .rows
                .iter()
                .any(|row| row[3].as_deref() == Some("<blob 2 bytes>"))
        );
        let view = database_preview(&path, Some("scorers"))
            .expect("view preview")
            .table
            .expect("view data");
        assert_eq!(view.name, "scorers");
        assert_eq!(view.rows.len(), 2);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn database_preview_reports_a_file_that_is_not_sqlite() {
        let base = std::env::temp_dir().join(format!("muxi-db-broken-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("temp dir");
        let path = base.join("broken.db");
        std::fs::write(&path, b"this is not a database").expect("write");
        assert!(database_preview(&path, None).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn document_blocks_extract_paragraphs_headings_and_tables() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
<w:body>
<w:p><w:pPr><w:pStyle w:val="Heading2"/></w:pPr><w:r><w:t>Intro &amp; more</w:t></w:r></w:p>
<w:p><w:r><w:t>Hello</w:t></w:r><w:r><w:tab/><w:t>world</w:t></w:r></w:p>
<w:tbl>
<w:tr><w:tc><w:p><w:r><w:t>A1</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>B1</w:t></w:r></w:p></w:tc></w:tr>
<w:tr><w:tc><w:p><w:r><w:t>A2</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>B2</w:t></w:r></w:p></w:tc></w:tr>
</w:tbl>
<w:p><w:r><w:t>After</w:t></w:r></w:p>
</w:body></w:document>"#;
        let (blocks, truncated) = document_blocks(xml).expect("parse");
        assert!(!truncated);
        assert_eq!(blocks.len(), 4);
        match &blocks[0] {
            DocBlock::Paragraph { text, level } => {
                assert_eq!(text, "Intro & more");
                assert_eq!(*level, 2);
            }
            _ => panic!("expected heading"),
        }
        match &blocks[1] {
            DocBlock::Paragraph { text, level } => {
                assert_eq!(text, "Hello\tworld");
                assert_eq!(*level, 0);
            }
            _ => panic!("expected paragraph"),
        }
        match &blocks[2] {
            DocBlock::Table { rows } => {
                assert_eq!(rows, &[vec!["A1".to_owned(), "B1".to_owned()], vec!["A2".to_owned(), "B2".to_owned()]]);
            }
            _ => panic!("expected table"),
        }
        match &blocks[3] {
            DocBlock::Paragraph { text, level } => {
                assert_eq!(text, "After");
                assert_eq!(*level, 0);
            }
            _ => panic!("expected trailing paragraph"),
        }
    }

    #[test]
    fn sheet_labels_cells_and_document_errors_are_explicit() {
        assert_eq!(sheet_column_label(0), "A");
        assert_eq!(sheet_column_label(25), "Z");
        assert_eq!(sheet_column_label(26), "AA");
        assert_eq!(sheet_column_label(27), "AB");
        assert_eq!(sheet_column_label(51), "AZ");
        assert_eq!(sheet_column_label(52), "BA");
        assert_eq!(sheet_column_label(701), "ZZ");
        assert_eq!(sheet_column_label(702), "AAA");
        assert_eq!(sheet_cell(&Data::Empty), None);
        assert_eq!(sheet_cell(&Data::Int(42)).as_deref(), Some("42"));
        assert_eq!(sheet_cell(&Data::Float(1.5)).as_deref(), Some("1.5"));
        assert_eq!(sheet_cell(&Data::Bool(true)).as_deref(), Some("true"));
        use calamine::{ExcelDateTime, ExcelDateTimeType};
        let date = ExcelDateTime::new(45943.5, ExcelDateTimeType::DateTime, false);
        assert_eq!(
            sheet_cell(&Data::DateTime(date)).as_deref(),
            Some("2025-10-13 12:00:00")
        );
        let time = ExcelDateTime::new(0.5, ExcelDateTimeType::DateTime, false);
        assert_eq!(sheet_cell(&Data::DateTime(time)).as_deref(), Some("12:00:00"));
        let duration = ExcelDateTime::new(1.5, ExcelDateTimeType::TimeDelta, false);
        assert_eq!(
            sheet_cell(&Data::DateTime(duration)).as_deref(),
            Some("36:00:00")
        );
        let long = "x".repeat(DB_CELL_CHARS + 2);
        let clipped = sheet_cell(&Data::String(long)).expect("text");
        assert_eq!(clipped.chars().count(), DB_CELL_CHARS + 1);
        assert!(clipped.ends_with('…'));
        assert!(document_preview(Path::new("legacy.doc")).is_err());
        assert!(spreadsheet_preview(Path::new("notes.txt"), None).is_err());
    }
}
