//! Checkpoints for the `:rewind` command: per-prompt snapshots of the
//! conversation state and of every text file the TUI saved while that prompt
//! was the newest checkpoint.

use std::path::{Path, PathBuf};

/// Oldest checkpoints are dropped beyond this count; rewind only sees the
/// most recent window of the session.
const MAX_CHECKPOINTS: usize = 50;

/// One tracked file write: the on-disk content read immediately before the
/// TUI saved the buffer, and the content the save wrote.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct FileChange {
    pub path: PathBuf,
    pub before: String,
    pub after: String,
}

/// A rewind point created when a prompt is sent: the conversation state from
/// before the prompt plus every file the TUI saved from that point until the
/// next checkpoint.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Checkpoint {
    pub prompt: String,
    pub prompt_before: Option<String>,
    pub response_before: String,
    /// Id of the persisted conversation message created by this prompt, when
    /// the host stores conversations; rewinding deletes it and everything
    /// after it. Only host applications (the desktop backend) read this.
    #[allow(dead_code)]
    conversation_marker: Option<i64>,
    changes: Vec<FileChange>,
}

impl Checkpoint {
    #[allow(dead_code)]
    #[must_use]
    pub fn conversation_marker(&self) -> Option<i64> {
        self.conversation_marker
    }

    /// A checkpoint with no tracked file writes, used for turns that were
    /// stored before checkpoint history was persisted: rewinding it still
    /// truncates the conversation.
    #[allow(dead_code)]
    #[must_use]
    pub fn conversation_only(
        prompt: &str,
        prompt_before: Option<String>,
        response_before: String,
        conversation_marker: Option<i64>,
    ) -> Self {
        Self {
            prompt: prompt.to_owned(),
            prompt_before,
            response_before,
            conversation_marker,
            changes: Vec::new(),
        }
    }
}

/// Ordered checkpoint history backing the rewind menu.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct RewindLog {
    checkpoints: Vec<Checkpoint>,
}

impl RewindLog {
    pub fn is_empty(&self) -> bool {
        self.checkpoints.is_empty()
    }

    pub fn len(&self) -> usize {
        self.checkpoints.len()
    }

    /// Records the conversation state from before `prompt` as a new
    /// checkpoint; the oldest checkpoint is dropped at the cap.
    pub fn push_checkpoint(
        &mut self,
        prompt: &str,
        prompt_before: Option<String>,
        response_before: String,
    ) {
        self.push_checkpoint_marked(prompt, prompt_before, response_before, None);
    }

    /// Same as [`Self::push_checkpoint`], additionally recording the stored
    /// conversation message id that a conversation rewind must delete from.
    pub fn push_checkpoint_marked(
        &mut self,
        prompt: &str,
        prompt_before: Option<String>,
        response_before: String,
        conversation_marker: Option<i64>,
    ) {
        if self.checkpoints.len() >= MAX_CHECKPOINTS {
            self.checkpoints.remove(0);
        }
        self.checkpoints.push(Checkpoint {
            prompt: prompt.to_owned(),
            prompt_before,
            response_before,
            conversation_marker,
            changes: Vec::new(),
        });
    }

    /// Attaches a file write to the newest checkpoint (a no-op before the
    /// first prompt). A later write to the same file only moves its `after`.
    pub fn record_write(&mut self, path: &Path, before: &str, after: &str) {
        let Some(checkpoint) = self.checkpoints.last_mut() else {
            return;
        };
        if let Some(change) = checkpoint
            .changes
            .iter_mut()
            .find(|change| change.path.as_path() == path)
        {
            after.clone_into(&mut change.after);
        } else {
            checkpoint.changes.push(FileChange {
                path: path.to_path_buf(),
                before: before.to_owned(),
                after: after.to_owned(),
            });
        }
    }

    pub fn checkpoint(&self, index: usize) -> &Checkpoint {
        &self.checkpoints[index]
    }

    /// Consumes the log, yielding its checkpoints in order (oldest first).
    #[allow(dead_code)]
    #[must_use]
    pub fn into_checkpoints(self) -> Vec<Checkpoint> {
        self.checkpoints
    }

    /// Builds a log from checkpoints in order, keeping only the newest
    /// [`MAX_CHECKPOINTS`] entries.
    #[allow(dead_code)]
    #[must_use]
    pub fn from_checkpoints(checkpoints: Vec<Checkpoint>) -> Self {
        let skip = checkpoints.len().saturating_sub(MAX_CHECKPOINTS);
        Self {
            checkpoints: checkpoints.into_iter().skip(skip).collect(),
        }
    }

    /// Drops `index` and everything after it: restoring to a checkpoint
    /// invalidates the history that followed it.
    pub fn truncate(&mut self, index: usize) {
        self.checkpoints.truncate(index);
    }

    /// Drops checkpoints for prompts stored at or after `marker`. Regenerating
    /// an answer deletes that turn and every later message, so their rewind
    /// entries no longer point at an existing conversation. Only host
    /// applications (the desktop backend) regenerate answers.
    #[allow(dead_code)]
    pub fn discard_from_marker(&mut self, marker: i64) {
        self.checkpoints
            .retain(|checkpoint| checkpoint.conversation_marker.is_none_or(|id| id < marker));
    }

