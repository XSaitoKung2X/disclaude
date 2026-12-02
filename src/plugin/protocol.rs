use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::core::snapshot::Snapshot;

pub const PROTOCOL_VERSION: u32 = 1;

pub fn sanitized(snapshot: &Snapshot) -> Snapshot {
    let mut copy = snapshot.clone();
    copy.warnings.clear();
    for session in &mut copy.sessions {
        session.names = Default::default();
    }
    copy
}

pub fn request(id: u64, method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

pub fn notification(method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "method": method, "params": params })
}

pub fn result(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

pub fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

pub fn changes(previous: Option<&Snapshot>, next: &Snapshot) -> Vec<Value> {
    let mut out = Vec::new();
    let empty = Snapshot::default();
    let prev = previous.unwrap_or(&empty);
    if previous.is_none() || prev.activity != next.activity {
        out.push(notification(
            "state.changed",
            json!({ "activity": next.activity, "previous": prev.activity, "activeSince": next.active_since }),
        ));
    }
    let before: BTreeMap<&str, _> = prev.sessions.iter().map(|s| (s.id.as_str(), s)).collect();
    let after: BTreeMap<&str, _> = next.sessions.iter().map(|s| (s.id.as_str(), s)).collect();
    for (id, session) in &after {
        if before.get(id) != Some(session) {
            out.push(notification(
                "session.updated",
                json!({ "session": session, "removed": false }),
            ));
        }
    }
    for id in before.keys().filter(|id| !after.contains_key(*id)) {
        out.push(notification(
            "session.updated",
            json!({ "session": { "id": id }, "removed": true }),
        ));
    }
    let metrics = |s: &Snapshot| {
        json!({
            "tokensToday": s.tokens_today,
            "model": s.model,
            "limits": s.limits,
            "sessionCount": s.session_count,
            "workingCount": s.working_count,
        })
    };
    let (m_prev, m_next) = (metrics(prev), metrics(next));
    if previous.is_none() || m_prev != m_next {
        out.push(notification("metrics.updated", m_next));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::activity::Activity;
    use crate::core::snapshot::{SessionView, Warning};

    fn session(id: &str, activity: Activity) -> SessionView {
        SessionView {
            id: id.into(),
            activity,
            started_at: 1,
            last_activity: 1,
            subagents: 0,
            model: None,
            names: Default::default(),
        }
    }

    #[test]
    fn emits_only_what_changed() {
        let a = Snapshot {
            activity: Some(Activity::Coding),
            sessions: vec![session("a", Activity::Coding), session("b", Activity::Idle)],
            session_count: 2,
            ..Default::default()
        };
        let initial = changes(None, &a);
        assert_eq!(initial.len(), 4);
        assert!(changes(Some(&a), &a).is_empty());
        let mut b = a.clone();
        b.sessions = vec![session("a", Activity::Reading)];
        b.activity = Some(Activity::Reading);
        let methods: Vec<String> = changes(Some(&a), &b)
            .iter()
            .map(|n| n["method"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(methods, ["state.changed", "session.updated", "session.updated"]);
    }

    #[test]
    fn sanitized_snapshot_drops_warnings() {
        let s = Snapshot {
            warnings: vec![Warning {
                code: "x".into(),
                message: "/home/u/.claude".into(),
            }],
            ..Default::default()
        };
        assert!(sanitized(&s).warnings.is_empty());
        let mut named = session("a", Activity::Coding);
        named.names.title = Some("Release".into());
        let s = Snapshot {
            sessions: vec![named],
            ..Default::default()
        };
        assert!(sanitized(&s).sessions[0].names.is_empty());
        assert!(!serde_json::to_string(&sanitized(&s)).unwrap().contains("Release"));
    }
}
