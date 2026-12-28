//! SQLite-backed event log and content-addressed storage primitives.

use std::path::{Path, PathBuf};

use blake3::Hash;
use muxi_core::{AppState, DomainEvent, StateError, reduce};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Serialize, de::DeserializeOwned};
use thiserror::Error;

pub const CRATE_NAME: &str = "muxi-store";

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("state error: {0}")]
    State(#[from] StateError),
    #[error("CAS I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid conversation role: {0}")]
    InvalidRole(String),
}

pub struct EventStore {
    connection: Connection,
}

impl EventStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let connection = Connection::open(path)?;
        connection.pragma_update(None, "foreign_keys", true)?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.execute_batch(
            "CREATE TABLE IF NOT EXISTS events (
                sequence INTEGER PRIMARY KEY AUTOINCREMENT,
                event_type TEXT NOT NULL,
                payload TEXT NOT NULL
            );",
        )?;
        Ok(Self { connection })
    }

    pub fn append(&self, event: &DomainEvent) -> Result<i64, StoreError> {
        let payload = serde_json::to_string(event)?;
        let event_type = match event {
            DomainEvent::TaskCreated { .. } => "task_created",
            DomainEvent::PhaseChanged { .. } => "phase_changed",
            DomainEvent::TaskRenamed { .. } => "task_renamed",
            DomainEvent::RecoveryRequired { .. } => "recovery_required",
        };
        self.connection.execute(
            "INSERT INTO events (event_type, payload) VALUES (?1, ?2)",
            params![event_type, payload],
        )?;
        Ok(self.connection.last_insert_rowid())
    }

    pub fn replay(&self) -> Result<AppState, StoreError> {
        let mut statement = self
            .connection
            .prepare("SELECT payload FROM events ORDER BY sequence")?;
        let events = statement.query_map([], |row| row.get::<_, String>(0))?;
        let mut state = AppState::default();
        for payload in events {
            let event: DomainEvent = serde_json::from_str(&payload?)?;
            state = reduce(state, &event)?;
        }
        Ok(state)
    }
}

pub struct CasStore {
    root: PathBuf,
}

impl CasStore {
    pub fn new(root: impl Into<PathBuf>) -> Result<Self, StoreError> {
        let root = root.into();
        std::fs::create_dir_all(&root)?;
        Ok(Self { root })
    }

    pub fn put<T: Serialize>(&self, value: &T) -> Result<Hash, StoreError> {
        let bytes = serde_json::to_vec(value)?;
        self.put_bytes(&bytes)
    }

    pub fn put_bytes(&self, bytes: &[u8]) -> Result<Hash, StoreError> {
        let hash = blake3::hash(bytes);
        let path = self.path_for(hash);
        if !path.exists() {
            let temp = path.with_extension("tmp");
            std::fs::write(&temp, bytes)?;
            std::fs::rename(temp, path)?;
        }
        Ok(hash)
    }

    pub fn get<T: DeserializeOwned>(&self, hash: Hash) -> Result<T, StoreError> {
        Ok(serde_json::from_slice(&std::fs::read(
            self.path_for(hash),
        )?)?)
    }

    pub fn get_bytes(&self, hash: Hash) -> Result<Vec<u8>, StoreError> {
        Ok(std::fs::read(self.path_for(hash))?)
    }

    fn path_for(&self, hash: Hash) -> PathBuf {
        self.root.join(hash.to_hex().as_str())
    }
}

/// One sidebar workspace entry: a display name and the root directory.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WorkspaceEntry {
    pub name: String,
    pub path: PathBuf,
}

/// An additional project directory linked to a workspace (for example a
/// frontend or backend repository developed alongside it).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LinkedProject {
    pub name: String,
    pub path: PathBuf,
}

/// One project directory inside a desktop workspace group.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WorkspaceProject {
    pub name: String,
    pub path: PathBuf,
}

/// A desktop workspace: a named container holding zero or more projects.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WorkspaceGroup {
    pub id: i64,
    pub name: String,
    pub active_project: Option<PathBuf>,
    pub projects: Vec<WorkspaceProject>,
}

impl WorkspaceGroup {
    /// Stable key for per-workspace conversation and rewind storage. It does
    /// not change when the active project changes.
    pub fn key(&self) -> String {
        format!("workspace:{}", self.id)
    }

    /// The selected project, falling back to the first one.
    pub fn active(&self) -> Option<&WorkspaceProject> {
        let active = self.active_project.as_deref();
        self.projects
            .iter()
            .find(|project| active.is_some_and(|path| project.path == path))
            .or_else(|| self.projects.first())
    }
}

const GROUPS_IMPORTED: &str = "workspace_groups_imported";

/// Returns whether a `SQLite` table exists in this database.
fn table_exists(connection: &Connection, table: &str) -> Result<bool, StoreError> {
    let count: i64 = connection.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [table],
        |row| row.get(0),
    )?;
    Ok(count > 0)
}

/// Returns whether `table.column` already holds `value`.
fn row_exists(
    connection: &Connection,
    table: &str,
    column: &str,
    value: &str,
) -> Result<bool, StoreError> {
    let query = format!("SELECT COUNT(*) FROM {table} WHERE {column} = ?1");
    let count: i64 = connection.query_row(&query, [value], |row| row.get(0))?;
    Ok(count > 0)
}

/// Directory name of a stored path, falling back to the whole string.
fn stored_path_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| path.to_owned())
}

/// SQLite-backed workspace list used by the TUI sidebar. Replaces the old
/// `workspaces.toml` file; see [`workspaces_from_legacy_toml`] for importing
/// the previous format.
pub struct WorkspaceStore {
    connection: Connection,
}

