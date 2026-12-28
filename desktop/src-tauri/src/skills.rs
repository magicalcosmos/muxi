//! Reusable instruction packs ("skills").
//!
//! A skill is a directory holding a `SKILL.md` file: optional YAML-ish
//! frontmatter (`name`, `description`, `when_to_use`) followed by the
//! instructions. Skills are discovered from `<project>/.muxi/skills` and the
//! user's `~/.muxi/skills`; a project skill overrides a global one with the
//! same name.

use serde::Serialize;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

/// Skills listed in the system prompt; beyond this the index is truncated.
const MAX_SKILLS_IN_INDEX: usize = 160;
/// Longest instruction body returned to the model. Larger skills keep the head
/// of the file and a pointer to the full text, which the model can read with
/// the `Read` tool.
const MAX_BODY_CHARS: usize = 60_000;
/// Description shown in the index.
const MAX_DESCRIPTION_CHARS: usize = 200;
/// `when_to_use` hint shown in the index.
const MAX_WHEN_CHARS: usize = 160;
/// Files larger than this are ignored instead of read.
const MAX_FILE_BYTES: u64 = 524_288;
/// Extra files named in a loaded skill.
const MAX_LISTED_FILES: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SkillView {
    pub name: String,
    pub description: String,
    #[serde(rename = "whenToUse")]
    pub when_to_use: String,
    pub source: String,
    pub directory: String,
    pub file: String,
}

#[derive(Debug, Clone)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub when_to_use: String,
    pub source: &'static str,
    pub directory: PathBuf,
}

impl Skill {
    fn file(&self) -> PathBuf {
        self.directory.join("SKILL.md")
    }
}

#[derive(Debug, Clone, Default)]
pub struct Skills {
    skills: Vec<Skill>,
}

impl Skills {
    /// Discovers project skills first, then global ones, so a project skill
    /// with the same name wins.
    pub fn discover(root: &Path, linked: &[PathBuf]) -> Self {
        let global = directories::BaseDirs::new()
            .map(|home| home.home_dir().join(".muxi").join("skills"));
        Self::discover_in(root, linked, global.as_deref())
    }

    /// Testable variant with an explicit global skills directory.
    pub fn discover_in(root: &Path, linked: &[PathBuf], global: Option<&Path>) -> Self {
        let mut skills = Vec::new();
        let mut seen = HashSet::new();
        scan_dir(
            &root.join(".muxi").join("skills"),
            "project",
            &mut skills,
            &mut seen,
        );
        for project in linked {
            scan_dir(
                &project.join(".muxi").join("skills"),
                "project",
                &mut skills,
                &mut seen,
            );
        }
        if let Some(global) = global {
            scan_dir(global, "global", &mut skills, &mut seen);
        }
        Self { skills }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.skills.is_empty()
    }

    #[must_use]
    pub fn views(&self) -> Vec<SkillView> {
        self.skills
            .iter()
            .map(|skill| SkillView {
                name: skill.name.clone(),
                description: skill.description.clone(),
                when_to_use: skill.when_to_use.clone(),
                source: skill.source.to_owned(),
                directory: skill.directory.to_string_lossy().replace('\\', "/"),
                file: skill.file().to_string_lossy().replace('\\', "/"),
            })
            .collect()
    }

    /// System-prompt section listing the skills. Empty when there are none.
    #[must_use]
    pub fn index_section(&self) -> String {
        if self.skills.is_empty() {
            return String::new();
        }
        let mut text = String::from(
            "Available skills. Each one is a reusable instruction pack stored on disk, not a \
             user request. When a skill matches the task, call the Skill tool with its name and \
             follow the returned instructions:\n",
        );
        for skill in self.skills.iter().take(MAX_SKILLS_IN_INDEX) {
            text.push_str(&format!("- {}: {}", skill.name, skill.description));
            if !skill.when_to_use.is_empty() {
                text.push_str(&format!(" (use when: {})", skill.when_to_use));
            }
            text.push('\n');
        }
        if self.skills.len() > MAX_SKILLS_IN_INDEX {
            text.push_str(&format!(
                "[{} more skills are installed but not listed]\n",
                self.skills.len() - MAX_SKILLS_IN_INDEX
            ));
        }
        text
    }

