use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use std::borrow::Cow;

use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::value::RawValue;

use crate::core::usage::Usage;

const INTERRUPT_MARKER: &str = "[Request interrupted by user";
pub const MAX_LINE: usize = 4 * 1024 * 1024;
const READ_CHUNK: usize = 256 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    Assistant {
        key: String,
        ts: u64,
        model: Option<String>,
        usage: Option<Usage>,
        /// Kept in memory only; the watcher turns it into a folder name.
        cwd: Option<String>,
        branch: Option<String>,
    },
    /// `/rename` (`custom: true`) or the title Claude Code generates (`custom: false`).
    Title {
        custom: bool,
        text: String,
    },
    Interrupt {
        ts: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscriptId {
    pub session_id: String,
    pub subagent: bool,
}

pub fn identify(projects_dir: &Path, path: &Path) -> Option<TranscriptId> {
    if path.extension()? != "jsonl" {
        return None;
    }
    let relative = path.strip_prefix(projects_dir).ok()?;
    let parts: Vec<&str> = relative
        .components()
        .map(|c| c.as_os_str().to_str())
        .collect::<Option<_>>()?;
    match parts.as_slice() {
        [_slug, file] => Some(TranscriptId {
            session_id: file.strip_suffix(".jsonl")?.to_string(),
            subagent: false,
        }),
        [_slug, session, "subagents", _file] => Some(TranscriptId {
            session_id: session.to_string(),
            subagent: true,
        }),
        _ => None,
    }
}

pub fn validate_transcript_path(projects_dir: &Path, raw: &str) -> Option<PathBuf> {
    let candidate = Path::new(raw);
    if !candidate.is_absolute() {
        return None;
    }
    let projects = projects_dir.canonicalize().ok()?;
    let resolved = candidate.canonicalize().ok()?;
    if !resolved.starts_with(&projects) || !resolved.is_file() {
        return None;
    }
    identify(&projects, &resolved)?;
    Some(resolved)
}

#[derive(Deserialize)]
struct Line<'a> {
    #[serde(rename = "type", borrow)]
    kind: Option<Cow<'a, str>>,
    #[serde(borrow)]
    timestamp: Option<Cow<'a, str>>,
    #[serde(rename = "requestId", borrow)]
    request_id: Option<Cow<'a, str>>,
    #[serde(borrow)]
    message: Option<Message<'a>>,
    #[serde(borrow)]
    cwd: Option<Cow<'a, str>>,
    #[serde(rename = "gitBranch", borrow)]
    git_branch: Option<Cow<'a, str>>,
    #[serde(rename = "customTitle", borrow)]
    custom_title: Option<Cow<'a, str>>,
    #[serde(rename = "aiTitle", borrow)]
    ai_title: Option<Cow<'a, str>>,
}

