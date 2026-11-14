//! Workspace file search and bounded preview for the file picker.

use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_FILES: usize = 20_000;
const MAX_DIRECTORIES: usize = 5_000;
const PREVIEW_BYTES: u64 = 16 * 1024;

#[derive(Debug, Default)]
pub struct FilePicker {
    pub files: Vec<PathBuf>,
    pub matches: Vec<usize>,
    pub selected: usize,
    pub preview: String,
    pub truncated: bool,
}

impl FilePicker {
    pub fn scan(root: &Path) -> Self {
        let mut picker = Self::default();
        let mut dirs = vec![root.to_path_buf()];
        let mut visited = 0;
        while let Some(dir) = dirs.pop() {
            visited += 1;
            if visited > MAX_DIRECTORIES || picker.files.len() >= MAX_FILES {
                picker.truncated = true;
                break;
            }
            let Ok(entries) = std::fs::read_dir(dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                let path = entry.path();
                if kind.is_dir() {
                    if entry.file_name() != ".git" && entry.file_name() != "target" {
                        dirs.push(path);
                    }
                } else if kind.is_file()
                    && let Ok(relative) = path.strip_prefix(root)
                {
                    picker.files.push(relative.to_path_buf());
                    if picker.files.len() >= MAX_FILES {
                        picker.truncated = true;
                        break;
                    }
                }
            }
        }
        picker.files.sort();
        picker.filter(root, "");
        picker
    }

    pub fn filter(&mut self, root: &Path, query: &str) {
        let query = query.to_lowercase().replace('\\', "/");
        self.matches = self
            .files
            .iter()
            .enumerate()
            .filter_map(|(index, path)| {
                let text = path.to_string_lossy().to_lowercase().replace('\\', "/");
                // Subsequence matching makes short, fuzzy queries useful.
                let mut chars = text.chars();
                query
                    .chars()
                    .all(|c| chars.by_ref().any(|x| x == c))
                    .then_some(index)
            })
            .collect();
        self.selected = 0;
        self.update_preview(root);
    }

    pub fn selected_path(&self) -> Option<&Path> {
        self.matches
            .get(self.selected)
            .and_then(|&i| self.files.get(i))
            .map(PathBuf::as_path)
    }

    pub fn step(&mut self, root: &Path, up: bool) {
        self.selected = if up {
            self.selected.saturating_sub(1)
        } else {
            (self.selected + 1).min(self.matches.len().saturating_sub(1))
        };
        self.update_preview(root);
    }

    fn update_preview(&mut self, root: &Path) {
        self.preview = self.selected_path().map_or_else(
            || "No matching files".to_owned(),
            |path| {
                let full = root.join(path);
                // Recheck the boundary if the file changed after indexing.
                let Ok(canonical) = muxi_tools::canonicalize(&full) else {
                    return "Cannot read file".to_owned();
                };
                if !canonical.starts_with(root) {
                    return "File is outside the workspace".to_owned();
                }
                let Ok(file) = std::fs::File::open(canonical) else {
                    return "Cannot read file".to_owned();
                };
                let mut bytes = Vec::new();
                if file.take(PREVIEW_BYTES).read_to_end(&mut bytes).is_err() {
                    return "Cannot read file".to_owned();
                }
                if bytes.contains(&0) {
                    return "Binary file — preview unavailable".to_owned();
                }
                match String::from_utf8(bytes) {
                    Ok(text) => text,
                    Err(error) if error.utf8_error().error_len().is_none() => {
                        let end = error.utf8_error().valid_up_to();
                        String::from_utf8_lossy(&error.into_bytes()[..end]).into_owned()
                    }
                    Err(_) => "Non-UTF-8 file — preview unavailable".to_owned(),
                }
            },
        );
    }
}