    #[must_use]
    pub fn find(&self, name: &str) -> Option<&Skill> {
        let wanted = normalize_name(name);
        self.skills.iter().find(|skill| skill.name == wanted)
    }

    /// The instructions returned by the `Skill` tool: the body plus enough
    /// context to open the skill's other files.
    #[must_use]
    pub fn body(&self, name: &str) -> Option<String> {
        let skill = self.find(name)?;
        let text = std::fs::read_to_string(skill.file()).ok()?;
        let body = strip_frontmatter(&text);
        let mut body = body.trim().to_owned();
        if body.chars().count() > MAX_BODY_CHARS {
            body = body.chars().take(MAX_BODY_CHARS).collect::<String>();
            body.push_str(&format!(
                "\n… (skill truncated at {MAX_BODY_CHARS} characters — read the rest of the \
                 instructions from {})",
                skill.file().to_string_lossy().replace('\\', "/")
            ));
        }
        let mut text = format!("Skill: {}\n\n{body}", skill.name);
        text.push_str(&format!(
            "\n\nSkill directory: {}",
            skill.directory.to_string_lossy().replace('\\', "/")
        ));
        let files = other_files(&skill.directory);
        if !files.is_empty() {
            text.push_str("\nFiles in the skill directory: ");
            text.push_str(&files.join(", "));
        }
        Some(text)
    }

    /// Recognises a leading `/name` token naming a skill. Returns the matched
    /// skill and the remaining text (never empty).
    #[must_use]
    pub fn slash(&self, prompt: &str) -> Option<(String, String)> {
        let trimmed = prompt.trim_start();
        let rest = trimmed.strip_prefix('/')?;
        if rest.starts_with('/') {
            return None;
        }
        let end = rest
            .find(char::is_whitespace)
            .unwrap_or(rest.len());
        let name = normalize_name(&rest[..end]);
        if name.is_empty() {
            return None;
        }
        let skill = self.skills.iter().find(|skill| skill.name == name)?;
        let arguments = rest[end..].trim().to_owned();
        let arguments = if arguments.is_empty() {
            format!("Follow the `{}` skill instructions.", skill.name)
        } else {
            arguments
        };
        Some((skill.name.clone(), arguments))
    }
}

/// Creates `<home>/.muxi/skills/<name>/SKILL.md` and returns the new skill.
pub fn create(name: &str, description: &str) -> Result<SkillView, String> {
    let name = normalize_name(name);
    if name.is_empty() || name.len() > 60 {
        return Err("Skill name must be 1-60 characters (letters, digits, - or _)".into());
    }
    let home = directories::BaseDirs::new()
        .map(|dirs| dirs.home_dir().to_path_buf())
        .ok_or_else(|| "cannot locate the home directory".to_owned())?;
    let directory = home.join(".muxi").join("skills").join(&name);
    let file = directory.join("SKILL.md");
    if file.exists() {
        return Err(format!("skill `{name}` already exists"));
    }
    let description = description.trim();
    let summary = if description.is_empty() {
        "Describe what this skill does.".to_owned()
    } else {
        description.to_owned()
    };
    std::fs::create_dir_all(&directory).map_err(|error| format!("cannot create skill: {error}"))?;
    let template = format!(
        "---\nname: {name}\ndescription: {summary}\nwhen_to_use: Describe when the model should \
         load this skill.\n---\n\n# {name}\n\nWrite the step-by-step instructions here. Reference \
         other files in this directory by name.\n"
    );
    std::fs::write(&file, template).map_err(|error| format!("cannot write skill: {error}"))?;
    Ok(SkillView {
        name,
        description: summary,
        when_to_use: String::new(),
        source: "global".to_owned(),
        directory: directory.to_string_lossy().replace('\\', "/"),
        file: file.to_string_lossy().replace('\\', "/"),
    })
}

