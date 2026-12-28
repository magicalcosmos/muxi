//! Tools the desktop app executes for the AI agent loop.
//!
//! Paths resolve inside the workspace's project roots; commands run in the
//! active project. Output is capped so a runaway command cannot flood the
//! conversation.

use muxi_provider::ToolDefinition;
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

/// Maximum characters of command output sent back to the model.
const MAX_COMMAND_OUTPUT: usize = 30_000;
/// Lines returned by `Read` when the model does not ask for a range.
const READ_DEFAULT_LINES: usize = 2_000;
/// Total characters `Read` returns in one call.
const MAX_READ_CHARS: usize = 200_000;
/// Match cap shared by `Glob` and `Grep`.
const MAX_MATCHES: usize = 200;
/// Directories that never take part in search: generated or dependency trees.
const SKIP_DIRS: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    "node_modules",
    "target",
    "dist",
    "build",
    ".idea",
    ".vscode",
    "__pycache__",
    ".venv",
    "venv",
    ".next",
    ".nuxt",
];

#[derive(Debug)]
pub struct ToolOutput {
    pub text: String,
    pub is_error: bool,
}

impl ToolOutput {
    #[must_use]
    pub fn ok(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: false,
        }
    }

    #[must_use]
    pub fn failed(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: true,
        }
    }
}

/// Tool that loads a reusable instruction pack. Offered only when the
/// workspace has at least one skill; the agent loop executes it.
#[must_use]
pub fn skill_definition() -> ToolDefinition {
    ToolDefinition {
        name: "Skill".to_owned(),
        description: "Load a reusable instruction pack (skill) by name and follow it. Call this \
                      when the task matches one of the skills listed in the system prompt. \
                      Returns the skill's instructions and the directory holding its support \
                      files."
            .to_owned(),
        input_schema: serde_json::json!({
            "type": "object",
            "properties": {
                "skill": { "type": "string", "description": "Skill name exactly as listed." }
            },
            "required": ["skill"]
        }),
    }
}

/// Tools offered to the model. Plan mode sends none.
#[must_use]
pub fn definitions() -> Vec<ToolDefinition> {
    vec![
        ToolDefinition {
            name: "Bash".to_owned(),
            description: "Run a shell command in the project root (cmd.exe on Windows, sh \
                          elsewhere). Use it to run Python scripts, builds, tests and git. \
                          Commands must be non-interactive; they time out after 120 seconds by \
                          default. Returns the exit code and combined output."
                .to_owned(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string", "description": "Command line to run." },
                    "timeout_ms": { "type": "integer", "description": "Timeout in milliseconds (max 600000)." }
                },
                "required": ["command"]
            }),
        },
        ToolDefinition {
            name: "Read".to_owned(),
            description: "Read a text file from the project. Returns numbered lines; use \
                          offset/limit for long files."
                .to_owned(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File path, relative to the project root." },
                    "offset": { "type": "integer", "description": "First line to return (0-based)." },
                    "limit": { "type": "integer", "description": "Maximum number of lines." }
                },
                "required": ["path"]
            }),
        },
        ToolDefinition {
            name: "Write".to_owned(),
            description: "Create or overwrite a file with the given content. Parent directories \
                          are created automatically."
                .to_owned(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File path, relative to the project root." },
                    "content": { "type": "string", "description": "Full file content." }
                },
                "required": ["path", "content"]
            }),
        },
        ToolDefinition {
            name: "Edit".to_owned(),
            description: "Replace an exact string in a file. `old_string` must match exactly and \
                          be unique unless `replace_all` is true."
                .to_owned(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File path, relative to the project root." },
                    "old_string": { "type": "string", "description": "Exact text to replace." },
                    "new_string": { "type": "string", "description": "Replacement text." },
                    "replace_all": { "type": "boolean", "description": "Replace every occurrence." }
                },
                "required": ["path", "old_string", "new_string"]
            }),
        },
        ToolDefinition {
            name: "Glob".to_owned(),
            description: "Find files by wildcard pattern (`*`, `?`, `**`), e.g. `src/**/*.ts`. \
                          Returns paths relative to the project root."
                .to_owned(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "pattern": { "type": "string", "description": "Wildcard pattern." },
                    "path": { "type": "string", "description": "Directory to search from (default: project root)." }
                },
                "required": ["pattern"]
            }),
        },
        ToolDefinition {
            name: "Grep".to_owned(),
            description: "Search file contents for a literal string. Returns `path:line: text` \
                          entries, capped at 200 matches."
                .to_owned(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "pattern": { "type": "string", "description": "Text to search for." },
                    "path": { "type": "string", "description": "Directory to search from (default: project root)." },
                    "glob": { "type": "string", "description": "Only search files matching this wildcard." },
                    "case_insensitive": { "type": "boolean", "description": "Ignore case." }
                },
                "required": ["pattern"]
            }),
        },
    ]
}

