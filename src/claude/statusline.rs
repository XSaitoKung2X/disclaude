use serde_json::Value;

use crate::core::event::{RateLimit, StatuslineEvent};

pub fn filter_payload(raw: &Value, ts: u64) -> Option<StatuslineEvent> {
    let text = |path: &[&str]| pointer(raw, path).and_then(Value::as_str).map(str::to_string);
    let number = |path: &[&str]| pointer(raw, path).and_then(Value::as_f64);
    let limit = |window: &str| {
        let used = number(&["rate_limits", window, "used_percentage"]);
        let resets = pointer(raw, &["rate_limits", window, "resets_at"])
            .filter(|v| v.is_number() || v.as_str().is_some_and(|s| s.len() <= 64))
            .cloned();
        (used.is_some() || resets.is_some()).then_some(RateLimit {
            used_percentage: used,
            resets_at: resets,
        })
    };
    let event = StatuslineEvent {
        ts,
        version: crate::VERSION.to_string(),
        session_id: text(&["session_id"])?,
        model_id: text(&["model", "id"]),
        model_name: text(&["model", "display_name"]),
        cost_usd: number(&["cost", "total_cost_usd"]),
        context_used_percentage: number(&["context_window", "used_percentage"]),
        five_hour: limit("five_hour"),
        seven_day: limit("seven_day"),
    };
    event.is_well_formed().then_some(event)
}

fn pointer<'a>(value: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(value, |v, key| v.get(key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_metrics_and_drops_paths() {
        let raw = serde_json::json!({
            "session_id": "s1",
            "cwd": "/home/u/secret",
            "transcript_path": "/home/u/.claude/projects/x/s1.jsonl",
            "workspace": {"current_dir": "/home/u/secret", "project_dir": "/home/u/secret"},
            "model": {"id": "claude-opus-5-5", "display_name": "Opus 5.5"},
            "cost": {"total_cost_usd": 1.25},
            "context_window": {"used_percentage": 42.0},
            "rate_limits": {
                "five_hour": {"used_percentage": 12.5, "resets_at": 1767225600},
                "seven_day": {"used_percentage": 3.0, "resets_at": "2026-12-09T00:00:00Z"}
            }
        });
        let event = filter_payload(&raw, 7).unwrap();
        let json = serde_json::to_string(&event).unwrap();
        assert!(!json.contains("secret") && !json.contains("projects"), "{json}");
        assert_eq!(event.context_used_percentage, Some(42.0));
        assert_eq!(event.five_hour.unwrap().used_percentage, Some(12.5));
    }

    #[test]
    fn rate_limits_are_optional() {
        let raw = serde_json::json!({"session_id": "s1", "model": {"id": "m"}});
        let event = filter_payload(&raw, 7).unwrap();
        assert!(event.five_hour.is_none() && event.seven_day.is_none());
    }
}
