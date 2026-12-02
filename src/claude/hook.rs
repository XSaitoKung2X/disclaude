use serde_json::Value;

use crate::core::event::HookEvent;

pub fn filter_payload(raw: &Value, ts: u64, config_dir: Option<String>) -> Option<HookEvent> {
    let text = |key: &str| raw.get(key).and_then(Value::as_str).map(str::to_string);
    let event = HookEvent {
        event: text("hook_event_name")?,
        ts,
        version: crate::VERSION.to_string(),
        config_dir,
        session_id: text("session_id")?,
        transcript_path: text("transcript_path"),
        tool_name: text("tool_name"),
        tool_use_id: text("tool_use_id"),
        notification_type: text("notification_type"),
        agent_id: text("agent_id"),
        agent_type: text("agent_type"),
        prompt_id: text("prompt_id"),
        is_interrupt: raw.get("is_interrupt").and_then(Value::as_bool),
    };
    event.is_well_formed().then_some(event)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forwards_only_whitelisted_fields() {
        let raw = serde_json::json!({
            "hook_event_name": "PreToolUse",
            "session_id": "abc",
            "transcript_path": "/home/u/.claude/projects/p/abc.jsonl",
            "cwd": "/home/u/secret-project",
            "prompt": "my secret prompt",
            "tool_name": "Bash",
            "tool_use_id": "toolu_1",
            "tool_input": {"command": "cat ~/.ssh/id_ed25519"},
            "tool_response": {"stdout": "secret"},
            "message": "Claude needs your permission",
            "permission_mode": "default"
        });
        let event = filter_payload(&raw, 42, Some("/home/u/.claude".into())).unwrap();
        let json = serde_json::to_string(&event).unwrap();
        for secret in [
            "secret-project",
            "my secret prompt",
            "id_ed25519",
            "stdout",
            "permission",
            "cwd",
        ] {
            assert!(!json.contains(secret), "{secret} leaked: {json}");
        }
        assert_eq!(event.tool_name.as_deref(), Some("Bash"));
        assert_eq!(event.ts, 42);
    }

    #[test]
    fn rejects_payloads_without_required_fields_or_with_oversized_ids() {
        assert!(filter_payload(&serde_json::json!({"session_id": "a"}), 1, None).is_none());
        let long = "x".repeat(500);
        let raw = serde_json::json!({"hook_event_name": "Stop", "session_id": long});
        assert!(filter_payload(&raw, 1, None).is_none());
    }
}