/// Runs one tool call and returns the text sent back to the model.
#[must_use]
pub fn execute(root: &Path, extras: &[PathBuf], name: &str, input: &serde_json::Value) -> ToolOutput {
    // The active project comes first; relative paths and the shell use it,
    // while file tools may also reach the workspace's other projects.
    let roots: Vec<PathBuf> = std::iter::once(root.to_path_buf())
        .chain(extras.iter().cloned())
        .collect();
    let result = match name {
        "Bash" => bash(root, input),
        "Read" => read(&roots, input),
        "Write" => write(&roots, input),
        "Edit" => edit(&roots, input),
        "Glob" => glob(&roots, input),
        "Grep" => grep(&roots, input),
        other => return ToolOutput::failed(format!("unknown tool `{other}`")),
    };
    match result {
        Ok(output) => output,
        Err(error) => ToolOutput::failed(error),
    }
}

fn string_field(input: &serde_json::Value, key: &str) -> Result<String, String> {
    input
        .get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("missing string argument `{key}`"))
}

fn usize_field(input: &serde_json::Value, key: &str) -> Option<usize> {
    input
        .get(key)
        .and_then(serde_json::Value::as_u64)
        .and_then(|value| usize::try_from(value).ok())
}

fn bool_field(input: &serde_json::Value, key: &str) -> bool {
    input
        .get(key)
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
}

/// Resolves a model-supplied path against the workspace roots and refuses
/// anything that escapes them. The first root is the active project, which
/// relative paths use.
fn resolve(roots: &[PathBuf], raw: &str) -> Result<PathBuf, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("path is empty".to_owned());
    }
    // Compare against canonical roots: temp directories and 8.3 short names
    // differ from their canonical spelling, which would otherwise make every
    // child look like it escapes the sandbox.
    let roots: Vec<PathBuf> = roots.iter().map(|root| normalize(root)).collect();
    let primary = roots
        .first()
        .ok_or_else(|| "no project root is available".to_owned())?;
    let candidate = Path::new(raw);
    let candidate = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        primary.join(candidate)
    };
    let candidate = normalize(&candidate);
    if roots.iter().any(|root| candidate == *root || candidate.starts_with(root)) {
        return Ok(candidate);
    }
    let names = roots
        .iter()
        .map(|root| root.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    Err(format!(
        "path `{raw}` is outside the workspace ({names})"
    ))
}

/// Strips whichever workspace root contains `path`, for display in results.
fn relative_to<'a>(roots: &[PathBuf], path: &'a Path) -> &'a Path {
    roots
        .iter()
        .find_map(|root| path.strip_prefix(root).ok())
        .unwrap_or(path)
}

/// Canonicalizes the longest existing prefix so `..` and symlinks are resolved
/// even for files that do not exist yet.
fn normalize(path: &Path) -> PathBuf {
    if let Ok(canonical) = std::fs::canonicalize(path) {
        return muxi_tools::canonicalize(&canonical).unwrap_or(canonical);
    }
    let Some(parent) = path.parent() else {
        return path.to_path_buf();
    };
    let Some(name) = path.file_name() else {
        return path.to_path_buf();
    };
    normalize(parent).join(name)
}

