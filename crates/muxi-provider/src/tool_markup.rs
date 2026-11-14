//! Removes tool-call markup that some models and gateways emit as plain text.
//!
//! Muxi does not execute tool calls. DeepSeek-family models reached through an
//! Anthropic-compatible gateway occasionally print their DSML tool syntax into
//! an ordinary `text_delta` instead of returning `tool_use` blocks:
//!
//! ```text
//! <｜｜DSML｜｜ calls>
//! <｜｜DSML｜｜ invoke name="Bash">
//! …
//! </｜｜DSML｜｜ calls>
//! ```
//!
//! Passing that through would show raw markup to the user, store it in the
//! conversation and send it back to the model on the next turn. The filter
//! below removes complete blocks, tolerates markup split across stream chunks,
//! and keeps surrounding prose.

/// Tool-call markup families, longest opening first. The closing prefix is
/// the opening prefix with a `/` after the `<`.
const MARKERS: &[Marker] = &[
    Marker {
        open: "<｜｜DSML｜｜",
        close: "</｜｜DSML｜｜",
    },
    Marker {
        open: "<||DSML||",
        close: "</||DSML||",
    },
    Marker {
        open: "<｜DSML｜",
        close: "</｜DSML｜",
    },
    Marker {
        open: "<|DSML|",
        close: "</|DSML|",
    },
];

struct Marker {
    open: &'static str,
    close: &'static str,
}

/// Removes every complete tool-call block from `text`. An unterminated block
/// is dropped through the end of the input, since it is still markup rather
/// than prose the user should read.
#[must_use]
pub fn strip(text: &str) -> String {
    let mut filter = ToolMarkupFilter::new();
    let mut output = filter.push(text);
    output.push_str(&filter.finish());
    output
}

/// Streaming counterpart of [`strip`]. Feed every assistant text delta into
/// [`ToolMarkupFilter::push`] and call [`ToolMarkupFilter::finish`] when the
/// stream ends.
#[derive(Debug, Default)]
pub struct ToolMarkupFilter {
    pending: String,
}

impl ToolMarkupFilter {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a chunk and returns the text that is safe to show. Text that may
    /// be the beginning of markup stays buffered until more input arrives.
    pub fn push(&mut self, chunk: &str) -> String {
        self.pending.push_str(chunk);
        self.drain(false)
    }

    /// Returns any remaining safe text and discards incomplete markup.
    pub fn finish(&mut self) -> String {
        self.drain(true)
    }

    fn drain(&mut self, finalizing: bool) -> String {
        let mut output = String::new();
        loop {
            let Some(found) = find_marker(&self.pending) else {
                let keep = if finalizing {
                    0
                } else {
                    marker_prefix_suffix_len(&self.pending)
                };
                let split = self.pending.len().saturating_sub(keep);
                output.push_str(&self.pending[..split]);
                self.pending.drain(..split);
                return output;
            };
            output.push_str(&self.pending[..found.index]);
            if found.closing {
                if let Some(end) = close_tag_end(&self.pending, found.index, found.marker) {
                    self.pending.drain(..end);
                    continue;
                }
                if finalizing {
                    self.pending.clear();
                } else {
                    self.pending.drain(..found.index);
                }
                return output;
            }
            let after_open = found.index + found.marker.open.len();
            let (tag, tag_len) = parse_tag(&self.pending[after_open..]);
            let search_from = after_open + tag_len;
            if let Some(end) = find_close(&self.pending, search_from, found.marker, tag) {
                self.pending.drain(..end);
                continue;
            }
            if finalizing {
                self.pending.clear();
            } else {
                self.pending.drain(..found.index);
            }
            return output;
        }
    }
}

struct FoundMarker {
    index: usize,
    marker: &'static Marker,
    closing: bool,
}

/// Finds the earliest opening or stray closing marker in `text`.
fn find_marker(text: &str) -> Option<FoundMarker> {
    let mut found: Option<FoundMarker> = None;
    for marker in MARKERS {
        for (needle, closing) in [(marker.open, false), (marker.close, true)] {
            if let Some(index) = text.find(needle) {
                let better = match &found {
                    None => true,
                    Some(current) => {
                        index < current.index
                            || (index == current.index && needle.len() > current.marker.open.len())
                    }
                };
                if better {
                    found = Some(FoundMarker {
                        index,
                        marker,
                        closing,
                    });
                }
            }
        }
    }
    found
}

/// Parses the element name after a marker, skipping leading whitespace.
/// Returns the name and the byte length up to its end.
fn parse_tag(text: &str) -> (&str, usize) {
    let start = text
        .char_indices()
        .find(|(_, character)| !character.is_whitespace())
        .map_or(text.len(), |(index, _)| index);
    let end = text[start..]
        .char_indices()
        .find(|(_, character)| character.is_whitespace() || *character == '>')
        .map_or(text.len(), |(index, _)| start + index);
    (&text[start..end], end)
}