#[derive(Deserialize)]
struct Message<'a> {
    #[serde(borrow)]
    id: Option<Cow<'a, str>>,
    #[serde(borrow)]
    model: Option<Cow<'a, str>>,
    usage: Option<RawUsage>,
    #[serde(borrow)]
    content: Option<&'a RawValue>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Content<'a> {
    Text(#[serde(borrow)] Cow<'a, str>),
    Items(#[serde(borrow)] Vec<Item<'a>>),
    Other(IgnoredAny),
}

#[derive(Deserialize)]
struct Item<'a> {
    #[serde(borrow)]
    text: Option<Cow<'a, str>>,
}

#[derive(Deserialize, Default)]
struct RawUsage {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
    #[serde(default)]
    cache_creation_input_tokens: u64,
    #[serde(default)]
    cache_read_input_tokens: u64,
}

pub fn parse_line(line: &str) -> Option<Entry> {
    let is_assistant = line.contains("\"assistant\"");
    let is_interrupt = line.contains(INTERRUPT_MARKER);
    let is_title = line.contains("\"custom-title\"") || line.contains("\"ai-title\"");
    if !is_assistant && !is_interrupt && !is_title {
        return None;
    }
    let parsed: Line = serde_json::from_str(line).ok()?;
    match parsed.kind.as_deref() {
        Some("custom-title") => {
            return Some(Entry::Title {
                custom: true,
                text: parsed.custom_title?.into_owned(),
            });
        }
        Some("ai-title") => {
            return Some(Entry::Title {
                custom: false,
                text: parsed.ai_title?.into_owned(),
            });
        }
        _ => {}
    }
    let ts = parsed
        .timestamp
        .as_deref()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.timestamp_millis().max(0) as u64)?;
    let message = parsed.message?;
    match parsed.kind.as_deref()? {
        "assistant" => {
            let id = message.id?;
            Some(Entry::Assistant {
                key: format!("{id}:{}", parsed.request_id.as_deref().unwrap_or("")),
                ts,
                model: message.model.filter(|m| !m.starts_with('<')).map(Cow::into_owned),
                usage: message.usage.map(|u| Usage {
                    input: u.input_tokens,
                    output: u.output_tokens,
                    cache_creation: u.cache_creation_input_tokens,
                    cache_read: u.cache_read_input_tokens,
                }),
                cwd: parsed.cwd.map(Cow::into_owned),
                branch: parsed.git_branch.filter(|b| !b.is_empty()).map(Cow::into_owned),
            })
        }
        "user" if is_interrupt && starts_with_marker(message.content) => Some(Entry::Interrupt { ts }),
        _ => None,
    }
}

fn starts_with_marker(content: Option<&RawValue>) -> bool {
    let starts = |s: &str| s.trim_start().starts_with(INTERRUPT_MARKER);
    match content.and_then(|raw| serde_json::from_str::<Content>(raw.get()).ok()) {
        Some(Content::Text(s)) => starts(&s),
        Some(Content::Items(items)) => items.iter().any(|i| i.text.as_deref().is_some_and(starts)),
        _ => false,
    }
}

#[derive(Debug, Default)]
struct FileState {
    offset: u64,
}

#[derive(Debug, Default)]
pub struct TranscriptReader {
    files: HashMap<PathBuf, FileState>,
}

impl TranscriptReader {
    pub fn read_new(&mut self, path: &Path) -> std::io::Result<Vec<Entry>> {
        let mut file = File::open(path)?;
        let len = file.metadata()?.len();
        let state = self.files.entry(path.to_path_buf()).or_default();
        if len < state.offset {
            state.offset = 0;
        }
        if len == state.offset {
            return Ok(Vec::new());
        }
        file.seek(SeekFrom::Start(state.offset))?;
        let mut reader = BufReader::with_capacity(READ_CHUNK, file);
        let mut entries = Vec::new();
        let mut line = Vec::new();
        loop {
            line.clear();
            let (complete, consumed) = read_bounded_line(&mut reader, &mut line)?;
            if !complete {
                break;
            }
            state.offset += consumed;
            if line.len() <= MAX_LINE
                && let Ok(text) = std::str::from_utf8(&line)
                && let Some(entry) = parse_line(text)
            {
                entries.push(entry);
            }
        }
        Ok(entries)
    }

    pub fn forget(&mut self, path: &Path) {
        self.files.remove(path);
    }

    pub fn tracked(&self) -> usize {
        self.files.len()
    }
}