fn truncate_output(mut text: String) -> String {
    if text.chars().count() <= MAX_COMMAND_OUTPUT {
        return text;
    }
    let head: String = text.chars().take(MAX_COMMAND_OUTPUT * 2 / 3).collect();
    let tail: String = text
        .chars()
        .skip(text.chars().count() - MAX_COMMAND_OUTPUT / 3)
        .collect();
    text = format!("{head}\n\n[... output truncated ...]\n\n{tail}");
    text
}

fn bash(root: &Path, input: &serde_json::Value) -> Result<ToolOutput, String> {
    let command = string_field(input, "command")?;
    if command.trim().is_empty() {
        return Err("command is empty".to_owned());
    }
    let timeout = usize_field(input, "timeout_ms")
        .map(|value| value.clamp(1_000, 600_000))
        .unwrap_or(120_000);
    #[cfg(windows)]
    let mut process = {
        // Rust quotes arguments for the C runtime, but cmd.exe parses its own
        // way and would hand the child `\"import` instead of `"import"`.
        // Pass the line raw, wrapped in the one pair of quotes /S strips.
        use std::os::windows::process::CommandExt;
        let mut process = Command::new("cmd.exe");
        process.arg("/D").arg("/S").arg("/C");
        process.raw_arg(format!("\"{command}\""));
        // Without CREATE_NO_WINDOW every tool call flashes a console window in
        // front of the app; the GUI process has no console of its own.
        process.creation_flags(0x0800_0000);
        process
    };
    #[cfg(not(windows))]
    let mut process = {
        let mut process = Command::new("sh");
        process.arg("-c").arg(&command);
        process
    };
    let mut child = process
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("failed to start command: {error}"))?;
    let mut stdout = child.stdout.take().ok_or("no stdout")?;
    let mut stderr = child.stderr.take().ok_or("no stderr")?;
    let out_task = std::thread::spawn(move || {
        let mut buffer = Vec::new();
        let _ = stdout.read_to_end(&mut buffer);
        String::from_utf8_lossy(&buffer).into_owned()
    });
    let err_task = std::thread::spawn(move || {
        let mut buffer = Vec::new();
        let _ = stderr.read_to_end(&mut buffer);
        String::from_utf8_lossy(&buffer).into_owned()
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {}
            Err(error) => return Err(format!("failed to wait for command: {error}")),
        }
        if started.elapsed() > Duration::from_millis(timeout as u64) {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(40));
    };
    // Readers end when the pipes close; kill() closes them even on timeout.
    let stdout = out_task.join().unwrap_or_default();
    let stderr = err_task.join().unwrap_or_default();
    let mut text = String::new();
    match status {
        Some(status) => {
            let code = status.code().map_or_else(
                || "terminated by signal".to_owned(),
                |code| format!("exit code {code}"),
            );
            text.push_str(&format!("[{code}]\n"));
        }
        None => text.push_str(&format!("[timed out after {timeout} ms]\n")),
    }
    if !stdout.trim().is_empty() {
        text.push_str(&stdout);
    }
    if !stderr.trim().is_empty() {
        if !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str("[stderr]\n");
        text.push_str(&stderr);
    }
    if text.trim().is_empty() {
        text.push_str("[no output]");
    }
    let is_error = status.is_none_or(|status| !status.success());
    Ok(ToolOutput {
        text: truncate_output(text),
        is_error,
    })
}