fn scan_dir(dir: &Path, source: &'static str, skills: &mut Vec<Skill>, seen: &mut HashSet<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        if !entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
            continue;
        }
        let directory = entry.path();
        if let Some(skill) = read_skill(&directory, source)
            && seen.insert(skill.name.clone())
        {
            skills.push(skill);
        }
    }
}

fn read_skill(directory: &Path, source: &'static str) -> Option<Skill> {
    let file = directory.join("SKILL.md");
    let metadata = std::fs::metadata(&file).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES {
        return None;
    }
    let text = std::fs::read_to_string(&file).ok()?;
    let fields = frontmatter_fields(&text);
    let fallback_name = directory.file_name()?.to_string_lossy().into_owned();
    let name = fields
        .iter()
        .find(|(key, _)| key == "name")
        .map(|(_, value)| normalize_name(value))
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| normalize_name(&fallback_name));
    if name.is_empty() {
        return None;
    }
    let description = fields
        .iter()
        .find(|(key, _)| key == "description")
        .map(|(_, value)| clip(value, MAX_DESCRIPTION_CHARS))
        .filter(|value| !value.is_empty())
        .or_else(|| {
            strip_frontmatter(&text)
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty() && !line.starts_with('#'))
                .map(|line| clip(line, MAX_DESCRIPTION_CHARS))
        })
        .unwrap_or_default();
    let when_to_use = fields
        .iter()
        .find(|(key, _)| key == "when_to_use" || key == "when-to-use" || key == "whenToUse")
        .map(|(_, value)| clip(value, MAX_WHEN_CHARS))
        .unwrap_or_default();
    Some(Skill {
        name,
        description,
        when_to_use,
        source,
        directory: directory.to_path_buf(),
    })
}