fn read_bounded_line<R: BufRead>(reader: &mut R, line: &mut Vec<u8>) -> std::io::Result<(bool, u64)> {
    let mut consumed = 0u64;
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return Ok((false, consumed));
        }
        let (chunk, done) = match available.iter().position(|b| *b == b'\n') {
            Some(pos) => (&available[..pos], Some(pos + 1)),
            None => (available, None),
        };
        if line.len() <= MAX_LINE {
            line.extend_from_slice(&chunk[..chunk.len().min(MAX_LINE + 1 - line.len())]);
        }
        let used = done.unwrap_or(available.len());
        reader.consume(used);
        consumed += used as u64;
        if done.is_some() {
            return Ok((true, consumed));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn assistant(id: &str, req: &str, ts: &str, output: u64) -> String {
        format!(
            r#"{{"type":"assistant","requestId":"{req}","timestamp":"{ts}","message":{{"id":"{id}","model":"claude-opus-5-5","usage":{{"input_tokens":2,"output_tokens":{output},"cache_creation_input_tokens":10,"cache_read_input_tokens":100}}}}}}"#
        )
    }

    #[test]
    fn parses_assistant_usage_and_interrupts() {
        let line = assistant("msg_1", "req_1", "2026-12-02T10:00:00.000Z", 5);
        let Some(Entry::Assistant {
            key, usage, model, ..
        }) = parse_line(&line)
        else {
            panic!("not parsed");
        };
        assert_eq!(key, "msg_1:req_1");
        assert_eq!(model.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(usage.unwrap().total(), 117);

        let interrupt = r#"{"type":"user","timestamp":"2026-12-02T10:00:01Z","message":{"role":"user","content":[{"type":"text","text":"[Request interrupted by user for tool use]"}]}}"#;
        assert!(matches!(parse_line(interrupt), Some(Entry::Interrupt { .. })));
        let quoted = r#"{"type":"user","timestamp":"2026-12-02T10:00:01Z","message":{"content":"why does [Request interrupted by user] appear?"}}"#;
        assert_eq!(parse_line(quoted), None);
        assert_eq!(parse_line("not json \"assistant\""), None);
        assert_eq!(parse_line(r#"{"type":"user","message":{"content":"hi"}}"#), None);
    }

    #[test]
    fn parses_titles_folder_and_branch() {
        let custom = r#"{"type":"custom-title","customTitle":"Release prep","sessionId":"s"}"#;
        assert_eq!(
            parse_line(custom),
            Some(Entry::Title {
                custom: true,
                text: "Release prep".into()
            })
        );
        let ai = r#"{"type":"ai-title","aiTitle":"Fix login bug","sessionId":"s"}"#;
        assert_eq!(
            parse_line(ai),
            Some(Entry::Title {
                custom: false,
                text: "Fix login bug".into()
            })
        );
        assert_eq!(parse_line(r#"{"type":"custom-title"}"#), None);
        let line = r#"{"type":"assistant","timestamp":"2026-12-02T10:00:00Z","cwd":"/home/u/src/api","gitBranch":"main","message":{"id":"m"}}"#;
        let Some(Entry::Assistant { cwd, branch, .. }) = parse_line(line) else {
            panic!("not parsed");
        };
        assert_eq!(cwd.as_deref(), Some("/home/u/src/api"));
        assert_eq!(branch.as_deref(), Some("main"));
        let user = r#"{"type":"user","message":{"content":"set type to \"custom-title\" please"}}"#;
        assert_eq!(parse_line(user), None);
    }

    #[test]
    fn identifies_main_and_subagent_transcripts() {
        let root = Path::new("/c/projects");
        assert_eq!(
            identify(root, Path::new("/c/projects/slug/abc.jsonl")),
            Some(TranscriptId {
                session_id: "abc".into(),
                subagent: false
            })
        );
        assert_eq!(
            identify(root, Path::new("/c/projects/slug/abc/subagents/agent-1.jsonl")),
            Some(TranscriptId {
                session_id: "abc".into(),
                subagent: true
            })
        );
        assert_eq!(identify(root, Path::new("/c/projects/slug/abc.json")), None);
        assert_eq!(identify(root, Path::new("/c/other/slug/abc.jsonl")), None);
    }

    #[test]
    fn reads_incrementally_skips_partial_lines_and_handles_truncation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.jsonl");
        let mut file = File::create(&path).unwrap();
        writeln!(file, "{}", assistant("m1", "r1", "2026-12-02T10:00:00Z", 1)).unwrap();
        writeln!(file, "garbage line").unwrap();
        write!(file, "{}", assistant("m2", "r2", "2026-12-02T10:00:00Z", 2)).unwrap();
        file.flush().unwrap();

        let mut reader = TranscriptReader::default();
        assert_eq!(reader.read_new(&path).unwrap().len(), 1);
        writeln!(file).unwrap();
        assert_eq!(reader.read_new(&path).unwrap().len(), 1);
        assert!(reader.read_new(&path).unwrap().is_empty());

        std::fs::write(
            &path,
            format!("{}\n", assistant("m3", "r3", "2026-12-02T10:00:00Z", 3)),
        )
        .unwrap();
        let entries = reader.read_new(&path).unwrap();
        assert!(matches!(&entries[..], [Entry::Assistant { key, .. }] if key == "m3:r3"));
    }

    #[test]
    fn skips_oversized_lines_without_losing_the_following_ones() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.jsonl");
        let mut file = File::create(&path).unwrap();
        let huge = format!(
            r#"{{"type":"assistant","pad":"{}"}}"#,
            "x".repeat(MAX_LINE + READ_CHUNK)
        );
        writeln!(file, "{huge}").unwrap();
        writeln!(file, "{}", assistant("m1", "r1", "2026-12-02T10:00:00Z", 1)).unwrap();
        write!(
            file,
            "{}",
            &assistant("m2", "r2", "2026-12-02T10:00:00Z", 2)[..40]
        )
        .unwrap();
        file.flush().unwrap();
        let mut reader = TranscriptReader::default();
        let entries = reader.read_new(&path).unwrap();
        assert!(matches!(&entries[..], [Entry::Assistant { key, .. }] if key == "m1:r1"));
        let offset = reader.files[&path].offset;
        assert_eq!(offset, std::fs::metadata(&path).unwrap().len() - 40);
    }

    #[test]
    fn large_tool_output_lines_are_parsed_without_keeping_content() {
        let content = "y".repeat(2 * 1024 * 1024);
        let line = format!(
            r#"{{"type":"assistant","requestId":"r","timestamp":"2026-12-02T10:00:00Z","message":{{"id":"m","content":[{{"type":"tool_use","input":{{"content":"{content}"}}}}],"usage":{{"output_tokens":7}}}}}}"#
        );
        let Some(Entry::Assistant { usage, .. }) = parse_line(&line) else {
            panic!("not parsed")
        };
        assert_eq!(usage.unwrap().output, 7);
    }

    #[test]
    fn validates_transcript_paths() {
        let dir = tempfile::tempdir().unwrap();
        let projects = dir.path().join("projects");
        std::fs::create_dir_all(projects.join("slug")).unwrap();
        let good = projects.join("slug/abc.jsonl");
        std::fs::write(&good, "").unwrap();
        let outside = dir.path().join("secret.jsonl");
        std::fs::write(&outside, "").unwrap();
        std::fs::write(projects.join("slug/notes.txt"), "").unwrap();

        assert!(validate_transcript_path(&projects, good.to_str().unwrap()).is_some());
        assert!(validate_transcript_path(&projects, outside.to_str().unwrap()).is_none());
        let dotted = projects.join("slug/../../secret.jsonl");
        assert!(validate_transcript_path(&projects, dotted.to_str().unwrap()).is_none());
        let txt = projects.join("slug/notes.txt");
        assert!(validate_transcript_path(&projects, txt.to_str().unwrap()).is_none());
        assert!(validate_transcript_path(&projects, "relative/abc.jsonl").is_none());
        #[cfg(unix)]
        {
            let link = projects.join("slug/link.jsonl");
            std::os::unix::fs::symlink(&outside, &link).unwrap();
            assert!(validate_transcript_path(&projects, link.to_str().unwrap()).is_none());
        }
    }
}
