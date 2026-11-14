#![allow(dead_code)]
mod ccswitch;
#[path = "../../../crates/muxi/src/config.rs"]
mod config;
mod memory;
#[path = "../../../crates/muxi-tui/src/rewind.rs"]
mod rewind;

use calamine::{Data, Reader, open_workbook_auto};
use muxi_provider::{
    Attachment, AttachmentKind, ChatMessage, ChatRole, MockProvider, Provider, ProviderEvent,
    ProviderRequest,
    anthropic::{AnthropicAuthKind, AnthropicConfig, AnthropicProvider},
    tool_markup,
};
use muxi_store::{
    AgentRoute, AgentRouteStore, Conversation, ConversationMessage, ConversationStore, RewindStore,
    StoredAttachment, WorkspaceGroup, WorkspaceProject, WorkspaceStore,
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
}
struct Inner {
    workspaces: Vec<WorkspaceGroup>,
    active: Option<usize>,
    busy: bool,
    reads: HashMap<PathBuf, String>,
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
fn build_system(mode: &str, context: &str, memory: &str, summary: &str) -> String {
    let mut parts = vec![
        mode_instruction(mode).to_owned(),
        "This client has no tools or function calling. Never print tool-call markup, \
         function-call syntax or DSML tags such as <｜｜DSML｜｜ calls> or <｜｜DSML｜｜ invoke>; \
         they are shown to the user as raw text. Answer in plain text, and if you need a file \
         that is not already in the context, ask the user to open or paste it."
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
    conversation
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
                attachments: message
                    .attachments
                    .iter()
                    .map(provider_attachment)
                    .collect(),
            },
        })
        .collect()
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
) -> std::result::Result<(String, bool, u64, u64), muxi_provider::ProviderError> {
    let provider = provider.clone();
    let (tx, mut rx) = tokio::sync::mpsc::channel(64);
    let task = tauri::async_runtime::spawn(async move {
        provider
            .stream_turn(request, tx, CancellationToken::new())
            .await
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
fn git_stdout(root: &Path, args: &[&str]) -> Option<String> {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}
fn git_info_at(root: &Path) -> GitInfo {
    let empty = GitInfo {
        repo: false,
        branch: String::new(),
        branches: Vec::new(),
    };
    let Some(inside) = git_stdout(root, &["rev-parse", "--is-inside-work-tree"]) else {
        return empty;
    };
    if inside != "true" {
        return empty;
    }
    // `rev-parse --abbrev-ref HEAD` fails on a repository without commits, so
    // read the HEAD ref directly and fall back to the detached commit id.
    let branch = git_stdout(root, &["symbolic-ref", "--short", "-q", "HEAD"])
        .or_else(|| git_stdout(root, &["rev-parse", "--short", "HEAD"]))
        .unwrap_or_default();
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
#[tauri::command]
fn bootstrap(state: State<'_, AppState>) -> Result<Bootstrap> {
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
    Ok(Bootstrap {
        workspaces,
        active: inner.active,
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
fn git_info(state: State<'_, AppState>) -> Result<GitInfo> {
    let root = {
        let inner = state.inner.lock().map_err(err)?;
        root(&inner)?.to_path_buf()
    };
    Ok(git_info_at(&root))
}
#[tauri::command]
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
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(&root)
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
            if entry.file_name() != ".git" && entry.file_name() != "target" {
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
#[tauri::command]
fn list_files(state: State<'_, AppState>) -> Result<Vec<String>> {
    let inner = state.inner.lock().map_err(err)?;
    let root = root(&inner)?;
    let mut files = Vec::new();
    walk(root, root, 0, &mut files).map_err(err)?;
    files.sort();
    Ok(files)
}
#[tauri::command]
fn read_file(state: State<'_, AppState>, path: String) -> Result<String> {
    let mut inner = state.inner.lock().map_err(err)?;
    let p = resolve(root(&inner)?, &path)?;
    let data = std::fs::read_to_string(&p).map_err(err)?;
    inner.reads.insert(p, data.clone());
    Ok(data)
}
#[tauri::command]
fn save_file(state: State<'_, AppState>, path: String, content: String) -> Result<()> {
    let mut inner = state.inner.lock().map_err(err)?;
    let p = resolve(root(&inner)?, &path)?;
    let before = std::fs::read_to_string(&p).map_err(err)?;
    if inner.reads.get(&p) != Some(&before) {
        return Err("File changed on disk or has not been read; reload before saving".into());
    }
    std::fs::write(&p, &content).map_err(err)?;
    let workspace = root(&inner)?.to_path_buf();
    inner.rewind.record_write(&p, &before, &content);
    save_rewind(&state.db, &workspace, &inner.rewind);
    inner.reads.insert(p, content);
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

#[tauri::command]
fn read_image(state: State<'_, AppState>, path: String) -> Result<ImagePreview> {
    let target = {
        let inner = state.inner.lock().map_err(err)?;
        resolve(root(&inner)?, &path)?
    };
    image_preview(&target)
}

#[tauri::command]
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

#[tauri::command]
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

#[tauri::command]
fn read_document(state: State<'_, AppState>, path: String) -> Result<DocumentPreview> {
    let target = {
        let inner = state.inner.lock().map_err(err)?;
        resolve(root(&inner)?, &path)?
    };
    document_preview(&target)
}

#[tauri::command]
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
#[tauri::command]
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
            inner.reads.insert(p, content);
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
        marker,
    ) = {
        let mut inner = state.inner.lock().map_err(err)?;
        if inner.busy {
            return Err("A request is in progress".into());
        }
        let workspace_root = root(&inner)?.to_path_buf();
        let (p, _, m) = provider(&workspace_root, &db, model_choice.as_deref())?;
        let projects = active_group(&inner)?.projects.clone();
        let context = workspace_context(&workspace_root, &projects);
        let other_roots = other_project_roots(&inner, &workspace_root)?;
        let memory = memory::load_for(&workspace_root, &other_roots);
        let system_base = build_system(mode, &context, &memory, "");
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
            marker,
        )
    };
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
            };
            let compaction = collect_turn(&provider, request).await;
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
                            text: Some(text),
                            input_tokens: None,
                            output_tokens: None,
                            message_id: None,
                        },
                    );
                }
                _ => {
                    let _ = app.emit(
                        "turn-event",
                        TurnEvent {
                            kind: "compaction_failed",
                            text: None,
                            input_tokens: None,
                            output_tokens: None,
                            message_id: None,
                        },
                    );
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
        let request = ProviderRequest {
            model,
            prompt: prompt.clone(),
            attachments,
            system: Some(system),
            history: history.iter().map(|entry| entry.message.clone()).collect(),
        };
        let (tx, mut rx) = tokio::sync::mpsc::channel(64);
        let task = tauri::async_runtime::spawn(async move {
            provider
                .stream_turn(request, tx, CancellationToken::new())
                .await
        });
        let mut response = String::new();
        let mut finished = false;
        let mut usage_input = 0u64;
        let mut usage_output = 0u64;
        while let Some(event) = rx.recv().await {
            let event = match event {
                ProviderEvent::TextDelta(text) => {
                    response.push_str(&text);
                    Some(TurnEvent {
                        kind: "text",
                        text: Some(text),
                        input_tokens: None,
                        output_tokens: None,
                        message_id: None,
                    })
                }
                ProviderEvent::Usage {
                    input_tokens,
                    output_tokens,
                } => {
                    usage_input = usage_input.max(input_tokens);
                    usage_output = usage_output.max(output_tokens);
                    Some(TurnEvent {
                        kind: "usage",
                        text: None,
                        input_tokens: Some(input_tokens),
                        output_tokens: Some(output_tokens),
                        message_id: None,
                    })
                }
                ProviderEvent::Finished { .. } => {
                    finished = true;
                    None
                }
                _ => None,
            };
            if let Some(event) = event {
                let _ = app.emit("turn-event", event);
            }
        }
        let result = task.await;
        let completed = matches!(result, Ok(Ok(()))) && finished;
        // The ANSI decoder already filters markup; this guards providers that
        // deliver deltas through another path.
        let response = tool_markup::strip(&response);
        let mut message_id = None;
        if completed && let Ok(store) = ConversationStore::open(&db) {
            message_id = store.append(&conversation_key, "assistant", &response).ok();
        }
        // Failed or interrupted turns still consume tokens the provider
        // reported, so the totals are stored before the terminal event.
        if usage_input > 0 || usage_output > 0 {
            if let Ok(store) = ConversationStore::open(&db) {
                let _ = store.add_token_usage(usage_input, usage_output);
            }
        }
        if let Ok(mut inner) = app.state::<AppState>().inner.lock() {
            inner.response = response;
            inner.busy = false;
        }
        let kind = if completed { "finished" } else { "error" };
        let _ = app.emit(
            "turn-event",
            TurnEvent {
                kind,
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
        })
        .invoke_handler(tauri::generate_handler![
            bootstrap,
            token_usage,
            agent_routes,
            save_agent_route,
            delete_agent_route,
            create_workspace,
            delete_workspace,
            switch_workspace,
            add_project,
            remove_project,
            switch_project,
            absolute_path,
            reveal_path,
            open_path,
            git_info,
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
            rewind_list,
            rewind_apply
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
    fn composed_system_carries_mode_memory_and_summary() {
        let auto = build_system("auto", "", "", "");
        assert!(auto.contains("Mode: auto"));
        let plan = build_system("plan", "workspace context", "", "");
        assert!(plan.contains("Mode: plan"));
        assert!(plan.contains("Do not modify files"));
        assert!(plan.contains("workspace context"));
        let manual = build_system("manual", "", "Use tabs.", "Earlier work.");
        assert!(manual.contains("Mode: manual"));
        assert!(manual.contains("wait for approval"));
        assert!(manual.contains("Use tabs."));
        assert!(manual.contains("Earlier work."));
        assert!(!build_system("auto", "", "", "").contains("Compressed summary"));
    }

    #[test]
    fn regeneration_reuses_the_prior_prompt_and_prefix() {
        let stored = |id: i64, role: &str, content: &str| ConversationMessage {
            id,
            role: role.to_owned(),
            content: content.to_owned(),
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
        let system = build_system("auto", &context, "", "");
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
                attachments: Vec::new(),
                created_at: 0,
            },
            ConversationMessage {
                id: 2,
                role: "assistant".into(),
                content: "answer".into(),
                attachments: Vec::new(),
                created_at: 0,
            },
            ConversationMessage {
                id: 3,
                role: "user".into(),
                content: "second".into(),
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
        let mut system = build_system("manual", "", "", "");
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
                attachments: Vec::new(),
                created_at: 0,
            }],
        };
        let history = history_entries(&conversation);
        assert_eq!(history[0].message.content, "Let me look.\n\n");
    }

    #[test]
    fn system_prompt_forbids_tool_markup() {
        let system = build_system("manual", "", "", "");
        assert!(system.contains("no tools or function calling"), "{system}");
        assert!(system.contains("DSML"), "{system}");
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