/// Finds the closing tag matching `tag` after `from` and returns the byte
/// position just past its `>`.
fn find_close(text: &str, from: usize, marker: &Marker, tag: &str) -> Option<usize> {
    let mut cursor = from;
    while let Some(relative) = text[cursor..].find(marker.close) {
        let start = cursor + relative;
        let after = start + marker.close.len();
        let (candidate, tag_len) = parse_tag(&text[after..]);
        if candidate == tag
            && let Some(end) = close_tag_end(text, start, marker)
        {
            return Some(end);
        }
        cursor = after.saturating_add(tag_len);
        if cursor <= start {
            break;
        }
    }
    None
}

/// Returns the position after the `>` of the closing tag starting at `start`.
fn close_tag_end(text: &str, start: usize, marker: &Marker) -> Option<usize> {
    let after = start + marker.close.len();
    let (_, tag_len) = parse_tag(&text[after..]);
    let tag_end = after + tag_len;
    let relative = text[tag_end..].find('>')?;
    Some(tag_end + relative + 1)
}

/// Length of the longest suffix of `text` that could still grow into a
/// marker, so it is not emitted prematurely.
fn marker_prefix_suffix_len(text: &str) -> usize {
    let mut longest = 0;
    for marker in MARKERS {
        for prefix in [marker.open, marker.close] {
            for length in (1..prefix.len()).rev() {
                if !prefix.is_char_boundary(length) {
                    continue;
                }
                if text.ends_with(&prefix[..length]) {
                    longest = longest.max(length);
                    break;
                }
            }
        }
    }
    longest
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "我先阅读项目的基础配置和说明文档，摸清整体结构。\n\n<｜｜DSML｜｜ calls>\n<｜｜DSML｜｜ invoke name=\"Bash\">\n<｜｜DSML｜｜ parameter name=\"command\" string=\"true\">cd /e/workspace/yf-service && cat pom.xml</｜｜DSML｜｜ parameter>\n</｜｜DSML｜｜ invoke>\n</｜｜DSML｜｜ calls>";

    #[test]
    fn strips_complete_dsml_blocks() {
        assert_eq!(
            strip(SAMPLE),
            "我先阅读项目的基础配置和说明文档，摸清整体结构。\n\n"
        );
    }

    #[test]
    fn keeps_prose_between_and_after_blocks() {
        let text = "before <||DSML|| calls><||DSML|| invoke name=\"Read\"></||DSML|| invoke></||DSML|| calls> middle <|DSML| calls></|DSML| calls> after";
        assert_eq!(strip(text), "before  middle  after");
    }

    #[test]
    fn plain_text_is_untouched() {
        let text = "Plain answer with <angle brackets> and a｜pipe.";
        assert_eq!(strip(text), text);
    }

    #[test]
    fn unterminated_markup_is_dropped() {
        assert_eq!(
            strip("answer\n<｜｜DSML｜｜ calls>\n<｜｜DSML｜｜ invoke"),
            "answer\n"
        );
    }

    #[test]
    fn stray_closing_tags_are_removed() {
        assert_eq!(strip("done </｜｜DSML｜｜ calls> next"), "done  next");
    }

    #[test]
    fn streaming_split_at_every_boundary_keeps_prose() {
        let text = "before <｜｜DSML｜｜ calls>\n<｜｜DSML｜｜ invoke name=\"Bash\">\n<｜｜DSML｜｜ parameter name=\"command\">ls</｜｜DSML｜｜ parameter>\n</｜｜DSML｜｜ invoke>\n</｜｜DSML｜｜ calls> after";
        let expected = "before  after";
        for split in 0..=text.len() {
            if !text.is_char_boundary(split) {
                continue;
            }
            let mut filter = ToolMarkupFilter::new();
            let mut output = filter.push(&text[..split]);
            output.push_str(&filter.push(&text[split..]));
            output.push_str(&filter.finish());
            assert_eq!(output, expected, "split at {split}");
            assert!(filter.pending.is_empty());
        }
    }

    #[test]
    fn streaming_does_not_leak_a_partial_marker() {
        let mut filter = ToolMarkupFilter::new();
        let mut output = String::new();
        for chunk in [
            "answer <",
            "｜",
            "｜DSM",
            "L｜｜ calls></｜｜DSML｜｜ calls> tail",
        ] {
            output.push_str(&filter.push(chunk));
        }
        output.push_str(&filter.finish());
        assert_eq!(output, "answer  tail");
    }
}