fn read(roots: &[PathBuf], input: &serde_json::Value) -> Result<ToolOutput, String> {
    let path = string_field(input, "path")?;
    let path = resolve(roots, &path)?;
    let bytes = std::fs::read(&path).map_err(|error| format!("cannot read {path:?}: {error}"))?;
    if bytes.iter().take(8192).any(|byte| *byte == 0) {
        return Err(format!("{} is a binary file", path.display()));
    }
    let text = String::from_utf8(bytes).map_err(|_| format!("{} is not UTF-8", path.display()))?;
    let offset = usize_field(input, "offset").unwrap_or(0);
    let limit = usize_field(input, "limit")
        .unwrap_or(READ_DEFAULT_LINES)
        .clamp(1, 20_000);
    let lines: Vec<&str> = text.lines().collect();
    if offset >= lines.len() && !lines.is_empty() {
        return Err(format!(
            "offset {offset} is past the end ({} lines)",
            lines.len()
        ));
    }
    let mut body = String::new();
    for (index, line) in lines.iter().enumerate().skip(offset).take(limit) {
        body.push_str(&format!("{:>6}\t{line}\n", index + 1));
        if body.len() > MAX_READ_CHARS {
            body.push_str("[... file continues ...]\n");
            break;
        }
    }
    if offset + limit < lines.len() {
        body.push_str(&format!(
            "\n[showing lines {}-{} of {}]",
            offset + 1,
            (offset + limit).min(lines.len()),
            lines.len()
        ));
    }
    Ok(ToolOutput::ok(body))
}

fn write(roots: &[PathBuf], input: &serde_json::Value) -> Result<ToolOutput, String> {
    let path = string_field(input, "path")?;
    let content = string_field(input, "content")?;
    let path = resolve(roots, &path)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    std::fs::write(&path, content.as_bytes())
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    Ok(ToolOutput::ok(format!(
        "Wrote {} bytes to {}",
        content.len(),
        path.display()
    )))
}

