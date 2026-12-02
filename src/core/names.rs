//! Session names: the title set with /rename, the title Claude Code generates, the project folder
//! and the Git branch. They come from transcripts, which can contain text from anywhere, so every
//! name is cleaned before it is stored.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::core::config::SessionNames;

pub const MAX_NAME_CHARS: usize = 32;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Names {
    pub title: Option<String>,
    pub ai_title: Option<String>,
    pub project: Option<String>,
    pub branch: Option<String>,
}

impl Names {
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }

    /// The name Discord may show for a session with the given setting.
    pub fn display(&self, mode: SessionNames) -> Option<String> {
        let name = match mode {
            SessionNames::Off => None,
            SessionNames::Title => self.title.clone(),
            SessionNames::TitleProject => self.title.clone().or_else(|| self.project.clone()),
            SessionNames::All => {
                let base = self
                    .title
                    .clone()
                    .or_else(|| self.ai_title.clone())
                    .or_else(|| self.project.clone());
                match (base, &self.branch) {
                    (Some(base), Some(branch)) => Some(format!("{base} ({branch})")),
                    (base, _) => base,
                }
            }
        };
        name.filter(|n| n.chars().count() >= 2)
    }
}

/// Unicode format characters (category Cf): bidi controls, zero-width characters and tags.
fn is_format_char(c: char) -> bool {
    matches!(
        c as u32,
        0x00AD
            | 0x0600..=0x0605
            | 0x061C
            | 0x06DD
            | 0x070F
            | 0x0890..=0x0891
            | 0x08E2
            | 0x180E
            | 0x200B..=0x200F
            | 0x202A..=0x202E
            | 0x2060..=0x2064
            | 0x2066..=0x206F
            | 0xFEFF
            | 0xFFF9..=0xFFFB
            | 0x110BD
            | 0x110CD
            | 0x13430..=0x1343F
            | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A
            | 0xE0001
            | 0xE0020..=0xE007F
    )
}

/// Characters that render as nothing although they are not format characters: Hangul fillers and
/// variation selectors.
fn is_invisible(c: char) -> bool {
    matches!(
        c as u32,
        0x115F | 0x1160 | 0x3164 | 0xFFA0 | 0x180B..=0x180D | 0x180F | 0xFE00..=0xFE0F | 0xE0100..=0xE01EF
    )
}

/// Removes control, format and invisible characters, collapses whitespace and cuts at a
/// character boundary.
pub fn clean(text: &str) -> Option<String> {
    let visible: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .filter(|c| !is_format_char(*c) && !is_invisible(*c))
        .collect();
    let joined = visible.split_whitespace().collect::<Vec<_>>().join(" ");
    if joined.is_empty() {
        return None;
    }
    if joined.chars().count() <= MAX_NAME_CHARS {
        return Some(joined);
    }
    let cut: String = joined.chars().take(MAX_NAME_CHARS - 1).collect();
    Some(format!("{}…", cut.trim_end()))
}

/// The last folder of the working directory, but never the home folder (that is the user name)
/// or the root.
pub fn project_name(cwd: &str, home: Option<&Path>) -> Option<String> {
    let path = Path::new(cwd.trim_end_matches(['/', '\\']));
    if cwd.trim_end_matches(['/', '\\']).is_empty() || home.is_some_and(|h| same_path(h, path)) {
        return None;
    }
    let last = cwd.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next()?;
    if last.is_empty() || last.ends_with(':') {
        return None;
    }
    clean(last)
}

#[cfg(windows)]
fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

#[cfg(not(windows))]
fn same_path(a: &Path, b: &Path) -> bool {
    a == b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_control_and_format_characters_and_cuts_on_chars() {
        assert_eq!(clean("  fix\tthe\nbug  ").as_deref(), Some("fix the bug"));
        assert_eq!(clean("a\u{202E}b\u{200B}c\u{0007}").as_deref(), Some("abc"));
        assert_eq!(clean("\u{200B}\u{FEFF} ").as_deref(), None);
        assert_eq!(clean("a \u{200B} b").as_deref(), Some("a b"));
        assert_eq!(clean("\u{3164}\u{115F}\u{FE0F}").as_deref(), None);
        let long = "ä".repeat(40);
        let cut = clean(&long).unwrap();
        assert_eq!(cut.chars().count(), MAX_NAME_CHARS);
        assert!(cut.ends_with('…'));
    }

    #[test]
    fn project_name_skips_home_and_root() {
        let home = Path::new("/home/jo");
        assert_eq!(
            project_name("/home/jo/src/api", Some(home)).as_deref(),
            Some("api")
        );
        assert_eq!(
            project_name("/home/jo/src/api/", Some(home)).as_deref(),
            Some("api")
        );
        assert_eq!(project_name("/home/jo", Some(home)), None);
        assert_eq!(project_name("/home/jo/", Some(home)), None);
        assert_eq!(project_name("/", Some(home)), None);
        assert_eq!(
            project_name(r"C:\Users\jo\work\web", None).as_deref(),
            Some("web")
        );
        assert_eq!(project_name(r"C:\", None), None);
    }

    #[test]
    fn display_follows_the_setting() {
        let names = Names {
            title: None,
            ai_title: Some("Fix login".into()),
            project: Some("api".into()),
            branch: Some("main".into()),
        };
        assert_eq!(names.display(SessionNames::Off), None);
        assert_eq!(names.display(SessionNames::Title), None);
        assert_eq!(names.display(SessionNames::TitleProject).as_deref(), Some("api"));
        assert_eq!(
            names.display(SessionNames::All).as_deref(),
            Some("Fix login (main)")
        );
        let titled = Names {
            title: Some("Release".into()),
            ..names
        };
        assert_eq!(titled.display(SessionNames::Title).as_deref(), Some("Release"));
        assert_eq!(
            titled.display(SessionNames::TitleProject).as_deref(),
            Some("Release")
        );
    }
}
