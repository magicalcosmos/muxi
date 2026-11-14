//! Project memory: loads `CLAUDE.md` instruction files the same way Claude
//! Code does (user-global memory plus the project root and its ancestors),
//! and folds them into the provider system prompt.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

/// Longest prefix of one memory file that is sent to the model.
const MAX_FILE_CHARS: usize = 12_000;
/// Total memory budget; later files are truncated or skipped.
const MAX_TOTAL_CHARS: usize = 24_000;
/// Files larger than this are ignored instead of read.
const MAX_FILE_BYTES: u64 = 1_048_576;

const MEMORY_FILES: [&str; 2] = ["CLAUDE.md", ".claude/CLAUDE.md"];

pub fn global_path() -> Option<PathBuf> {
    directories::BaseDirs::new().map(|b| b.home_dir().join(".claude").join("CLAUDE.md"))
}

/// Memory for a main project and its linked projects, including the user's
/// global `~/.claude/CLAUDE.md`.
pub fn load_for(root: &Path, linked: &[PathBuf]) -> String {
    load(root, linked, global_path().as_deref())
}

/// Testable variant with an explicit global memory file. Files closer to the
/// project are appended later, so they read as the more specific instructions.
pub fn load(root: &Path, linked: &[PathBuf], global: Option<&Path>) -> String {
    let mut seen = HashSet::new();
    let mut sections: Vec<String> = Vec::new();
    let mut budget = MAX_TOTAL_CHARS;

    if let Some(path) = global {
        push_section(path, "User memory", &mut sections, &mut seen, &mut budget);
    }

    // Ancestors first (outermost to the project root), matching Claude Code's
    // directory hierarchy. Only the plain `CLAUDE.md` is read above the
    // project root; `.claude/CLAUDE.md` would otherwise duplicate the user's
    // global memory for projects that live under the home directory.
    let mut ancestors: Vec<&Path> = root.ancestors().collect();
    ancestors.reverse();
    for directory in ancestors {
        if directory == root {
            continue;
        }
        push_section(
            &directory.join("CLAUDE.md"),
            "Project memory",
            &mut sections,
            &mut seen,
            &mut budget,
        );
    }
    for name in MEMORY_FILES {
        push_section(
            &root.join(name),
            "Project memory",
            &mut sections,
            &mut seen,
            &mut budget,
        );
    }

    for project in linked {
        for name in MEMORY_FILES {
            push_section(
                &project.join(name),
                "Linked project memory",
                &mut sections,
                &mut seen,
                &mut budget,
            );
        }
    }

    sections.join("\n\n")
}

fn push_section(
    path: &Path,
    label: &str,
    sections: &mut Vec<String>,
    seen: &mut HashSet<PathBuf>,
    budget: &mut usize,
) {
    if *budget < 200 {
        return;
    }
    let Some(text) = read_memory_file(path) else {
        return;
    };
    let key = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if !seen.insert(key) {
        return;
    }
    let chars = text.chars().count();
    let (text, spent) = if chars > *budget {
        let truncated: String = text.chars().take(*budget).collect();
        (format!("{truncated}\n… (memory truncated)"), *budget)
    } else {
        (text, chars)
    };
    *budget -= spent;
    sections.push(format!(
        "## {label}: {}\n{text}",
        path.to_string_lossy().replace('\\', "/")
    ));
}

fn read_memory_file(path: &Path) -> Option<String> {
    let metadata = std::fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    Some(if text.chars().count() > MAX_FILE_CHARS {
        let truncated: String = text.chars().take(MAX_FILE_CHARS).collect();
        format!("{truncated}\n… (truncated)")
    } else {
        text.to_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_global_project_and_ancestor_memory() {
        let base = std::env::temp_dir().join(format!("muxi-memory-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let outer = base.join("lab");
        let root = outer.join("agent");
        let linked = base.join("web");
        std::fs::create_dir_all(root.join(".claude")).expect("root");
        std::fs::create_dir_all(&linked).expect("linked");
        std::fs::write(root.join("CLAUDE.md"), "Use tabs.\n").expect("project memory");
        std::fs::write(root.join(".claude/CLAUDE.md"), "Project rules.\n").expect("dot memory");
        std::fs::write(outer.join("CLAUDE.md"), "Outer rules.\n").expect("outer memory");
        std::fs::write(linked.join("CLAUDE.md"), "Frontend rules.\n").expect("linked memory");
        let global = base.join("global.md");
        std::fs::write(&global, "Global rules.\n").expect("global memory");

        let memory = load(&root, std::slice::from_ref(&linked), Some(&global));
        assert!(memory.contains("User memory"));
        assert!(memory.contains("Global rules."));
        assert!(memory.contains("Outer rules."));
        assert!(
            memory.find("Outer rules.").unwrap() < memory.find("Use tabs.").unwrap(),
            "outer memory comes before the project memory"
        );
        assert!(memory.contains("Project rules."));
        assert!(memory.contains("Frontend rules."));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn missing_and_empty_memory_files_are_skipped() {
        let base = std::env::temp_dir().join(format!("muxi-memory-empty-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("dir");
        std::fs::write(base.join("CLAUDE.md"), "   \n").expect("empty memory");
        assert!(load(&base, &[], None).is_empty());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn memory_is_capped() {
        let base = std::env::temp_dir().join(format!("muxi-memory-cap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("dir");
        std::fs::write(base.join("CLAUDE.md"), "x".repeat(MAX_FILE_CHARS + 500)).expect("memory");
        let memory = load(&base, &[], None);
        assert!(memory.contains("(truncated)"));
        assert!(
            memory.chars().count() < MAX_TOTAL_CHARS + 200,
            "total memory stays bounded"
        );
        let _ = std::fs::remove_dir_all(&base);
    }
}