/// Parses the `key: value` pairs between `---` markers. The parser is
/// deliberately small: skills only need flat string fields.
fn frontmatter_fields(text: &str) -> Vec<(String, String)> {
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("---") {
        return Vec::new();
    }
    let mut fields = Vec::new();
    for line in lines {
        let line = line.trim();
        if line == "---" {
            break;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim().to_owned();
        let value = value
            .trim()
            .trim_matches(|character| character == '"' || character == '\'')
            .to_owned();
        if !key.is_empty() && !value.is_empty() {
            fields.push((key, value));
        }
    }
    fields
}

fn strip_frontmatter(text: &str) -> &str {
    if text.lines().next().map(str::trim) != Some("---") {
        return text;
    }
    let mut offset = 0;
    let mut seen_marker = false;
    for line in text.split_inclusive('\n') {
        offset += line.len();
        if line.trim() == "---" {
            if seen_marker {
                return &text[offset..];
            }
            seen_marker = true;
        }
    }
    text
}

fn other_files(directory: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name() != "SKILL.md")
        .take(MAX_LISTED_FILES)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Skill names are lowercase, with spaces and punctuation folded to `-`.
fn normalize_name(raw: &str) -> String {
    let mut name = String::new();
    let mut last_dash = false;
    for character in raw.trim().chars() {
        let character = character.to_ascii_lowercase();
        if character.is_ascii_alphanumeric() || character == '_' {
            name.push(character);
            last_dash = false;
        } else if (character.is_whitespace() || character == '-') && !last_dash && !name.is_empty() {
            name.push('-');
            last_dash = true;
        }
    }
    while name.ends_with('-') {
        name.pop();
    }
    name.truncate(60);
    name
}

fn clip(text: &str, limit: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let mut clipped: String = text.chars().take(limit).collect();
    clipped.push('…');
    clipped
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("muxi-skills-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        dir
    }

    fn write_skill(root: &Path, name: &str, body: &str) {
        let dir = root.join(".muxi").join("skills").join(name);
        std::fs::create_dir_all(&dir).expect("skill dir");
        std::fs::write(dir.join("SKILL.md"), body).expect("skill file");
    }

    #[test]
    fn project_skills_override_global_ones() {
        let root = fixture("discover");
        let global = fixture("discover-global");
        let global_skills = global.join(".muxi").join("skills");
        write_skill(&root, "alpha", "---\nname: alpha\ndescription: Project alpha\n---\nProject body\n");
        write_skill(&root, "beta", "---\nname: beta\ndescription: Project beta\nwhen_to_use: reviews\n---\nBeta body\n");
        std::fs::create_dir_all(global_skills.join("alpha")).expect("global alpha");
        std::fs::write(
            global_skills.join("alpha").join("SKILL.md"),
            "---\nname: alpha\ndescription: Global alpha\n---\nGlobal body\n",
        )
        .expect("global skill");
        std::fs::create_dir_all(global_skills.join("gamma")).expect("global gamma");
        std::fs::write(
            global_skills.join("gamma").join("SKILL.md"),
            "---\nname: gamma\ndescription: Global gamma\n---\nGamma body\n",
        )
        .expect("global skill");
        let skills = Skills::discover_in(&root, &[], Some(&global_skills));
        assert_eq!(skills.views().len(), 3);
        let alpha = skills.find("alpha").expect("alpha");
        assert_eq!(alpha.description, "Project alpha");
        assert_eq!(alpha.source, "project");
        assert_eq!(skills.find("gamma").expect("gamma").source, "global");
        let beta = skills.find("beta").expect("beta");
        assert_eq!(beta.description, "Project beta");
        assert_eq!(beta.when_to_use, "reviews");
        let index = skills.index_section();
        assert!(index.contains("- beta: Project beta (use when: reviews)"));
        let body = skills.body("beta").expect("body");
        assert!(body.contains("Beta body"));
        assert!(!body.contains("---"), "frontmatter is stripped");
        assert!(body.contains("Skill directory:"));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&global);
    }

    #[test]
    fn slash_recognises_installed_skills_only() {
        let root = fixture("slash");
        write_skill(&root, "review", "---\nname: review\ndescription: Review code\n---\nSteps\n");
        let skills = Skills::discover(&root, &[]);
        assert_eq!(
            skills.slash("/review src/main.rs"),
            Some(("review".to_owned(), "src/main.rs".to_owned()))
        );
        let (_, rest) = skills.slash("/review ").expect("skill");
        assert!(rest.contains("Follow the `review` skill"));
        assert!(skills.slash("/unknown hi").is_none());
        assert!(skills.slash("plain text").is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_and_empty_directories_are_ignored() {
        let root = fixture("empty");
        let global = fixture("empty-global");
        let skills = Skills::discover_in(&root, &[], Some(&global));
        assert!(skills.is_empty());
        assert!(skills.index_section().is_empty());
        assert!(skills.body("nope").is_none());
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&global);
    }

    #[test]
    fn bodies_are_capped() {
        let root = fixture("cap");
        let long = "x".repeat(MAX_BODY_CHARS + 500);
        write_skill(&root, "long", &format!("---\nname: long\ndescription: Long\n---\n{long}"));
        let skills = Skills::discover(&root, &[]);
        let body = skills.body("long").expect("body");
        assert!(body.contains("skill truncated"));
        assert!(body.chars().count() < MAX_BODY_CHARS + 300);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn frontmatter_accepts_quoted_values_and_ignores_body_colons() {
        let fields = frontmatter_fields(
            "---\nname: 'quoted name'\ndescription: \"A description\"\n---\nBody: still body\n",
        );
        assert!(fields.contains(&("name".to_owned(), "quoted name".to_owned())));
        assert!(fields.contains(&("description".to_owned(), "A description".to_owned())));
        assert_eq!(strip_frontmatter("---\nname: x\n---\nBody"), "Body");
        assert_eq!(strip_frontmatter("Body only"), "Body only");
    }

    #[test]
    fn names_are_normalized() {
        assert_eq!(normalize_name("Code Review!"), "code-review");
        assert_eq!(normalize_name("  --x--  "), "x");
        assert_eq!(normalize_name(""), "");
    }
}