impl WorkspaceStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let connection = Connection::open(path)?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.execute_batch(
            "CREATE TABLE IF NOT EXISTS workspaces (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                path TEXT NOT NULL UNIQUE,
                position INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS linked_projects (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                workspace_path TEXT NOT NULL,
                name TEXT NOT NULL,
                path TEXT NOT NULL,
                position INTEGER NOT NULL,
                UNIQUE(workspace_path, path)
            );
            CREATE TABLE IF NOT EXISTS workspace_groups (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                active_project TEXT,
                position INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS workspace_group_projects (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                group_id INTEGER NOT NULL,
                name TEXT NOT NULL,
                path TEXT NOT NULL,
                position INTEGER NOT NULL,
                UNIQUE(group_id, path)
            );
            CREATE TABLE IF NOT EXISTS desktop_meta (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );",
        )?;
        let store = Self { connection };
        store.import_legacy_groups()?;
        Ok(store)
    }

    /// Imports the old path-based workspaces and their linked projects into
    /// desktop workspace groups once, re-keying the main project's saved
    /// conversation and rewind history to the workspace key.
    fn import_legacy_groups(&self) -> Result<(), StoreError> {
        let imported: Option<String> = self
            .connection
            .query_row(
                "SELECT value FROM desktop_meta WHERE key = ?1",
                [GROUPS_IMPORTED],
                |row| row.get(0),
            )
            .optional()?;
        if imported.is_some() {
            return Ok(());
        }
        let group_count: i64 =
            self.connection
                .query_row("SELECT COUNT(*) FROM workspace_groups", [], |row| {
                    row.get(0)
                })?;
        if group_count == 0 {
            let legacy: Vec<(String, String)> = {
                let mut statement = self
                    .connection
                    .prepare("SELECT name, path FROM workspaces ORDER BY position, id")?;
                let rows = statement.query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?;
                let mut entries = Vec::new();
                for row in rows {
                    entries.push(row?);
                }
                entries
            };
            let conversations = table_exists(&self.connection, "conversations")?;
            let rewinds = table_exists(&self.connection, "rewind_history")?;
            let transaction = self.connection.unchecked_transaction()?;
            for (position, (name, path)) in legacy.iter().enumerate() {
                let position = i64::try_from(position).unwrap_or(i64::MAX);
                transaction.execute(
                    "INSERT INTO workspace_groups (name, active_project, position) VALUES (?1, ?2, ?3)",
                    params![name, path, position],
                )?;
                let id = transaction.last_insert_rowid();
                let key = format!("workspace:{id}");
                let mut seen = std::collections::HashSet::new();
                let mut project_position = 0i64;
                if seen.insert(path.clone()) {
                    transaction.execute(
                        "INSERT INTO workspace_group_projects (group_id, name, path, position) VALUES (?1, ?2, ?3, ?4)",
                        params![id, stored_path_name(path), path, project_position],
                    )?;
                    project_position += 1;
                }
                let linked: Vec<(String, String)> = {
                    let mut statement = transaction.prepare(
                        "SELECT name, path FROM linked_projects WHERE workspace_path = ?1 ORDER BY position, id",
                    )?;
                    let rows = statement.query_map([path.as_str()], |row| {
                        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                    })?;
                    let mut entries = Vec::new();
                    for row in rows {
                        entries.push(row?);
                    }
                    entries
                };
                for (linked_name, linked_path) in linked {
                    if seen.insert(linked_path.clone()) {
                        transaction.execute(
                            "INSERT INTO workspace_group_projects (group_id, name, path, position) VALUES (?1, ?2, ?3, ?4)",
                            params![id, linked_name, linked_path, project_position],
                        )?;
                        project_position += 1;
                    }
                }
                if conversations
                    && !row_exists(&transaction, "conversations", "workspace_path", &key)?
                {
                    transaction.execute(
                        "UPDATE conversations SET workspace_path = ?1 WHERE workspace_path = ?2",
                        params![key, path],
                    )?;
                    transaction.execute(
                        "UPDATE conversation_messages SET workspace_path = ?1 WHERE workspace_path = ?2",
                        params![key, path],
                    )?;
                }
                if rewinds && !row_exists(&transaction, "rewind_history", "workspace_path", &key)? {
                    transaction.execute(
                        "UPDATE rewind_history SET workspace_path = ?1 WHERE workspace_path = ?2",
                        params![key, path],
                    )?;
                }
            }
            transaction.commit()?;
        }
        self.connection.execute(
            "INSERT OR REPLACE INTO desktop_meta (key, value) VALUES (?1, '1')",
            [GROUPS_IMPORTED],
        )?;
        Ok(())
    }

    /// Desktop workspace groups in insertion order, each with its projects.
    pub fn groups(&self) -> Result<Vec<WorkspaceGroup>, StoreError> {
        let mut statement = self.connection.prepare(
            "SELECT id, name, active_project FROM workspace_groups ORDER BY position, id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        })?;
        let mut groups = Vec::new();
        for row in rows {
            let (id, name, active_project) = row?;
            groups.push(WorkspaceGroup {
                id,
                name,
                active_project: active_project.map(PathBuf::from),
                projects: Vec::new(),
            });
        }
        drop(statement);
        for group in &mut groups {
            group.projects = self.group_projects(group.id)?;
        }
        Ok(groups)
    }

    /// Projects of one workspace group in insertion order.
    pub fn group_projects(&self, group_id: i64) -> Result<Vec<WorkspaceProject>, StoreError> {
        let mut statement = self.connection.prepare(
            "SELECT name, path FROM workspace_group_projects WHERE group_id = ?1 ORDER BY position, id",
        )?;
        let rows = statement.query_map([group_id], |row| {
            Ok(WorkspaceProject {
                name: row.get(0)?,
                path: PathBuf::from(row.get::<_, String>(1)?),
            })
        })?;
        let mut projects = Vec::new();
        for row in rows {
            projects.push(row?);
        }
        Ok(projects)
    }

    /// Creates an empty workspace group and returns its id.
    pub fn create_group(&self, name: &str) -> Result<i64, StoreError> {
        let position: i64 = self.connection.query_row(
            "SELECT COALESCE(MAX(position) + 1, 0) FROM workspace_groups",
            [],
            |row| row.get(0),
        )?;
        self.connection.execute(
            "INSERT INTO workspace_groups (name, active_project, position) VALUES (?1, NULL, ?2)",
            params![name, position],
        )?;
        Ok(self.connection.last_insert_rowid())
    }

    /// Deletes a workspace group and its project rows.
    pub fn delete_group(&self, group_id: i64) -> Result<(), StoreError> {
        let transaction = self.connection.unchecked_transaction()?;
        transaction.execute(
            "DELETE FROM workspace_group_projects WHERE group_id = ?1",
            [group_id],
        )?;
        transaction.execute("DELETE FROM workspace_groups WHERE id = ?1", [group_id])?;
        transaction.commit()?;
        Ok(())
    }

    /// Adds a project to a group. Duplicate paths are ignored; the first
    /// project of a group becomes its active project.
    pub fn add_project(&self, group_id: i64, name: &str, path: &Path) -> Result<bool, StoreError> {
        let transaction = self.connection.unchecked_transaction()?;
        let groups: i64 = transaction.query_row(
            "SELECT COUNT(*) FROM workspace_groups WHERE id = ?1",
            [group_id],
            |row| row.get(0),
        )?;
        if groups == 0 {
            transaction.commit()?;
            return Ok(false);
        }
        let path = path.to_string_lossy();
        let exists: i64 = transaction.query_row(
            "SELECT COUNT(*) FROM workspace_group_projects WHERE group_id = ?1 AND path = ?2",
            params![group_id, path],
            |row| row.get(0),
        )?;
        if exists > 0 {
            transaction.commit()?;
            return Ok(false);
        }
        let position: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(position) + 1, 0) FROM workspace_group_projects WHERE group_id = ?1",
            [group_id],
            |row| row.get(0),
        )?;
        transaction.execute(
            "INSERT INTO workspace_group_projects (group_id, name, path, position) VALUES (?1, ?2, ?3, ?4)",
            params![group_id, name, path, position],
        )?;
        let active: Option<String> = transaction.query_row(
            "SELECT active_project FROM workspace_groups WHERE id = ?1",
            [group_id],
            |row| row.get(0),
        )?;
        if active.is_none() {
            transaction.execute(
                "UPDATE workspace_groups SET active_project = ?1 WHERE id = ?2",
                params![path, group_id],
            )?;
        }
        transaction.commit()?;
        Ok(true)
    }

    /// Removes a project from a group; when it was active the first remaining
    /// project becomes active.
    pub fn remove_project(&self, group_id: i64, path: &Path) -> Result<(), StoreError> {
        let path = path.to_string_lossy();
        let transaction = self.connection.unchecked_transaction()?;
        transaction.execute(
            "DELETE FROM workspace_group_projects WHERE group_id = ?1 AND path = ?2",
            params![group_id, path],
        )?;
        let active: Option<String> = transaction.query_row(
            "SELECT active_project FROM workspace_groups WHERE id = ?1",
            [group_id],
            |row| row.get(0),
        )?;
        if active.as_deref() == Some(path.as_ref()) {
            let next: Option<String> = transaction
                .query_row(
                    "SELECT path FROM workspace_group_projects WHERE group_id = ?1 ORDER BY position, id LIMIT 1",
                    [group_id],
                    |row| row.get(0),
                )
                .optional()?;
            transaction.execute(
                "UPDATE workspace_groups SET active_project = ?1 WHERE id = ?2",
                params![next, group_id],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Marks an existing project of the group as its active project.
    pub fn set_active_project(&self, group_id: i64, path: &Path) -> Result<bool, StoreError> {
        let updated = self.connection.execute(
            "UPDATE workspace_groups SET active_project = ?1 WHERE id = ?2 AND EXISTS \
             (SELECT 1 FROM workspace_group_projects WHERE group_id = ?2 AND path = ?1)",
            params![path.to_string_lossy(), group_id],
        )?;
        Ok(updated > 0)
    }

    /// Entries in persisted (insertion) order.
    pub fn load(&self) -> Result<Vec<WorkspaceEntry>, StoreError> {
        let mut statement = self
            .connection
            .prepare("SELECT name, path FROM workspaces ORDER BY position, id")?;
        let rows = statement.query_map([], |row| {
            Ok(WorkspaceEntry {
                name: row.get(0)?,
                path: PathBuf::from(row.get::<_, String>(1)?),
            })
        })?;
        let mut entries = Vec::new();
        for row in rows {
            entries.push(row?);
        }
        Ok(entries)
    }

    /// Linked project directories for one workspace, in insertion order.
    pub fn linked(&self, workspace: &Path) -> Result<Vec<LinkedProject>, StoreError> {
        let key = workspace.to_string_lossy();
        let mut statement = self.connection.prepare(
            "SELECT name, path FROM linked_projects WHERE workspace_path = ?1 ORDER BY position, id",
        )?;
        let rows = statement.query_map([key.as_ref()], |row| {
            Ok(LinkedProject {
                name: row.get(0)?,
                path: PathBuf::from(row.get::<_, String>(1)?),
            })
        })?;
        let mut projects = Vec::new();
        for row in rows {
            projects.push(row?);
        }
        Ok(projects)
    }

    /// Replaces the linked projects of one workspace. Duplicate paths keep
    /// their first occurrence.
    pub fn save_linked(
        &self,
        workspace: &Path,
        projects: &[LinkedProject],
    ) -> Result<(), StoreError> {
        let key = workspace.to_string_lossy();
        let mut seen = std::collections::HashSet::new();
        let entries: Vec<&LinkedProject> = projects
            .iter()
            .filter(|project| seen.insert(project.path.clone()))
            .collect();
        let transaction = self.connection.unchecked_transaction()?;
        transaction.execute(
            "DELETE FROM linked_projects WHERE workspace_path = ?1",
            [key.as_ref()],
        )?;
        for (index, project) in entries.iter().enumerate() {
            let position = i64::try_from(index).unwrap_or(i64::MAX);
            transaction.execute(
                "INSERT INTO linked_projects (workspace_path, name, path, position) VALUES (?1, ?2, ?3, ?4)",
                params![
                    key.as_ref(),
                    project.name,
                    project.path.to_string_lossy(),
                    position
                ],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Replaces the whole list. Duplicate paths keep their first occurrence,
    /// matching the sidebar's dedupe-on-add behavior. Linked projects of
    /// workspaces that are no longer present are removed as well.
    pub fn save(&self, workspaces: &[WorkspaceEntry]) -> Result<(), StoreError> {
        let mut seen = std::collections::HashSet::new();
        let entries: Vec<&WorkspaceEntry> = workspaces
            .iter()
            .filter(|entry| seen.insert(entry.path.clone()))
            .collect();
        let transaction = self.connection.unchecked_transaction()?;
        transaction.execute("DELETE FROM workspaces", [])?;
        for (index, entry) in entries.iter().enumerate() {
            let position = i64::try_from(index).unwrap_or(i64::MAX);
            transaction.execute(
                "INSERT INTO workspaces (name, path, position) VALUES (?1, ?2, ?3)",
                params![entry.name, entry.path.to_string_lossy(), position],
            )?;
        }
        transaction.execute(
            "DELETE FROM linked_projects WHERE workspace_path NOT IN (SELECT path FROM workspaces)",
            [],
        )?;
        transaction.commit()?;
        Ok(())
    }
}

/// One file attached to a stored conversation message. Images and documents
/// keep base64 data so the model can see them again on later turns; text
/// attachments keep their UTF-8 contents.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StoredAttachment {
    pub name: String,
    pub media_type: String,
    /// `image`, `text` or `document`.
    pub kind: String,
    pub data: String,
}

/// One persisted conversation message. `id` increases with insertion order
/// across all workspaces.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ConversationMessage {
    pub id: i64,
    pub role: String,
    pub content: String,
    /// Structured content of an agent turn as a JSON array of content blocks
    /// (tool calls and their results). `'[]'` for plain text messages.
    #[serde(default)]
    pub blocks: String,
    #[serde(default)]
    pub attachments: Vec<StoredAttachment>,
    /// Unix seconds when the message was stored. Assistant rows are written
    /// when the reply completes, so the difference from the preceding user
    /// message is the turn duration.
    #[serde(default)]
    pub created_at: i64,
}

/// The full stored conversation of one main project. `summary` replaces all
/// messages up to and including `summary_upto` as model context; the messages
/// themselves are kept so the transcript stays viewable.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Conversation {
    pub summary: String,
    pub summary_upto: i64,
    pub messages: Vec<ConversationMessage>,
}

/// SQLite-backed per-project conversation history. Keyed by the workspace
/// (main project) path, so every project keeps its own AI chat and every
/// message survives restarts.
pub struct ConversationStore {
    connection: Connection,
}

impl ConversationStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let connection = Connection::open(path)?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.execute_batch(
            "CREATE TABLE IF NOT EXISTS conversations (
                workspace_path TEXT PRIMARY KEY,
                summary TEXT NOT NULL DEFAULT '',
                summary_upto INTEGER NOT NULL DEFAULT 0,
                updated_at INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS conversation_messages (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                workspace_path TEXT NOT NULL,
                role TEXT NOT NULL,
                content TEXT NOT NULL,
                blocks TEXT NOT NULL DEFAULT '[]',
                attachments TEXT NOT NULL DEFAULT '[]',
                created_at INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS conversation_messages_by_workspace
                ON conversation_messages(workspace_path, id);
            CREATE TABLE IF NOT EXISTS token_usage (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                input_tokens INTEGER NOT NULL DEFAULT 0,
                output_tokens INTEGER NOT NULL DEFAULT 0
            );",
        )?;
        // Conversations written before attachments existed have no column;
        // add it in place so existing history keeps loading.
        let has_attachments = connection
            .prepare("PRAGMA table_info(conversation_messages)")?
            .query_map([], |row| row.get::<_, String>(1))?
            .filter_map(Result::ok)
            .any(|name| name == "attachments");
        if !has_attachments {
            connection.execute(
                "ALTER TABLE conversation_messages ADD COLUMN attachments TEXT NOT NULL DEFAULT '[]'",
                [],
            )?;
        }
        // Same for the agent-loop blocks column: older rows are plain text.
        let has_blocks = connection
            .prepare("PRAGMA table_info(conversation_messages)")?
            .query_map([], |row| row.get::<_, String>(1))?
            .filter_map(Result::ok)
            .any(|name| name == "blocks");
        if !has_blocks {
            connection.execute(
                "ALTER TABLE conversation_messages ADD COLUMN blocks TEXT NOT NULL DEFAULT '[]'",
                [],
            )?;
        }
        Ok(Self { connection })
    }

    fn ensure_conversation(&self, workspace: &Path) -> Result<(), StoreError> {
        self.connection.execute(
            "INSERT INTO conversations (workspace_path, summary, summary_upto, updated_at)
             VALUES (?1, '', 0, ?2)
             ON CONFLICT(workspace_path) DO UPDATE SET updated_at = excluded.updated_at",
            params![workspace.to_string_lossy(), now_unix()],
        )?;
        Ok(())
    }

    /// Messages and summary for one main project, oldest first.
    pub fn load(&self, workspace: &Path) -> Result<Conversation, StoreError> {
        let key = workspace.to_string_lossy();
        let mut conversation = self
            .connection
            .query_row(
                "SELECT summary, summary_upto FROM conversations WHERE workspace_path = ?1",
                [key.as_ref()],
                |row| {
                    Ok(Conversation {
                        summary: row.get(0)?,
                        summary_upto: row.get(1)?,
                        messages: Vec::new(),
                    })
                },
            )
            .or_else(|error| match error {
                rusqlite::Error::QueryReturnedNoRows => Ok(Conversation::default()),
                other => Err(other),
            })?;
        let mut statement = self.connection.prepare(
            "SELECT id, role, content, blocks, attachments, created_at FROM conversation_messages
             WHERE workspace_path = ?1 ORDER BY id",
        )?;
        let rows = statement.query_map([key.as_ref()], |row| {
            let attachments: String = row.get(4)?;
            Ok(ConversationMessage {
                id: row.get(0)?,
                role: row.get(1)?,
                content: row.get(2)?,
                blocks: row.get(3)?,
                attachments: serde_json::from_str(&attachments).unwrap_or_default(),
                created_at: row.get(5)?,
            })
        })?;
        for row in rows {
            conversation.messages.push(row?);
        }
        Ok(conversation)
    }

    /// Appends one message and returns its row id.
    pub fn append(&self, workspace: &Path, role: &str, content: &str) -> Result<i64, StoreError> {
        self.append_with_attachments(workspace, role, content, &[])
    }

    /// Appends one message with files attached to it and returns its row id.
    pub fn append_with_attachments(
        &self,
        workspace: &Path,
        role: &str,
        content: &str,
        attachments: &[StoredAttachment],
    ) -> Result<i64, StoreError> {
        self.append_turn(workspace, role, content, "[]", attachments)
    }

    /// Appends one message with structured agent blocks (a JSON array of
    /// content blocks) and returns its row id.
    pub fn append_turn(
        &self,
        workspace: &Path,
        role: &str,
        content: &str,
        blocks: &str,
        attachments: &[StoredAttachment],
    ) -> Result<i64, StoreError> {
        if role != "user" && role != "assistant" {
            return Err(StoreError::InvalidRole(role.to_owned()));
        }
        self.ensure_conversation(workspace)?;
        let attachments = serde_json::to_string(attachments)?;
        self.connection.execute(
            "INSERT INTO conversation_messages (workspace_path, role, content, blocks, attachments, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                workspace.to_string_lossy(),
                role,
                content,
                blocks,
                attachments,
                now_unix()
            ],
        )?;
        Ok(self.connection.last_insert_rowid())
    }

    /// Cumulative provider token usage for this installation, as
    /// `(input, output)`.
    pub fn token_totals(&self) -> Result<(u64, u64), StoreError> {
        let totals = self
            .connection
            .query_row(
                "SELECT input_tokens, output_tokens FROM token_usage WHERE id = 1",
                [],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
            )
            .optional()?;
        Ok(totals
            .map(|(input, output)| (input.max(0) as u64, output.max(0) as u64))
            .unwrap_or((0, 0)))
    }

    /// Adds one turn's usage to the persistent totals and returns the new
    /// `(input, output)` values.
    pub fn add_token_usage(&self, input: u64, output: u64) -> Result<(u64, u64), StoreError> {
        let input = i64::try_from(input).unwrap_or(i64::MAX);
        let output = i64::try_from(output).unwrap_or(i64::MAX);
        self.connection.execute(
            "INSERT INTO token_usage (id, input_tokens, output_tokens) VALUES (1, ?1, ?2)
             ON CONFLICT(id) DO UPDATE SET
                 input_tokens = input_tokens + excluded.input_tokens,
                 output_tokens = output_tokens + excluded.output_tokens",
            params![input, output],
        )?;
        self.token_totals()
    }

    /// Stores the compaction summary and the last message id it covers.
    pub fn save_summary(
        &self,
        workspace: &Path,
        summary: &str,
        upto: i64,
    ) -> Result<(), StoreError> {
        self.ensure_conversation(workspace)?;
        self.connection.execute(
            "UPDATE conversations SET summary = ?2, summary_upto = ?3, updated_at = ?4
             WHERE workspace_path = ?1",
            params![workspace.to_string_lossy(), summary, upto, now_unix()],
        )?;
        Ok(())
    }

    /// Deletes messages whose id is at least `marker` (a rewind to before the
    /// prompt that produced them). A summary that covered any deleted message
    /// is discarded, because its cutoff no longer exists in the transcript.
    pub fn truncate_from(&self, workspace: &Path, marker: i64) -> Result<(), StoreError> {
        let key = workspace.to_string_lossy();
        let transaction = self.connection.unchecked_transaction()?;
        transaction.execute(
            "DELETE FROM conversation_messages WHERE workspace_path = ?1 AND id >= ?2",
            params![key.as_ref(), marker],
        )?;
        transaction.execute(
            "UPDATE conversations SET
                summary = CASE WHEN summary_upto >= ?2 THEN '' ELSE summary END,
                summary_upto = CASE WHEN summary_upto >= ?2 THEN 0 ELSE summary_upto END,
                updated_at = ?3
             WHERE workspace_path = ?1",
            params![key.as_ref(), marker, now_unix()],
        )?;
        transaction.commit()?;
        Ok(())
    }

    /// Drops the whole conversation of one project.
    pub fn clear(&self, workspace: &Path) -> Result<(), StoreError> {
        let key = workspace.to_string_lossy();
        let transaction = self.connection.unchecked_transaction()?;
        transaction.execute(
            "DELETE FROM conversation_messages WHERE workspace_path = ?1",
            [key.as_ref()],
        )?;
        transaction.execute(
            "UPDATE conversations SET summary = '', summary_upto = 0, updated_at = ?2
             WHERE workspace_path = ?1",
            params![key.as_ref(), now_unix()],
        )?;
        transaction.commit()?;
        Ok(())
    }
}