    /// Per-path change records from `index` to the newest checkpoint, in
    /// first-touched order.
    fn chains_from(&self, index: usize) -> Vec<(PathBuf, Vec<&FileChange>)> {
        let mut chains: Vec<(PathBuf, Vec<&FileChange>)> = Vec::new();
        for checkpoint in self.checkpoints.iter().skip(index) {
            for change in &checkpoint.changes {
                match chains.iter_mut().find(|(path, _)| *path == change.path) {
                    Some((_, chain)) => chain.push(change),
                    None => chains.push((change.path.clone(), vec![change])),
                }
            }
        }
        chains
    }

    /// Target content per affected path when rewinding to `index`: each file
    /// gets the content read just before the TUI first saved it in that
    /// window. Sorted by path for deterministic restore order.
    pub fn restore_targets(&self, index: usize) -> Vec<(PathBuf, String)> {
        let mut targets: Vec<(PathBuf, String)> = self
            .chains_from(index)
            .into_iter()
            .map(|(path, chain)| (path, chain[0].before.clone()))
            .collect();
        targets.sort_by(|left, right| left.0.cmp(&right.0));
        targets
    }

    /// Paths that must not be rewound to `index`: the file on disk no longer
    /// matches the last tracked write, or an edit made outside the TUI was
    /// absorbed by a later tracked write (broken before/after chain).
    pub fn conflicts(
        &self,
        index: usize,
        current: &dyn Fn(&Path) -> Option<String>,
    ) -> Vec<PathBuf> {
        let mut conflicted = Vec::new();
        for (path, chain) in self.chains_from(index) {
            let Some(latest) = chain.last() else {
                continue;
            };
            let chain_intact = chain.windows(2).all(|pair| pair[1].before == pair[0].after);
            let on_disk = current(&path);
            if !chain_intact || on_disk.as_deref() != Some(latest.after.as_str()) {
                conflicted.push(path);
            }
        }
        conflicted
    }
}