fn edit(roots: &[PathBuf], input: &serde_json::Value) -> Result<ToolOutput, String> {
    let path = string_field(input, "path")?;
    let old = string_field(input, "old_string")?;
    let new = string_field(input, "new_string")?;
    if old.is_empty() {
        return Err("old_string is empty".to_owned());
    }
    let path = resolve(roots, &path)?;
    let text = std::fs::read_to_string(&path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let count = text.matches(&old).count();
    if count == 0 {
        return Err(format!("`old_string` was not found in {}", path.display()));
    }
    let replace_all = bool_field(input, "replace_all");
    if count > 1 && !replace_all {
        return Err(format!(
            "`old_string` matches {count} places in {}; pass a longer unique string or set replace_all",
            path.display()
        ));
    }
    let updated = if replace_all {
        text.replace(&old, &new)
    } else {
        text.replacen(&old, &new, 1)
    };
    std::fs::write(&path, updated.as_bytes())
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    Ok(ToolOutput::ok(format!(
        "Replaced {count} occurrence(s) in {}",
        path.display()
    )))
}

fn glob(roots: &[PathBuf], input: &serde_json::Value) -> Result<ToolOutput, String> {
    let root = roots
        .first()
        .ok_or_else(|| "no project root is available".to_owned())?;
    let pattern = string_field(input, "pattern")?;
    let base = match input.get("path").and_then(serde_json::Value::as_str) {
        Some(path) if !path.trim().is_empty() => resolve(roots, path)?,
        _ => root.clone(),
    };
    let mut matches = Vec::new();
    walk(&base, &mut |path| {
        let relative = relative_to(roots, path);
        let relative = relative.to_string_lossy().replace('\\', "/");
        if wildcard_match(&pattern.replace('\\', "/"), &relative) {            matches.push(relative);
            matches.len() >= MAX_MATCHES
        } else {
            false
        }
    });
    if matches.is_empty() {
        return Ok(ToolOutput::ok("No files matched."));
    }
    let stop = matches.len() >= MAX_MATCHES;
    let mut text = matches.join("\n");
    if stop {
        text.push_str(&format!("\n[stopped at {MAX_MATCHES} matches]"));
    }
    Ok(ToolOutput::ok(text))
}

fn grep(roots: &[PathBuf], input: &serde_json::Value) -> Result<ToolOutput, String> {
    let needle = string_field(input, "pattern")?;
    if needle.is_empty() {
        return Err("pattern is empty".to_owned());
    }
    let base = match input.get("path").and_then(serde_json::Value::as_str) {
        Some(path) if !path.trim().is_empty() => resolve(roots, path)?,
        _ => roots
            .first()
            .cloned()
            .ok_or_else(|| "no project root is available".to_owned())?,
    };
    let glob_filter = input
        .get("glob")
        .and_then(serde_json::Value::as_str)
        .map(|pattern| pattern.replace('\\', "/"));
    let case_insensitive = bool_field(input, "case_insensitive");
    let haystack = if case_insensitive {
        needle.to_lowercase()
    } else {
        needle.clone()
    };
    let mut matches = Vec::new();
    walk(&base, &mut |path| {
        if let Some(filter) = &glob_filter {
            let relative = relative_to(roots, path);
            if !wildcard_match(filter, &relative.to_string_lossy().replace('\\', "/")) {
                return false;
            }
        }
        let Ok(metadata) = std::fs::metadata(path) else {
            return false;
        };
        if metadata.len() > 1_000_000 {
            return false;
        }
        let Ok(bytes) = std::fs::read(path) else {
            return false;
        };
        if bytes.iter().take(8192).any(|byte| *byte == 0) {
            return false;
        }
        let Ok(text) = String::from_utf8(bytes) else {
            return false;
        };
        let relative = relative_to(roots, path);
        let relative = relative.to_string_lossy().replace('\\', "/");
        for (index, line) in text.lines().enumerate() {
            let hit = if case_insensitive {
                line.to_lowercase().contains(&haystack)
            } else {
                line.contains(&haystack)
            };
            if hit {
                matches.push(format!("{relative}:{}: {}", index + 1, line.trim_end()));
                if matches.len() >= MAX_MATCHES {
                    return true;
                }
            }
        }
        false
    });
    if matches.is_empty() {
        return Ok(ToolOutput::ok("No matches."));
    }
    let stop = matches.len() >= MAX_MATCHES;
    let mut text = matches.join("\n");
    if stop {
        text.push_str(&format!("\n[stopped at {MAX_MATCHES} matches]"));
    }
    Ok(ToolOutput::ok(text))
}

/// Depth-first walk that skips generated directories. `visit` returns true to
/// stop the whole walk.
fn walk(dir: &Path, visit: &mut impl FnMut(&Path) -> bool) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            let name = entry.file_name();
            if SKIP_DIRS.iter().any(|skip| name == *skip) {
                continue;
            }
            walk(&path, visit);
        } else if file_type.is_file() && visit(&path) {
            return;
        }
    }
}

/// Matches a slash-separated wildcard pattern against a slash-separated path.
/// `**` matches any number of path segments, `*` and `?` stay within one.
fn wildcard_match(pattern: &str, path: &str) -> bool {
    let pattern: Vec<&str> = pattern.split('/').filter(|part| !part.is_empty()).collect();
    let path: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    match_segments(&pattern, &path)
}

fn match_segments(pattern: &[&str], path: &[&str]) -> bool {
    match pattern.split_first() {
        None => path.is_empty(),
        Some((&"**", rest)) => {
            // `**` consumes zero or more segments.
            (0..=path.len()).any(|skip| match_segments(rest, &path[skip..]))
        }
        Some((segment, rest)) => match path.split_first() {
            None => false,
            Some((candidate, path_rest)) => {
                glob_segment(segment, candidate) && match_segments(rest, path_rest)
            }
        },
    }
}