/// SQLite-backed rewind checkpoint history for one main project. The payload
/// is opaque JSON owned by the host (the desktop backend stores its
/// checkpoint log, including tracked file contents), so the TUI and desktop
/// can share the same database without the store depending on their types.
pub struct RewindStore {
    connection: Connection,
}

impl RewindStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let connection = Connection::open(path)?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.execute_batch(
            "CREATE TABLE IF NOT EXISTS rewind_history (
                workspace_path TEXT PRIMARY KEY,
                payload TEXT NOT NULL,
                updated_at INTEGER NOT NULL DEFAULT 0
            );",
        )?;
        Ok(Self { connection })
    }

    /// Replaces the stored checkpoint log of one main project.
    pub fn save<T: Serialize>(&self, workspace: &Path, value: &T) -> Result<(), StoreError> {
        let payload = serde_json::to_string(value)?;
        self.connection.execute(
            "INSERT INTO rewind_history (workspace_path, payload, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(workspace_path) DO UPDATE SET
                payload = excluded.payload,
                updated_at = excluded.updated_at",
            params![workspace.to_string_lossy(), payload, now_unix()],
        )?;
        Ok(())
    }

    /// The stored checkpoint log of one main project, if any.
    pub fn load<T: DeserializeOwned>(&self, workspace: &Path) -> Result<Option<T>, StoreError> {
        let key = workspace.to_string_lossy();
        let payload = self
            .connection
            .query_row(
                "SELECT payload FROM rewind_history WHERE workspace_path = ?1",
                [key.as_ref()],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        payload
            .map(|payload| serde_json::from_str(&payload).map_err(StoreError::from))
            .transpose()
    }

    /// Drops the stored checkpoint log of one main project.
    pub fn clear(&self, workspace: &Path) -> Result<(), StoreError> {
        self.connection.execute(
            "DELETE FROM rewind_history WHERE workspace_path = ?1",
            [workspace.to_string_lossy()],
        )?;
        Ok(())
    }
}