/// Added/removed line counts between a restore target and the current file
/// content (a crude multiset diff, for the menu's `+a -d` display only).
pub fn line_stats(before: &str, after: Option<&str>) -> (usize, usize) {
    let mut counts: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    let mut before_total = 0;
    for line in before.lines() {
        *counts.entry(line).or_insert(0) += 1;
        before_total += 1;
    }
    let after_lines: Vec<&str> = after.unwrap_or("").lines().collect();
    let mut common = 0;
    for line in &after_lines {
        if let Some(count) = counts.get_mut(*line)
            && *count > 0
        {
            *count -= 1;
            common += 1;
        }
    }
    (after_lines.len() - common, before_total - common)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_write_tracks_and_updates_after() {
        let mut log = RewindLog::default();
        log.record_write(Path::new("a.txt"), "old", "new");
        assert!(
            log.is_empty(),
            "writes before the first prompt are untracked"
        );
        log.push_checkpoint("prompt", None, String::new());
        log.record_write(Path::new("a.txt"), "v1", "v2");
        log.record_write(Path::new("a.txt"), "v1", "v3");
        log.push_checkpoint("prompt 2", Some("prompt".into()), String::new());
        log.record_write(Path::new("b.txt"), "", "b1");
        let checkpoint = log.checkpoint(0);
        assert_eq!(
            checkpoint.changes.len(),
            1,
            "same file merges into one change"
        );
        assert_eq!(checkpoint.changes[0].after, "v3");
        assert_eq!(checkpoint.changes[0].before, "v1");
    }

    #[test]
    fn restore_targets_undo_the_whole_window() {
        let mut log = RewindLog::default();
        log.push_checkpoint("first", None, String::new());
        log.record_write(Path::new("a.txt"), "a1", "a2");
        log.push_checkpoint("second", Some("first".into()), String::new());
        log.record_write(Path::new("a.txt"), "a2", "a3");
        log.record_write(Path::new("b.txt"), "b1", "b2");
        assert_eq!(
            log.restore_targets(0),
            vec![
                (PathBuf::from("a.txt"), "a1".to_owned()),
                (PathBuf::from("b.txt"), "b1".to_owned()),
            ]
        );
        // Restoring to the second checkpoint undoes both writes made inside
        // its window (a.txt again, plus b.txt).
        assert_eq!(
            log.restore_targets(1),
            vec![
                (PathBuf::from("a.txt"), "a2".to_owned()),
                (PathBuf::from("b.txt"), "b1".to_owned()),
            ]
        );
        assert_eq!(
            log.restore_targets(2),
            vec![],
            "current position has no targets"
        );
    }

    #[test]
    fn conflicts_detect_disk_drift_and_broken_chains() {
        let mut log = RewindLog::default();
        log.push_checkpoint("first", None, String::new());
        log.record_write(Path::new("a.txt"), "a1", "a2");
        log.push_checkpoint("second", Some("first".into()), String::new());
        log.record_write(Path::new("a.txt"), "a2", "a3");
        // Explicit `&Path` annotations keep the closures higher-ranked so
        // they coerce to `&dyn Fn(&Path) -> Option<String>`.
        let disk = |content: &'static str| move |_: &Path| Some(content.to_owned());
        assert!(log.conflicts(0, &disk("a3")).is_empty());
        assert_eq!(
            log.conflicts(0, &disk("external")),
            vec![PathBuf::from("a.txt")]
        );
        // An external edit absorbed inside the same checkpoint window becomes
        // part of that window: targets stay real historical states, so only
        // disk drift conflicts. Across checkpoints the broken before/after
        // chain is detected instead.
        log.record_write(Path::new("a.txt"), "external", "a4");
        assert!(log.conflicts(1, &disk("a4")).is_empty());
        assert_eq!(
            log.conflicts(1, &disk("changed again")),
            vec![PathBuf::from("a.txt")]
        );
        log.push_checkpoint("third", Some("second".into()), String::new());
        log.record_write(Path::new("a.txt"), "changed again", "a5");
        assert_eq!(log.conflicts(0, &disk("a5")), vec![PathBuf::from("a.txt")]);
        assert!(log.conflicts(2, &disk("a5")).is_empty());
        // A missing file is a conflict too.
        let missing = |_: &Path| None::<String>;
        assert_eq!(log.conflicts(2, &missing), vec![PathBuf::from("a.txt")]);
    }

    #[test]
    fn checkpoint_records_conversation_marker() {
        let mut log = RewindLog::default();
        log.push_checkpoint("plain", None, String::new());
        log.push_checkpoint_marked("stored", None, String::new(), Some(42));
        assert_eq!(log.checkpoint(0).conversation_marker(), None);
        assert_eq!(log.checkpoint(1).conversation_marker(), Some(42));
    }

    #[test]
    fn rewind_log_roundtrips_through_json() {
        let mut log = RewindLog::default();
        log.push_checkpoint_marked("stored", Some("prior".into()), "reply".into(), Some(42));
        log.record_write(Path::new("src/a.rs"), "old", "new");
        let encoded = serde_json::to_string(&log).expect("serialize");
        let restored: RewindLog = serde_json::from_str(&encoded).expect("deserialize");
        assert_eq!(restored.len(), 1);
        assert_eq!(restored.checkpoint(0).prompt, "stored");
        assert_eq!(
            restored.checkpoint(0).prompt_before.as_deref(),
            Some("prior")
        );
        assert_eq!(restored.checkpoint(0).response_before, "reply");
        assert_eq!(restored.checkpoint(0).conversation_marker(), Some(42));
        assert_eq!(
            restored.restore_targets(0),
            vec![(PathBuf::from("src/a.rs"), "old".to_owned())]
        );
    }

    #[test]
    fn from_checkpoints_keeps_the_newest_entries() {
        let checkpoints = (0..(MAX_CHECKPOINTS + 3))
            .map(|index| {
                Checkpoint::conversation_only(
                    &format!("p{index}"),
                    None,
                    String::new(),
                    Some(i64::try_from(index).expect("test index fits in i64")),
                )
            })
            .collect();
        let log = RewindLog::from_checkpoints(checkpoints);
        assert_eq!(log.len(), MAX_CHECKPOINTS);
        assert_eq!(log.checkpoint(0).prompt, "p3");
        assert_eq!(
            log.checkpoint(MAX_CHECKPOINTS - 1).prompt,
            format!("p{}", MAX_CHECKPOINTS + 2)
        );
    }

    #[test]
    fn checkpoint_cap_drops_the_oldest() {
        let mut log = RewindLog::default();
        for index in 0..(MAX_CHECKPOINTS + 5) {
            log.push_checkpoint(&format!("p{index}"), None, String::new());
        }
        assert_eq!(log.len(), MAX_CHECKPOINTS);
        assert_eq!(
            log.checkpoint(0).prompt,
            "p5",
            "oldest checkpoints were dropped"
        );
    }

    #[test]
    fn truncate_invalidates_following_checkpoints() {
        let mut log = RewindLog::default();
        log.push_checkpoint("a", None, String::new());
        log.push_checkpoint("b", Some("a".into()), String::new());
        log.truncate(1);
        assert_eq!(log.len(), 1);
        assert_eq!(log.checkpoint(0).prompt, "a");
    }

    #[test]
    fn discarding_from_a_marker_keeps_earlier_prompts() {
        let mut log = RewindLog::default();
        log.push_checkpoint_marked("a", None, String::new(), Some(1));
        log.push_checkpoint_marked("b", Some("a".into()), String::new(), Some(5));
        log.push_checkpoint_marked("c", Some("b".into()), String::new(), Some(9));
        log.discard_from_marker(5);
        assert_eq!(log.len(), 1);
        assert_eq!(log.checkpoint(0).prompt, "a");
    }

    #[test]
    fn line_stats_counts_multiset_difference() {
        assert_eq!(line_stats("a\nb\nc", Some("b\nc\nd\nd")), (2, 1));
        assert_eq!(line_stats("", Some("x")), (1, 0));
        assert_eq!(line_stats("gone", None), (0, 1));
        assert_eq!(line_stats("same\nsame", Some("same")), (0, 1));
    }
}
