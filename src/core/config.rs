use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::core::activity::Activity;
use crate::core::fsutil;

pub const DEFAULT_PORT: u16 = 47821;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct Config {
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    pub claude: ClaudeConfig,
    pub discord: DiscordConfig,
    pub presence: PresenceConfig,
    pub states: StatesConfig,
    pub server: ServerConfig,
    pub plugins: Vec<ExternalPluginConfig>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct ClaudeConfig {
    pub config_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct DiscordConfig {
    pub enabled: bool,
    pub client_id: Option<String>,
}

impl Default for DiscordConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            client_id: None,
        }
    }
}

/// Where `presence.animated` loads the GIFs from. `npm run render:mascot` writes them.
pub const ANIMATED_BASE: &str =
    "https://raw.githubusercontent.com/XSaitoKung2X/disclaude/main/assets/mascot/gif/";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct PresenceConfig {
    pub name: Option<String>,
    pub rotation_secs: u64,
    pub show_sessions: bool,
    pub show_tokens: bool,
    pub show_model: bool,
    pub show_rate_limits: bool,
    /// Which session names Discord may show. Names never leave the machine with `off`.
    pub session_names: SessionNames,
    /// Use the animated GIFs from the public repository instead of the uploaded images. Whether
    /// Discord animates them is up to Discord.
    pub animated: bool,
    pub labels: BTreeMap<Activity, String>,
    pub images: BTreeMap<Activity, String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum SessionNames {
    /// Discord shows no session names.
    #[default]
    #[serde(rename = "off")]
    Off,
    /// The title set with /rename.
    #[serde(rename = "title")]
    Title,
    /// The title set with /rename, otherwise the project folder name.
    #[serde(rename = "title+project")]
    TitleProject,
    /// Also the title Claude Code generates from the conversation and the Git branch.
    #[serde(rename = "all")]
    All,
}

impl Default for PresenceConfig {
    fn default() -> Self {
        Self {
            name: None,
            rotation_secs: 20,
            show_sessions: true,
            show_tokens: true,
            show_model: true,
            show_rate_limits: false,
            session_names: SessionNames::Off,
            animated: false,
            labels: BTreeMap::new(),
            images: BTreeMap::new(),
        }
    }
}

impl PresenceConfig {
    pub fn label(&self, activity: Activity) -> &str {
        self.labels
            .get(&activity)
            .map(String::as_str)
            .unwrap_or(activity.default_label())
    }

    pub fn image(&self, activity: Activity) -> String {
        let key = format!("mascot-{}", activity.key().to_ascii_lowercase());
        match self.images.get(&activity) {
            Some(image) => image.clone(),
            None if self.animated => format!("{ANIMATED_BASE}{key}.gif"),
            None => key,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct StatesConfig {
    pub tool_map: BTreeMap<String, Activity>,
    pub interrupt_grace_secs: u64,
    pub open_tool_limit_secs: u64,
    pub idle_after_secs: u64,
    pub remove_after_secs: u64,
}

impl Default for StatesConfig {
    fn default() -> Self {
        let tool_map = [
            ("Read", Activity::Reading),
            ("Grep", Activity::Reading),
            ("Glob", Activity::Reading),
            ("LS", Activity::Reading),
            ("NotebookRead", Activity::Reading),
            ("Edit", Activity::Coding),
            ("MultiEdit", Activity::Coding),
            ("Write", Activity::Coding),
            ("NotebookEdit", Activity::Coding),
            ("Bash", Activity::Running),
            ("BashOutput", Activity::Running),
            ("KillShell", Activity::Running),
            ("PowerShell", Activity::Running),
            ("WebFetch", Activity::Researching),
            ("WebSearch", Activity::Researching),
            ("Task", Activity::Delegating),
            ("Agent", Activity::Delegating),
            ("mcp__*", Activity::UsingTools),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
        Self {
            tool_map,
            interrupt_grace_secs: 90,
            open_tool_limit_secs: 600,
            idle_after_secs: 600,
            remove_after_secs: 1800,
        }
    }
}

impl StatesConfig {
    pub fn activity_for_tool(&self, tool: &str) -> Activity {
        if let Some(activity) = self.tool_map.get(tool) {
            return *activity;
        }
        self.tool_map
            .iter()
            .filter_map(|(pattern, activity)| {
                pattern
                    .strip_suffix('*')
                    .filter(|prefix| tool.starts_with(prefix))
                    .map(|prefix| (prefix.len(), *activity))
            })
            .max_by_key(|(len, _)| *len)
            .map(|(_, activity)| activity)
            .unwrap_or(Activity::Thinking)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct ServerConfig {
    pub port: u16,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self { port: DEFAULT_PORT }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExternalPluginConfig {
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub config: serde_json::Value,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EditableConfig {
    pub presence: PresenceConfig,
    pub states: StatesConfig,
}

impl EditableConfig {
    pub fn from_config(config: &Config) -> Self {
        Self {
            presence: config.presence.clone(),
            states: config.states.clone(),
        }
    }

    pub fn apply_to(self, config: &mut Config) {
        config.presence = self.presence;
        config.states = self.states;
    }
}

pub type FieldErrors = BTreeMap<String, String>;

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text).with_context(|| format!("invalid {}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
        }
    }

    pub fn parse(text: &str) -> Result<Self> {
        let config: Config = serde_json::from_str(text)?;
        let errors = config.validate();
        if let Some((field, message)) = errors.into_iter().next() {
            anyhow::bail!("{field}: {message}");
        }
        Ok(config)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let mut text = serde_json::to_string_pretty(self)?;
        text.push('\n');
        fsutil::write_private_atomic(path, text.as_bytes())
    }

    pub fn validate(&self) -> FieldErrors {
        let mut errors = FieldErrors::new();
        validate_presence(&self.presence, &mut errors);
        validate_states(&self.states, &mut errors);
        if let Some(id) = &self.discord.client_id
            && (id.is_empty() || id.len() > 32 || !id.chars().all(|c| c.is_ascii_digit()))
        {
            errors.insert(
                "discord.clientId".into(),
                "must be a numeric application ID".into(),
            );
        }
        for (i, plugin) in self.plugins.iter().enumerate() {
            if plugin.name.trim().is_empty() {
                errors.insert(format!("plugins[{i}].name"), "must not be empty".into());
            }
            if plugin.command.trim().is_empty() {
                errors.insert(format!("plugins[{i}].command"), "must not be empty".into());
            }
        }
        errors
    }

    pub fn json_schema() -> serde_json::Value {
        serde_json::to_value(schemars::schema_for!(Config)).unwrap_or_default()
    }
}

fn validate_presence(presence: &PresenceConfig, errors: &mut FieldErrors) {
    if let Some(name) = &presence.name
        && (name.chars().count() < 2 || name.chars().count() > 32)
    {
        errors.insert("presence.name".into(), "must be 2 to 32 characters".into());
    }
    if !(5..=3600).contains(&presence.rotation_secs) {
        errors.insert(
            "presence.rotationSecs".into(),
            "must be between 5 and 3600".into(),
        );
    }
    for (activity, label) in &presence.labels {
        let len = label.chars().count();
        if !(2..=64).contains(&len) {
            errors.insert(
                format!("presence.labels.{}", activity.key()),
                "must be 2 to 64 characters".into(),
            );
        }
    }
    for (activity, image) in &presence.images {
        if !is_valid_image(image) {
            errors.insert(
                format!("presence.images.{}", activity.key()),
                "must be an asset key (a-z, 0-9, - or _) or an https URL".into(),
            );
        }
    }
}

fn validate_states(states: &StatesConfig, errors: &mut FieldErrors) {
    for tool in states.tool_map.keys() {
        if tool.is_empty() || tool.len() > 128 {
            errors.insert(
                "states.toolMap".into(),
                "tool names must be 1 to 128 characters".into(),
            );
        }
    }
    if !(10..=3600).contains(&states.interrupt_grace_secs) {
        errors.insert(
            "states.interruptGraceSecs".into(),
            "must be between 10 and 3600".into(),
        );
    }
    if !(60..=86_400).contains(&states.open_tool_limit_secs) {
        errors.insert(
            "states.openToolLimitSecs".into(),
            "must be between 60 and 86400".into(),
        );
    }
    if !(60..=86_400).contains(&states.idle_after_secs) {
        errors.insert(
            "states.idleAfterSecs".into(),
            "must be between 60 and 86400".into(),
        );
    }
    if states.remove_after_secs <= states.idle_after_secs || states.remove_after_secs > 7 * 86_400 {
        errors.insert(
            "states.removeAfterSecs".into(),
            "must be greater than idleAfterSecs and at most 7 days".into(),
        );
    }
}

fn is_valid_image(value: &str) -> bool {
    if let Some(rest) = value.strip_prefix("https://") {
        return !rest.is_empty() && value.len() <= 256 && !value.chars().any(char::is_whitespace);
    }
    !value.is_empty()
        && value.len() <= 32
        && value
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_tools_exactly_then_by_longest_prefix() {
        let mut states = StatesConfig::default();
        assert_eq!(states.activity_for_tool("Edit"), Activity::Coding);
        assert_eq!(
            states.activity_for_tool("mcp__github__search"),
            Activity::UsingTools
        );
        assert_eq!(states.activity_for_tool("TodoWrite"), Activity::Thinking);
        states
            .tool_map
            .insert("mcp__github__*".into(), Activity::Researching);
        assert_eq!(
            states.activity_for_tool("mcp__github__search"),
            Activity::Researching
        );
    }

    #[test]
    fn rejects_unknown_fields_and_invalid_values() {
        assert!(Config::parse(r#"{"unknown": 1}"#).is_err());
        assert!(Config::parse(r#"{"presence": {"rotationSecs": 1}}"#).is_err());
        assert!(Config::parse(r#"{"presence": {"images": {"coding": "http://x"}}}"#).is_err());
        let animated = Config::parse(r#"{"presence": {"animated": true, "images": {"idle": "my-idle"}}}"#)
            .unwrap()
            .presence;
        assert_eq!(
            animated.image(Activity::Coding),
            format!("{ANIMATED_BASE}mascot-coding.gif")
        );
        assert_eq!(animated.image(Activity::Idle), "my-idle");
        assert_eq!(PresenceConfig::default().image(Activity::Coding), "mascot-coding");
        assert!(Config::parse(r#"{"presence": {"animated": "yes"}}"#).is_err());
        let gifs = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/mascot/gif");
        for activity in Activity::ALL {
            let url = animated.image(activity);
            if let Some(file) = url.strip_prefix(ANIMATED_BASE) {
                assert!(
                    gifs.join(file).is_file(),
                    "missing {file}, run npm run render:mascot"
                );
            }
        }
        let config = Config::parse(r#"{"$schema": "x", "presence": {"rotationSecs": 30}}"#).unwrap();
        assert_eq!(config.presence.rotation_secs, 30);
    }

    #[test]
    fn editable_config_rejects_protected_sections() {
        let err = serde_json::from_str::<EditableConfig>(r#"{"presence": {}, "states": {}, "plugins": []}"#);
        assert!(err.is_err());
    }

    #[test]
    fn save_and_load_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let mut config = Config::default();
        config.discord.client_id = Some("123456".into());
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), config);
        #[cfg(unix)]
        assert_eq!(fsutil::mode_of(&path), Some(0o600));
    }
}