/// One user-configured Anthropic-compatible route. The API key is deliberately
/// not serializable: hosts must build their own redacted view before sending a
/// route to a webview or any other process.
#[derive(Clone, PartialEq, Eq)]
pub struct AgentRoute {
    pub id: i64,
    pub name: String,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub auth: String,
}

/// SQLite-backed custom agent routes, shared by every workspace.
pub struct AgentRouteStore {
    connection: Connection,
}

impl AgentRouteStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let connection = Connection::open(path)?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.execute_batch(
            "CREATE TABLE IF NOT EXISTS agent_routes (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                base_url TEXT NOT NULL,
                api_key TEXT NOT NULL,
                model TEXT NOT NULL,
                auth TEXT NOT NULL DEFAULT 'bearer',
                created_at INTEGER NOT NULL DEFAULT 0,
                updated_at INTEGER NOT NULL DEFAULT 0
            );",
        )?;
        Ok(Self { connection })
    }

    fn route_from(row: &rusqlite::Row<'_>) -> rusqlite::Result<AgentRoute> {
        Ok(AgentRoute {
            id: row.get(0)?,
            name: row.get(1)?,
            base_url: row.get(2)?,
            api_key: row.get(3)?,
            model: row.get(4)?,
            auth: row.get(5)?,
        })
    }

    /// All routes in creation order, including their API keys; callers must
    /// redact before exposing them.
    pub fn list(&self) -> Result<Vec<AgentRoute>, StoreError> {
        let mut statement = self.connection.prepare(
            "SELECT id, name, base_url, api_key, model, auth
             FROM agent_routes ORDER BY id",
        )?;
        let rows = statement.query_map([], Self::route_from)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(StoreError::from)
    }

    pub fn get(&self, id: i64) -> Result<Option<AgentRoute>, StoreError> {
        self.connection
            .query_row(
                "SELECT id, name, base_url, api_key, model, auth
                 FROM agent_routes WHERE id = ?1",
                [id],
                Self::route_from,
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn insert(
        &self,
        name: &str,
        base_url: &str,
        api_key: &str,
        model: &str,
        auth: &str,
    ) -> Result<i64, StoreError> {
        let now = now_unix();
        self.connection.execute(
            "INSERT INTO agent_routes
                (name, base_url, api_key, model, auth, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
            params![name, base_url, api_key, model, auth, now],
        )?;
        Ok(self.connection.last_insert_rowid())
    }

    /// Updates one route. `api_key` of `None` keeps the stored key, so an edit
    /// form can leave the secret field blank.
    pub fn update(
        &self,
        id: i64,
        name: &str,
        base_url: &str,
        api_key: Option<&str>,
        model: &str,
        auth: &str,
    ) -> Result<bool, StoreError> {
        let changed = match api_key {
            Some(api_key) => self.connection.execute(
                "UPDATE agent_routes SET name = ?2, base_url = ?3, api_key = ?4,
                    model = ?5, auth = ?6, updated_at = ?7 WHERE id = ?1",
                params![id, name, base_url, api_key, model, auth, now_unix()],
            )?,
            None => self.connection.execute(
                "UPDATE agent_routes SET name = ?2, base_url = ?3,
                    model = ?4, auth = ?5, updated_at = ?6 WHERE id = ?1",
                params![id, name, base_url, model, auth, now_unix()],
            )?,
        };
        Ok(changed > 0)
    }

    pub fn delete(&self, id: i64) -> Result<bool, StoreError> {
        Ok(self
            .connection
            .execute("DELETE FROM agent_routes WHERE id = ?1", [id])?
            > 0)
    }
}

/// One configured MCP server. JSON blobs (`args`, `env`, `headers`) stay as
/// strings here so the store does not depend on the client's schema; hosts
/// parse them before connecting. `env` and `headers` can carry secrets and
/// must be redacted before leaving the host process.
#[derive(Clone, PartialEq, Eq)]
pub struct McpServerRecord {
    pub id: i64,
    pub name: String,
    pub transport: String,
    pub command: String,
    pub args: String,
    pub env: String,
    pub cwd: String,
    pub url: String,
    pub headers: String,
    pub enabled: bool,
}

/// SQLite-backed MCP server settings, shared by every workspace.
pub struct McpServerStore {
    connection: Connection,
}

impl McpServerStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let connection = Connection::open(path)?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.execute_batch(
            "CREATE TABLE IF NOT EXISTS mcp_servers (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL UNIQUE,
                transport TEXT NOT NULL DEFAULT 'stdio',
                command TEXT NOT NULL DEFAULT '',
                args TEXT NOT NULL DEFAULT '[]',
                env TEXT NOT NULL DEFAULT '{}',
                cwd TEXT NOT NULL DEFAULT '',
                url TEXT NOT NULL DEFAULT '',
                headers TEXT NOT NULL DEFAULT '{}',
                enabled INTEGER NOT NULL DEFAULT 1,
                created_at INTEGER NOT NULL DEFAULT 0,
                updated_at INTEGER NOT NULL DEFAULT 0
            );",
        )?;
        Ok(Self { connection })
    }

    fn record_from(row: &rusqlite::Row<'_>) -> rusqlite::Result<McpServerRecord> {
        Ok(McpServerRecord {
            id: row.get(0)?,
            name: row.get(1)?,
            transport: row.get(2)?,
            command: row.get(3)?,
            args: row.get(4)?,
            env: row.get(5)?,
            cwd: row.get(6)?,
            url: row.get(7)?,
            headers: row.get(8)?,
            enabled: row.get::<_, i64>(9)? != 0,
        })
    }

    pub fn list(&self) -> Result<Vec<McpServerRecord>, StoreError> {
        let mut statement = self.connection.prepare(
            "SELECT id, name, transport, command, args, env, cwd, url, headers, enabled
             FROM mcp_servers ORDER BY id",
        )?;
        let rows = statement.query_map([], Self::record_from)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(StoreError::from)
    }

    pub fn get(&self, id: i64) -> Result<Option<McpServerRecord>, StoreError> {
        self.connection
            .query_row(
                "SELECT id, name, transport, command, args, env, cwd, url, headers, enabled
                 FROM mcp_servers WHERE id = ?1",
                [id],
                Self::record_from,
            )
            .optional()
            .map_err(StoreError::from)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn insert(&self, record: &McpServerRecord) -> Result<i64, StoreError> {
        let now = now_unix();
        self.connection.execute(
            "INSERT INTO mcp_servers
                (name, transport, command, args, env, cwd, url, headers, enabled,
                 created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
            params![
                record.name,
                record.transport,
                record.command,
                record.args,
                record.env,
                record.cwd,
                record.url,
                record.headers,
                i64::from(record.enabled),
                now,
            ],
        )?;
        Ok(self.connection.last_insert_rowid())
    }

    pub fn update(&self, record: &McpServerRecord) -> Result<bool, StoreError> {
        let changed = self.connection.execute(
            "UPDATE mcp_servers SET name = ?2, transport = ?3, command = ?4, args = ?5,
                env = ?6, cwd = ?7, url = ?8, headers = ?9, enabled = ?10, updated_at = ?11
             WHERE id = ?1",
            params![
                record.id,
                record.name,
                record.transport,
                record.command,
                record.args,
                record.env,
                record.cwd,
                record.url,
                record.headers,
                i64::from(record.enabled),
                now_unix(),
            ],
        )?;
        Ok(changed > 0)
    }

    pub fn delete(&self, id: i64) -> Result<bool, StoreError> {
        Ok(self
            .connection
            .execute("DELETE FROM mcp_servers WHERE id = ?1", [id])?
            > 0)
    }
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum LoadedWorkspaces {
    Entries(Vec<WorkspaceEntry>),
    Paths(Vec<PathBuf>),
}
#[derive(serde::Deserialize)]
struct LoadedFile {
    workspaces: LoadedWorkspaces,
}

#[derive(serde::Deserialize)]
struct WorkspacesFile {
    workspaces: Vec<WorkspaceEntry>,
}

/// Directory name of a path, falling back to the full path text.
fn display_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.to_string_lossy().into_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// Parses a legacy `workspaces.toml`: either the current `[[workspaces]]`
/// table array with `name` + `path`, or the older flat `workspaces = [path]`
/// list whose entries get directory names. Invalid documents yield an empty
/// list so startup never fails on a stale file.
pub fn workspaces_from_legacy_toml(raw: &str) -> Vec<WorkspaceEntry> {
    toml::from_str::<WorkspacesFile>(raw)
        .map(|file| file.workspaces)
        .or_else(|_| {
            toml::from_str::<LoadedFile>(raw).map(|file| match file.workspaces {
                LoadedWorkspaces::Entries(entries) => entries,
                LoadedWorkspaces::Paths(paths) => paths
                    .into_iter()
                    .map(|path| WorkspaceEntry {
                        name: display_name(&path),
                        path,
                    })
                    .collect(),
            })
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use muxi_core::Task;
    use tempfile::tempdir;
    use time::OffsetDateTime;

    #[test]
    fn event_store_replays_events() {
        let directory = tempdir().expect("temp directory");
        let store = EventStore::open(directory.path().join("muxi.sqlite3")).expect("store");
        let task = Task::new("offline task", OffsetDateTime::UNIX_EPOCH);
        let id = task.id;
        store
            .append(&DomainEvent::TaskCreated { task })
            .expect("append");
        store
            .append(&DomainEvent::PhaseChanged {
                task_id: id,
                phase: muxi_core::Phase::Analysis,
            })
            .expect("append");
        assert_eq!(
            store.replay().expect("replay").tasks[0].phase,
            muxi_core::Phase::Analysis
        );
    }

    #[test]
    fn cas_round_trips_bytes() {
        let directory = tempdir().expect("temp directory");
        let store = CasStore::new(directory.path()).expect("cas");
        let hash = store.put_bytes(b"hello").expect("put");
        assert_eq!(store.get_bytes(hash).expect("get"), b"hello");
    }

    #[test]
    fn workspace_store_roundtrips_and_replaces() {
        let directory = tempdir().expect("temp directory");
        let store = WorkspaceStore::open(directory.path().join("muxi.sqlite3")).expect("store");
        assert!(store.load().expect("load").is_empty());
        let list = vec![
            WorkspaceEntry {
                name: "agent".to_owned(),
                path: PathBuf::from("E:\\lab\\agent"),
            },
            WorkspaceEntry {
                name: "demo".to_owned(),
                path: PathBuf::from("/tmp/demo"),
            },
        ];
        store.save(&list).expect("save");
        assert_eq!(store.load().expect("load"), list);
        let replaced = vec![WorkspaceEntry {
            name: "only".to_owned(),
            path: PathBuf::from("/tmp/only"),
        }];
        store.save(&replaced).expect("replace save");
        assert_eq!(store.load().expect("load"), replaced, "save is replace-all");
    }

    #[test]
    fn workspace_save_dedupes_by_path() {
        let directory = tempdir().expect("temp directory");
        let store = WorkspaceStore::open(directory.path().join("muxi.sqlite3")).expect("store");
        let path = PathBuf::from("E:\\lab\\agent");
        store
            .save(&[
                WorkspaceEntry {
                    name: "first".to_owned(),
                    path: path.clone(),
                },
                WorkspaceEntry {
                    name: "second".to_owned(),
                    path: path.clone(),
                },
            ])
            .expect("save");
        let loaded = store.load().expect("load");
        assert_eq!(loaded.len(), 1, "duplicate paths keep one entry");
        assert_eq!(loaded[0].name, "first");
    }

    #[test]
    fn linked_projects_roundtrip_replace_and_dedupe() {
        let directory = tempdir().expect("temp directory");
        let store = WorkspaceStore::open(directory.path().join("muxi.sqlite3")).expect("store");
        let workspace = PathBuf::from("E:\\lab\\agent");
        let linked = vec![
            LinkedProject {
                name: "web".to_owned(),
                path: PathBuf::from("E:\\lab\\web"),
            },
            LinkedProject {
                name: "api".to_owned(),
                path: PathBuf::from("E:\\lab\\api"),
            },
        ];
        store.save_linked(&workspace, &linked).expect("save linked");
        assert_eq!(store.linked(&workspace).expect("load linked"), linked);
        assert!(
            store
                .linked(Path::new("/tmp/other"))
                .expect("other")
                .is_empty()
        );

        let replaced = vec![LinkedProject {
            name: "web2".to_owned(),
            path: PathBuf::from("E:\\lab\\web2"),
        }];
        store
            .save_linked(&workspace, &replaced)
            .expect("replace linked");
        assert_eq!(store.linked(&workspace).expect("load linked"), replaced);

        store
            .save_linked(&workspace, &[linked[0].clone(), linked[0].clone()])
            .expect("dedupe linked");
        assert_eq!(
            store.linked(&workspace).expect("load linked"),
            vec![linked[0].clone()]
        );
    }

    #[test]
    fn workspace_groups_manage_projects() {
        let directory = tempdir().expect("temp directory");
        let store = WorkspaceStore::open(directory.path().join("muxi.sqlite3")).expect("store");
        let id = store.create_group("product").expect("create group");
        assert_eq!(id, 1);
        let groups = store.groups().expect("groups");
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].name, "product");
        assert_eq!(groups[0].key(), "workspace:1");
        assert!(groups[0].projects.is_empty());
        assert!(groups[0].active().is_none(), "a new group has no project");

        let app = PathBuf::from("/work/app");
        let web = PathBuf::from("/work/web");
        assert!(store.add_project(id, "app", &app).expect("add app"));
        assert!(
            !store.add_project(id, "app again", &app).expect("duplicate"),
            "duplicate paths are ignored"
        );
        assert!(store.add_project(id, "web", &web).expect("add web"));
        let group = &store.groups().expect("groups")[0];
        assert_eq!(group.projects.len(), 2);
        assert_eq!(group.projects[1].name, "web");
        assert_eq!(
            group.active().map(|project| project.path.clone()),
            Some(app.clone()),
            "the first project becomes active"
        );

        assert!(store.set_active_project(id, &web).expect("set active"));
        assert_eq!(
            store.groups().expect("groups")[0]
                .active()
                .map(|p| p.path.clone()),
            Some(web.clone())
        );
        assert!(
            !store
                .set_active_project(id, Path::new("/work/missing"))
                .expect("reject"),
            "only projects of the group can be active"
        );

        store.remove_project(id, &web).expect("remove active");
        let group = &store.groups().expect("groups")[0];
        assert_eq!(group.projects.len(), 1);
        assert_eq!(
            group.active_project.as_deref(),
            Some(app.as_path()),
            "removing the active project promotes the first remaining one"
        );

        store.delete_group(id).expect("delete group");
        assert!(store.groups().expect("groups").is_empty());
        assert!(
            !store
                .add_project(id, "ghost", Path::new("/work/ghost"))
                .expect("missing group"),
            "projects cannot be added to a deleted group"
        );
    }

    fn write_legacy_workspaces(db: &Path) {
        let connection = Connection::open(db).expect("legacy db");
        connection
            .execute_batch(
                "CREATE TABLE workspaces (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    name TEXT NOT NULL,
                    path TEXT NOT NULL UNIQUE,
                    position INTEGER NOT NULL
                );
                CREATE TABLE linked_projects (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    workspace_path TEXT NOT NULL,
                    name TEXT NOT NULL,
                    path TEXT NOT NULL,
                    position INTEGER NOT NULL,
                    UNIQUE(workspace_path, path)
                );
                INSERT INTO workspaces (name, path, position) VALUES
                    ('agent', '/work/agent', 0), ('demo', '/work/demo', 1);
                INSERT INTO linked_projects (workspace_path, name, path, position) VALUES
                    ('/work/agent', 'web', '/work/web', 0),
                    ('/work/agent', 'agent again', '/work/agent', 1);",
            )
            .expect("legacy rows");
    }

    #[test]
    fn legacy_workspaces_migrate_into_groups_once() {
        let directory = tempdir().expect("temp directory");
        let db = directory.path().join("muxi.sqlite3");
        {
            let conversations = ConversationStore::open(&db).expect("conversation store");
            conversations
                .append(Path::new("/work/agent"), "user", "hello")
                .expect("append");
            let rewinds = RewindStore::open(&db).expect("rewind store");
            rewinds
                .save(
                    Path::new("/work/agent"),
                    &serde_json::json!({ "prompt": "old" }),
                )
                .expect("save rewind");
        }
        write_legacy_workspaces(&db);

        let store = WorkspaceStore::open(&db).expect("store");
        let groups = store.groups().expect("groups");
        assert_eq!(groups.len(), 2, "every legacy workspace becomes a group");
        assert_eq!(groups[0].name, "agent");
        assert_eq!(groups[1].name, "demo");
        assert_eq!(
            groups[0].active_project.as_deref(),
            Some(Path::new("/work/agent"))
        );
        assert_eq!(
            groups[0]
                .projects
                .iter()
                .map(|project| project.path.as_path())
                .collect::<Vec<_>>(),
            vec![Path::new("/work/agent"), Path::new("/work/web")],
            "the main project comes first and duplicates are dropped"
        );
        assert_eq!(
            groups[1]
                .projects
                .iter()
                .map(|project| project.path.as_path())
                .collect::<Vec<_>>(),
            vec![Path::new("/work/demo")],
            "workspaces without linked projects keep their main project"
        );

        let key = groups[0].key();
        let conversations = ConversationStore::open(&db).expect("conversation store");
        assert!(
            conversations
                .load(Path::new("/work/agent"))
                .expect("old key")
                .messages
                .is_empty(),
            "history is re-keyed to the workspace"
        );
        assert_eq!(
            conversations
                .load(Path::new(&key))
                .expect("new key")
                .messages
                .len(),
            1
        );
        let rewinds = RewindStore::open(&db).expect("rewind store");
        assert!(
            rewinds
                .load::<serde_json::Value>(Path::new(&key))
                .expect("load")
                .is_some(),
            "rewind history moves with the conversation"
        );

        drop(store);
        let reopened = WorkspaceStore::open(&db).expect("reopen");
        assert_eq!(
            reopened.groups().expect("groups").len(),
            2,
            "the import runs only once"
        );
    }

    #[test]
    fn saving_workspaces_removes_orphaned_linked_projects() {
        let directory = tempdir().expect("temp directory");
        let store = WorkspaceStore::open(directory.path().join("muxi.sqlite3")).expect("store");
        let keep = PathBuf::from("/tmp/keep");
        let drop = PathBuf::from("/tmp/drop");
        store
            .save(&[
                WorkspaceEntry {
                    name: "keep".to_owned(),
                    path: keep.clone(),
                },
                WorkspaceEntry {
                    name: "drop".to_owned(),
                    path: drop.clone(),
                },
            ])
            .expect("save");
        let project = LinkedProject {
            name: "web".to_owned(),
            path: PathBuf::from("/tmp/web"),
        };
        store
            .save_linked(&keep, std::slice::from_ref(&project))
            .expect("linked keep");
        store
            .save_linked(&drop, std::slice::from_ref(&project))
            .expect("linked drop");
        store
            .save(&[WorkspaceEntry {
                name: "keep".to_owned(),
                path: keep.clone(),
            }])
            .expect("remove workspace");
        assert_eq!(
            store.linked(&keep).expect("keep linked"),
            vec![project.clone()]
        );
        assert!(
            store.linked(&drop).expect("drop linked").is_empty(),
            "links of removed workspaces are deleted"
        );
    }

    #[test]
    fn rewind_store_roundtrips_per_workspace_and_replaces() {
        #[derive(Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        struct Sample {
            prompt: String,
            changes: Vec<String>,
        }
        let directory = tempdir().expect("temp directory");
        let store = RewindStore::open(directory.path().join("muxi.sqlite3")).expect("rewind");
        let first = PathBuf::from("/work/agent");
        let second = PathBuf::from("/work/web");
        assert_eq!(store.load::<Sample>(&first).expect("empty"), None);

        store
            .save(
                &first,
                &Sample {
                    prompt: "first".into(),
                    changes: vec!["a.rs".into()],
                },
            )
            .expect("save");
        store
            .save(
                &second,
                &Sample {
                    prompt: "other".into(),
                    changes: vec![],
                },
            )
            .expect("save other");
        assert_eq!(
            store.load::<Sample>(&first).expect("load").expect("row"),
            Sample {
                prompt: "first".into(),
                changes: vec!["a.rs".into()],
            }
        );
        store
            .save(
                &first,
                &Sample {
                    prompt: "replaced".into(),
                    changes: vec![],
                },
            )
            .expect("replace");
        assert_eq!(
            store
                .load::<Sample>(&first)
                .expect("load")
                .expect("row")
                .prompt,
            "replaced",
            "save replaces the workspace payload"
        );
        assert_eq!(
            store
                .load::<Sample>(&second)
                .expect("load other")
                .expect("row")
                .prompt,
            "other",
            "workspaces stay isolated"
        );
        store.clear(&first).expect("clear");
        assert_eq!(store.load::<Sample>(&first).expect("cleared"), None);
    }

    #[test]
    fn conversation_roundtrips_with_summary_and_stays_per_project() {
        let directory = tempdir().expect("temp directory");
        let store =
            ConversationStore::open(directory.path().join("muxi.sqlite3")).expect("conversation");
        let first = PathBuf::from("/work/agent");
        let second = PathBuf::from("/work/web");
        assert_eq!(store.load(&first).expect("load"), Conversation::default());

        let user_id = store.append(&first, "user", "hello").expect("append user");
        let answer_id = store
            .append(&first, "assistant", "hi there")
            .expect("append assistant");
        store
            .append(&second, "user", "other project")
            .expect("append other");
        assert!(user_id < answer_id);

        let loaded = store.load(&first).expect("load");
        assert_eq!(loaded.messages.len(), 2);
        assert_eq!(loaded.messages[0].role, "user");
        assert_eq!(loaded.messages[0].content, "hello");
        assert_eq!(loaded.messages[1].content, "hi there");
        assert_eq!(
            store.load(&second).expect("load other").messages.len(),
            1,
            "projects do not share history"
        );

        store
            .save_summary(&first, "brief context", answer_id)
            .expect("summary");
        let summarized = store.load(&first).expect("load summarized");
        assert_eq!(summarized.summary, "brief context");
        assert_eq!(summarized.summary_upto, answer_id);
        assert_eq!(summarized.messages.len(), 2, "transcript is kept");
        assert!(store.append(&first, "system", "x").is_err(), "role checked");
    }

    #[test]
    fn conversation_roundtrips_attachments_and_migrates_old_tables() {
        let directory = tempdir().expect("temp directory");
        let db = directory.path().join("muxi.sqlite3");
        {
            let connection = Connection::open(&db).expect("old database");
            connection
                .execute_batch(
                    "CREATE TABLE conversation_messages (
                        id INTEGER PRIMARY KEY AUTOINCREMENT,
                        workspace_path TEXT NOT NULL,
                        role TEXT NOT NULL,
                        content TEXT NOT NULL,
                        created_at INTEGER NOT NULL DEFAULT 0
                    );
                    INSERT INTO conversation_messages (workspace_path, role, content)
                        VALUES ('/work/agent', 'user', 'legacy');",
                )
                .expect("legacy schema");
        }
        let store = ConversationStore::open(&db).expect("open and migrate");
        let workspace = PathBuf::from("/work/agent");
        let legacy = store.load(&workspace).expect("load legacy");
        assert_eq!(legacy.messages.len(), 1);
        assert_eq!(legacy.messages[0].content, "legacy");
        assert!(legacy.messages[0].attachments.is_empty());

        let attachments = vec![StoredAttachment {
            name: "screen.png".to_owned(),
            media_type: "image/png".to_owned(),
            kind: "image".to_owned(),
            data: "aW1n".to_owned(),
        }];
        store
            .append_with_attachments(&workspace, "user", "look", &attachments)
            .expect("append with attachments");
        let loaded = store.load(&workspace).expect("load");
        assert_eq!(loaded.messages.len(), 2);
        assert_eq!(loaded.messages[1].attachments, attachments);
        assert!(
            loaded.messages[0].attachments.is_empty(),
            "legacy rows keep an empty list"
        );
    }

    #[test]
    fn messages_carry_their_storage_time() {
        let directory = tempdir().expect("temp directory");
        let store =
            ConversationStore::open(directory.path().join("muxi.sqlite3")).expect("conversation");
        let workspace = PathBuf::from("/work/agent");
        store
            .append(&workspace, "user", "question")
            .expect("append");
        store
            .append(&workspace, "assistant", "answer")
            .expect("append");
        let loaded = store.load(&workspace).expect("load");
        assert_eq!(loaded.messages.len(), 2);
        assert!(loaded.messages[0].created_at > 0, "stored time is set");
        assert!(
            loaded.messages[1].created_at >= loaded.messages[0].created_at,
            "replies are not older than their prompt"
        );
    }

    #[test]
    fn token_usage_accumulates_and_survives_reopen() {
        let directory = tempdir().expect("temp directory");
        let path = directory.path().join("muxi.sqlite3");
        let store = ConversationStore::open(&path).expect("conversation");
        assert_eq!(store.token_totals().expect("totals"), (0, 0));
        assert_eq!(
            store.add_token_usage(1200, 340).expect("add"),
            (1200, 340)
        );
        assert_eq!(store.add_token_usage(80, 60).expect("add"), (1280, 400));
        drop(store);
        let reopened = ConversationStore::open(&path).expect("reopen");
        assert_eq!(reopened.token_totals().expect("totals"), (1280, 400));
    }

    #[test]
    fn truncate_from_drops_messages_and_covered_summary() {
        let directory = tempdir().expect("temp directory");
        let store =
            ConversationStore::open(directory.path().join("muxi.sqlite3")).expect("conversation");
        let workspace = PathBuf::from("/work/agent");
        let first = store.append(&workspace, "user", "one").expect("append");
        store
            .append(&workspace, "assistant", "two")
            .expect("append");
        store
            .save_summary(&workspace, "old summary", first)
            .expect("summary");
        let keep_marker = first + 2;
        store
            .truncate_from(&workspace, keep_marker)
            .expect("truncate after summary cutoff");
        let kept = store.load(&workspace).expect("load");
        assert_eq!(
            kept.messages.len(),
            2,
            "nothing before the marker is removed"
        );
        assert_eq!(kept.summary, "old summary", "summary still applies");

        let second = kept.messages[1].id;
        store
            .save_summary(&workspace, "covers deleted message", second)
            .expect("summary");
        store
            .truncate_from(&workspace, second)
            .expect("truncate from summary cutoff");
        let kept = store.load(&workspace).expect("load");
        assert_eq!(kept.messages.len(), 1);
        assert_eq!(kept.messages[0].content, "one");
        assert_eq!(
            kept.summary, "",
            "a summary covering deleted messages is discarded"
        );
        assert_eq!(kept.summary_upto, 0);

        store.clear(&workspace).expect("clear");
        assert_eq!(
            store.load(&workspace).expect("load"),
            Conversation::default()
        );
    }

    #[test]
    fn legacy_toml_entries_parse_both_formats() {
        let current = workspaces_from_legacy_toml(
            "[[workspaces]]\nname = 'agent'\npath = 'E:\\\\lab\\\\agent'\n",
        );
        assert_eq!(current.len(), 1);
        assert_eq!(current[0].name, "agent");
        let legacy =
            workspaces_from_legacy_toml("workspaces = ['E:\\\\lab\\\\agent', '/tmp/demo']");
        assert_eq!(
            legacy,
            vec![
                WorkspaceEntry {
                    name: "agent".to_owned(),
                    path: PathBuf::from("E:\\lab\\agent"),
                },
                WorkspaceEntry {
                    name: "demo".to_owned(),
                    path: PathBuf::from("/tmp/demo"),
                },
            ]
        );
        assert!(workspaces_from_legacy_toml("not valid toml \x01").is_empty());
        assert!(workspaces_from_legacy_toml("").is_empty());
    }

    #[test]
    fn agent_routes_round_trip_and_keep_the_key_on_partial_update() {
        let directory = tempfile::tempdir().expect("temp dir");
        let store = AgentRouteStore::open(directory.path().join("muxi.db")).expect("store");
        assert!(store.list().unwrap().is_empty());

        let id = store
            .insert(
                "Vendor A",
                "https://a.example",
                "secret-a",
                "model-a",
                "bearer",
            )
            .expect("insert");
        let second = store
            .insert(
                "Vendor B",
                "https://b.example/v1",
                "secret-b",
                "model-b",
                "api_key",
            )
            .expect("insert");
        assert!(second > id);

        let routes = store.list().expect("list");
        assert_eq!(routes.len(), 2);
        assert_eq!(routes[0].name, "Vendor A");
        assert_eq!(routes[0].api_key, "secret-a");
        assert_eq!(routes[1].auth, "api_key");

        assert!(
            store
                .update(
                    id,
                    "Vendor A2",
                    "https://a2.example",
                    None,
                    "model-a2",
                    "bearer"
                )
                .expect("update")
        );
        let updated = store.get(id).expect("get").expect("route");
        assert_eq!(updated.name, "Vendor A2");
        assert_eq!(updated.base_url, "https://a2.example");
        assert_eq!(updated.api_key, "secret-a", "blank edit keeps the key");
        assert_eq!(updated.model, "model-a2");

        assert!(
            store
                .update(
                    id,
                    "Vendor A3",
                    "https://a3.example",
                    Some("rotated"),
                    "model-a3",
                    "api_key"
                )
                .expect("update")
        );
        assert_eq!(store.get(id).unwrap().unwrap().api_key, "rotated");
        assert!(store.get(9_999).unwrap().is_none());
        assert!(
            !store
                .update(9_999, "x", "https://x", None, "m", "bearer")
                .unwrap()
        );

        assert!(store.delete(id).expect("delete"));
        assert!(!store.delete(id).unwrap());
        assert_eq!(store.list().unwrap().len(), 1);
        assert_eq!(store.list().unwrap()[0].name, "Vendor B");
    }
}
