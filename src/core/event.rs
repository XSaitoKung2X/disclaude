use serde::{Deserialize, Serialize};

pub const MAX_ID_LEN: usize = 128;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HookEvent {
    pub event: String,
    pub ts: u64,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_dir: Option<String>,
    pub session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transcript_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_use_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notification_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_interrupt: Option<bool>,
}

impl HookEvent {
    pub fn is_well_formed(&self) -> bool {
        let short = |s: &str| !s.is_empty() && s.len() <= MAX_ID_LEN;
        let opt_short = |s: &Option<String>| s.as_deref().is_none_or(short);
        short(&self.event)
            && short(&self.session_id)
            && self.version.len() <= 32
            && opt_short(&self.tool_name)
            && opt_short(&self.tool_use_id)
            && opt_short(&self.notification_type)
            && opt_short(&self.agent_id)
            && opt_short(&self.agent_type)
            && opt_short(&self.prompt_id)
            && self.transcript_path.as_deref().is_none_or(|p| p.len() <= 4096)
            && self.config_dir.as_deref().is_none_or(|p| p.len() <= 4096)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RateLimit {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_percentage: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatuslineEvent {
    pub ts: u64,
    pub version: String,
    pub session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_used_percentage: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub five_hour: Option<RateLimit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seven_day: Option<RateLimit>,
}

impl StatuslineEvent {
    pub fn is_well_formed(&self) -> bool {
        let reset_ok = |r: &Option<RateLimit>| {
            r.as_ref().is_none_or(|r| {
                r.resets_at.as_ref().is_none_or(|v| match v {
                    serde_json::Value::Number(_) => true,
                    serde_json::Value::String(s) => s.len() <= 64,
                    _ => false,
                })
            })
        };
        !self.session_id.is_empty()
            && self.session_id.len() <= MAX_ID_LEN
            && self.version.len() <= 32
            && self.model_id.as_deref().is_none_or(|s| s.len() <= MAX_ID_LEN)
            && self.model_name.as_deref().is_none_or(|s| s.len() <= MAX_ID_LEN)
            && reset_ok(&self.five_hour)
            && reset_ok(&self.seven_day)
    }
}
