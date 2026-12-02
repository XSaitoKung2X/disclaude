use serde_json::{Map, Value, json};

use crate::cli::format::compact_number;
use crate::core::activity::Activity;
use crate::core::config::PresenceConfig;
use crate::core::snapshot::Snapshot;

pub const MAX_TEXT: usize = 128;

pub fn clamp_text(text: &str) -> String {
    let mut out: String = text.chars().take(MAX_TEXT).collect();
    while out.chars().count() < 2 {
        out.push(' ');
    }
    out
}

pub fn rotating_lines(snapshot: &Snapshot, presence: &PresenceConfig) -> Vec<String> {
    let mut lines = Vec::new();
    if presence.show_sessions && snapshot.session_count > 0 {
        let sessions = match snapshot.session_count {
            1 => "1 session".to_string(),
            n => format!("{n} sessions"),
        };
        lines.push(if snapshot.working_count > 0 && snapshot.session_count > 1 {
            format!("{sessions} · {} working", snapshot.working_count)
        } else {
            sessions
        });
    }
    if presence.show_tokens && snapshot.tokens_today.total > 0 {
        lines.push(format!(
            "{} tokens today",
            compact_number(snapshot.tokens_today.total)
        ));
    }
    if presence.show_model
        && let Some(model) = &snapshot.model
    {
        lines.push(model.clone());
    }
    if presence.show_rate_limits
        && let Some(limits) = &snapshot.limits
    {
        let mut parts = Vec::new();
        if let Some(p) = limits.five_hour.as_ref().and_then(|l| l.used_percentage) {
            parts.push(format!("5h limit {p:.0}%"));
        }
        if let Some(p) = limits.seven_day.as_ref().and_then(|l| l.used_percentage) {
            parts.push(format!("7d limit {p:.0}%"));
        }
        if !parts.is_empty() {
            lines.push(parts.join(" · "));
        }
    }
    lines
}

pub fn activity_payload(snapshot: &Snapshot, presence: &PresenceConfig, rotation: usize) -> Option<Value> {
    let activity = snapshot.activity?;
    let label = presence.label(activity);
    let mut payload = Map::new();
    payload.insert("type".into(), json!(0));
    if let Some(name) = &presence.name {
        payload.insert("name".into(), json!(clamp_text(name)));
    }
    payload.insert("details".into(), json!(clamp_text(label)));
    let lines = rotating_lines(snapshot, presence);
    if !lines.is_empty() {
        payload.insert("state".into(), json!(clamp_text(&lines[rotation % lines.len()])));
    }
    if let Some(start) = snapshot.active_since {
        payload.insert("timestamps".into(), json!({ "start": start }));
    }
    let (small_image, small_text) = status_icon(activity);
    payload.insert(
        "assets".into(),
        json!({
            "large_image": presence.image(activity),
            "large_text": clamp_text(label),
            "small_image": small_image,
            "small_text": small_text,
        }),
    );
    Some(Value::Object(payload))
}

pub fn status_icon(activity: Activity) -> (&'static str, &'static str) {
    match activity {
        Activity::WaitingApproval => ("status-approval", "Needs approval"),
        Activity::WaitingReply => ("status-reply", "Waiting for you"),
        Activity::Idle => ("status-idle", "Idle"),
        _ => ("status-working", "Working"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::event::RateLimit;
    use crate::core::snapshot::{LimitsView, SessionView};
    use crate::core::usage::Usage;

    fn snapshot() -> Snapshot {
        Snapshot {
            activity: Some(Activity::Coding),
            active_since: Some(1_700_000_000_000),
            session_count: 2,
            working_count: 1,
            sessions: vec![SessionView {
                id: "abcdef01".into(),
                activity: Activity::Coding,
                started_at: 1,
                last_activity: 2,
                subagents: 0,
                model: Some("Opus 5.5".into()),
            }],
            tokens_today: Usage {
                input: 1,
                output: 1_200_000,
                cache_creation: 0,
                cache_read: 0,
            }
            .into(),
            model: Some("Opus 5.5".into()),
            limits: Some(LimitsView {
                five_hour: Some(RateLimit {
                    used_percentage: Some(12.4),
                    resets_at: None,
                }),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn builds_payload_with_rotation() {
        let presence = PresenceConfig::default();
        let p0 = activity_payload(&snapshot(), &presence, 0).unwrap();
        assert_eq!(p0["details"], "Writing code");
        assert_eq!(p0["state"], "2 sessions · 1 working");
        assert_eq!(p0["assets"]["large_image"], "mascot-coding");
        assert_eq!(p0["assets"]["small_image"], "status-working");
        assert_eq!(p0["timestamps"]["start"], 1_700_000_000_000u64);
        assert!(p0.get("name").is_none());
        assert_eq!(
            activity_payload(&snapshot(), &presence, 1).unwrap()["state"],
            "1.2M tokens today"
        );
        assert_eq!(
            activity_payload(&snapshot(), &presence, 2).unwrap()["state"],
            "Opus 5.5"
        );
        assert_eq!(
            activity_payload(&snapshot(), &presence, 3).unwrap()["state"],
            "2 sessions · 1 working"
        );
    }

    #[test]
    fn rate_limits_only_when_enabled() {
        let mut presence = PresenceConfig::default();
        assert!(
            !rotating_lines(&snapshot(), &presence)
                .iter()
                .any(|l| l.contains("limit"))
        );
        presence.show_rate_limits = true;
        assert!(rotating_lines(&snapshot(), &presence).contains(&"5h limit 12%".to_string()));
        let mut without = snapshot();
        without.limits = None;
        assert!(
            !rotating_lines(&without, &presence)
                .iter()
                .any(|l| l.contains("limit"))
        );
    }

    #[test]
    fn respects_privacy_switches_length_limit_and_empty_state() {
        let presence = PresenceConfig {
            show_sessions: false,
            show_tokens: false,
            show_model: false,
            name: Some("x".repeat(40)),
            labels: [(Activity::Coding, "y".repeat(300))].into(),
            ..Default::default()
        };
        let p = activity_payload(&snapshot(), &presence, 0).unwrap();
        assert!(p.get("state").is_none());
        assert_eq!(p["details"].as_str().unwrap().chars().count(), MAX_TEXT);
        assert_eq!(clamp_text("a"), "a ");
        let mut empty = snapshot();
        empty.activity = None;
        assert!(activity_payload(&empty, &PresenceConfig::default(), 0).is_none());
    }

    #[test]
    fn payload_never_contains_session_details_beyond_counts() {
        let p = activity_payload(&snapshot(), &PresenceConfig::default(), 0)
            .unwrap()
            .to_string();
        assert!(!p.contains("abcdef01"));
    }
}