fn glob_segment(pattern: &str, name: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let name: Vec<char> = name.chars().collect();
    let (mut p, mut n) = (0usize, 0usize);
    let (mut star, mut star_name) = (None, 0usize);
    while n < name.len() {
        match pattern.get(p) {
            Some('*') => {
                star = Some(p);
                star_name = n;
                p += 1;
            }
            Some('?') => {
                p += 1;
                n += 1;
            }
            Some(&ch) if ch == name[n] => {
                p += 1;
                n += 1;
            }
            _ => match star {
                Some(index) => {
                    p = index + 1;
                    star_name += 1;
                    n = star_name;
                }
                None => return false,
            },
        }
    }
    pattern[p..].iter().all(|ch| *ch == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcards_handle_stars_and_double_stars() {
        assert!(wildcard_match("*.rs", "main.rs"));
        assert!(wildcard_match("src/*.rs", "src/main.rs"));
        assert!(!wildcard_match("src/*.rs", "src/a/main.rs"));
        assert!(wildcard_match("src/**/*.rs", "src/a/main.rs"));
        assert!(wildcard_match("src/**/*.rs", "src/main.rs"));
        assert!(wildcard_match("**/*.md", "docs/a/b.md"));
        assert!(!wildcard_match("*.md", "docs/a/b.md"));
        assert!(wildcard_match("a?c.txt", "abc.txt"));
    }

    #[test]
    fn paths_outside_the_root_are_rejected() {
        let root = std::env::temp_dir().join("muxi-tool-root-test");
        std::fs::create_dir_all(&root).expect("root");
        let root = std::fs::canonicalize(&root).expect("canonical root");
        let roots = [root.clone()];
        assert!(super::resolve(&roots, "inside.txt").is_ok());
        assert!(super::resolve(&roots, "../outside.txt").is_err());
        let absolute = root.join("inside.txt");
        assert!(super::resolve(&roots, &absolute.to_string_lossy()).is_ok());
        // A sibling project is reachable only when the workspace lists it.
        let other = std::env::temp_dir().join("muxi-tool-other-root-test");
        std::fs::create_dir_all(&other).expect("other root");
        let other = std::fs::canonicalize(&other).expect("canonical other root");
        let sibling = other.join("note.txt");
        assert!(super::resolve(&roots, &sibling.to_string_lossy()).is_err());
        let both = [root.clone(), other.clone()];
        assert!(super::resolve(&both, &sibling.to_string_lossy()).is_ok());
    }

    #[test]
    fn edit_replaces_a_unique_string() {
        let dir = std::env::temp_dir().join("muxi-tool-edit-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let file = dir.join("a.txt");
        std::fs::write(&file, "alpha beta gamma").expect("write");
        let input = serde_json::json!({
            "path": "a.txt",
            "old_string": "beta",
            "new_string": "BETA"
        });
        let output = super::execute(&dir, &[], "Edit", &input);
        assert!(!output.is_error, "{}", output.text);
        assert_eq!(
            std::fs::read_to_string(&file).expect("read"),
            "alpha BETA gamma"
        );
    }

    #[test]
    fn bash_runs_in_the_root() {
        let dir = std::env::temp_dir().join("muxi-tool-bash-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::write(dir.join("marker.txt"), "here").expect("write");
        let command = if cfg!(windows) {
            "type marker.txt"
        } else {
            "cat marker.txt"
        };
        let output = super::execute(&dir, &[], "Bash", &serde_json::json!({ "command": command }));
        assert!(!output.is_error, "{}", output.text);
        assert!(output.text.contains("here"), "{}", output.text);
    }

    #[test]
    fn bash_preserves_quoted_arguments() {
        if !cfg!(windows) {
            return;
        }
        let dir = std::env::temp_dir().join("muxi-tool-quote-test");
        std::fs::create_dir_all(&dir).expect("dir");
        // Rust's C-runtime quoting used to leak a backslash into the quotes,
        // so `python -c "..."` reached Python as `\"...` and failed.
        let output = super::execute(
            &dir,
            &[],
            "Bash",
            &serde_json::json!({ "command": "echo \"a b\"" }),
        );
        assert!(!output.is_error, "{}", output.text);
        assert!(output.text.contains("\"a b\""), "{}", output.text);
    }
}
