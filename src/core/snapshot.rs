use serde::{Deserialize, Serialize};

use crate::core::activity::Activity;
use crate::core::event::RateLimit;
use crate::core::names::Names;
use crate::core::usage::Usage;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub version: String,
    pub activity: Option<Activity>,
    pub active_since: Option<u64>,
    pub session_count: usize,
    pub working_count: usize,
    pub sessions: Vec<SessionView>,
    pub tokens_today: TokensView,
    pub model: Option<String>,
    pub limits: Option<LimitsView>,
    pub warnings: Vec<Warning>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionView {
    pub id: String,
    pub activity: Activity,
    pub started_at: u64,
    pub last_activity: u64,
    pub subagents: usize,
    pub model: Option<String>,
    /// Shown locally only; removed before the snapshot reaches external plugins.
    #[serde(default, skip_serializing_if = "Names::is_empty")]
    pub names: Names,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokensView {
    #[serde(flatten)]
    pub usage: Usage,
    pub total: u64,
}

impl From<Usage> for TokensView {
    fn from(usage: Usage) -> Self {
        Self {
            usage,
            total: usage.total(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LimitsView {
    pub updated_at: u64,
    pub context_used_percentage: Option<f64>,
    pub cost_usd: Option<f64>,
    pub five_hour: Option<RateLimit>,
    pub seven_day: Option<RateLimit>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Warning {
    pub code: String,
    pub message: String,
}

pub fn short_session_id(id: &str) -> String {
    id.chars().take(8).collect()
}

pub fn pretty_model(id: &str) -> String {
    let trimmed = id.strip_prefix("claude-").unwrap_or(id);
    let parts: Vec<&str> = trimmed
        .split('-')
        .filter(|p| !(p.len() == 8 && p.chars().all(|c| c.is_ascii_digit())))
        .collect();
    let Some((family, version)) = parts.split_first() else {
        return id.to_string();
    };
    if family.is_empty() || !family.chars().all(|c| c.is_ascii_alphabetic()) {
        return id.to_string();
    }
    let mut name = family[..1].to_ascii_uppercase() + &family[1..];
    if !version.is_empty() {
        name.push(' ');
        name.push_str(&version.join("."));
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prettifies_model_ids() {
        assert_eq!(pretty_model("claude-opus-5-5"), "Opus 5.5");
        assert_eq!(pretty_model("claude-sonnet-4-5-20250929"), "Sonnet 4.5");
        assert_eq!(pretty_model("claude-fable-5-2"), "Fable 5.2");
        assert_eq!(pretty_model("gpt-x"), "Gpt x");
        assert_eq!(pretty_model("<synthetic>"), "<synthetic>");
    }
}
