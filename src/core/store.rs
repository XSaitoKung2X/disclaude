use std::collections::{BTreeMap, HashMap, VecDeque};

use crate::core::activity::Activity;
use crate::core::config::StatesConfig;
use crate::core::event::{HookEvent, StatuslineEvent};
use crate::core::names::Names;
use crate::core::session::{Ev, Session, Timing};
use crate::core::snapshot::{LimitsView, SessionView, Snapshot, Warning, pretty_model, short_session_id};
use crate::core::time::local_date_of_ms;
use crate::core::usage::{DailyUsage, Usage};

const MAX_ENDED: usize = 256;
const TRANSCRIPT_REVIVE_MARGIN_MS: u64 = 5_000;
const MAX_SESSIONS: usize = 256;

#[derive(Debug, Default)]
pub struct Store {
    sessions: HashMap<String, Session>,
    ended: HashMap<String, u64>,
    ended_order: VecDeque<String>,
    daily: DailyUsage,
    limits: Option<LimitsView>,
    last_model: Option<(u64, String)>,
    warnings: BTreeMap<String, String>,
    /// Kept apart from sessions because a title can be read before the first hook of a session.
    names: HashMap<String, Names>,
    names_order: VecDeque<String>,
}

pub fn hook_to_ev(event: &HookEvent, states: &StatesConfig) -> Option<Ev> {
    let tool_id = || {
        event
            .tool_use_id
            .clone()
            .unwrap_or_else(|| format!("{}@{}", event.tool_name.as_deref().unwrap_or("tool"), event.ts))
    };
    Some(match event.event.as_str() {
        "SessionStart" => Ev::SessionStart,
        "UserPromptSubmit" => Ev::Prompt,
        "PreToolUse" => Ev::PreTool {
            id: tool_id(),
            activity: states.activity_for_tool(event.tool_name.as_deref().unwrap_or("")),
        },
        "PostToolUse" | "PermissionDenied" => Ev::PostTool {
            id: tool_id(),
            interrupted: false,
        },
        "PostToolUseFailure" => Ev::PostTool {
            id: tool_id(),
            interrupted: event.is_interrupt.unwrap_or(false),
        },
        "PermissionRequest" => Ev::PermissionRequest,
        "Notification" => Ev::Notification(event.notification_type.clone().unwrap_or_default()),
        "SubagentStart" => Ev::SubagentStart(event.agent_id.clone().unwrap_or_default()),
        "SubagentStop" => Ev::SubagentStop(event.agent_id.clone().unwrap_or_default()),
        "PreCompact" => Ev::PreCompact,
        "PostCompact" => Ev::PostCompact,
        "Stop" | "StopFailure" => Ev::Stop,
        "SessionEnd" => Ev::SessionEnd,
        _ => return None,
    })
}

impl Store {
    pub fn apply_hook(&mut self, event: &HookEvent, states: &StatesConfig, now: u64) -> bool {
        let Some(ev) = hook_to_ev(event, states) else {
            return false;
        };
        if !self.revive_if_newer(&event.session_id, event.ts) {
            return false;
        }
        let key = format!(
            "{}|{}|{}",
            event.event,
            event
                .tool_use_id
                .as_deref()
                .or(event.agent_id.as_deref())
                .unwrap_or(""),
            event.ts
        );
        let ts = event.ts.min(now.saturating_add(5_000));
        let is_end = ev == Ev::SessionEnd;
        let applied = self.session_mut(&event.session_id, ts).apply(ts, ev, &key);
        if is_end && applied {
            self.end_session(&event.session_id, ts);
        }
        applied
    }

    /// Merges names read from a transcript. Transcripts are read in order, so a newer value
    /// replaces an older one.
    pub fn apply_transcript_names(&mut self, session_id: &str, update: &Names) {
        if !self.names.contains_key(session_id) {
            if self.names_order.len() >= MAX_SESSIONS
                && let Some(oldest) = self.names_order.pop_front()
            {
                self.names.remove(&oldest);
            }
            self.names_order.push_back(session_id.to_string());
        }
        let names = self.names.entry(session_id.to_string()).or_default();
        for (target, value) in [
            (&mut names.title, &update.title),
            (&mut names.ai_title, &update.ai_title),
            (&mut names.project, &update.project),
            (&mut names.branch, &update.branch),
        ] {
            if value.is_some() {
                *target = value.clone();
            }
        }
    }

    pub fn apply_transcript_activity(
        &mut self,
        session_id: &str,
        activity_ts: u64,
        model: Option<&str>,
        interrupt_ts: Option<u64>,
    ) {
        if !self.revive_if_newer(
            session_id,
            activity_ts.saturating_sub(TRANSCRIPT_REVIVE_MARGIN_MS),
        ) {
            return;
        }
        let session = self.session_mut(session_id, activity_ts);
        session.touch(activity_ts);
        if let Some(model) = model {
            session.model = Some(model.to_string());
            if self.last_model.as_ref().is_none_or(|(ts, _)| *ts <= activity_ts) {
                self.last_model = Some((activity_ts, model.to_string()));
            }
        }
        if let Some(ts) = interrupt_ts {
            let session = self.session_mut(session_id, ts);
            session.apply(ts, Ev::Interrupt, &format!("interrupt|{ts}"));
        }
    }

    pub fn record_usage(&mut self, now: u64, entry_ts: u64, key: &str, usage: Usage) {
        self.daily
            .record(local_date_of_ms(now), local_date_of_ms(entry_ts), key, usage);
    }

    pub fn apply_statusline(&mut self, event: &StatuslineEvent, now: u64) {
        if let Some(name) = event.model_name.as_deref().or(event.model_id.as_deref()) {
            if let Some(session) = self.sessions.get_mut(&event.session_id) {
                session.model = Some(name.to_string());
            }
            self.last_model = Some((now, name.to_string()));
        }
        self.limits = Some(LimitsView {
            updated_at: now,
            context_used_percentage: event.context_used_percentage,
            cost_usd: event.cost_usd,
            five_hour: event.five_hour.clone(),
            seven_day: event.seven_day.clone(),
        });
    }

    pub fn set_warning(&mut self, code: &str, message: Option<String>) {
        match message {
            Some(message) => {
                self.warnings.insert(code.to_string(), message);
            }
            None => {
                self.warnings.remove(code);
            }
        }
    }

    pub fn warning(&self, code: &str) -> Option<&str> {
        self.warnings.get(code).map(String::as_str)
    }

    pub fn tick(&mut self, now: u64, timing: &Timing) {
        self.daily.roll_over(local_date_of_ms(now));
        let expired: Vec<String> = self
            .sessions
            .iter()
            .filter(|(_, s)| s.should_remove(now, timing))
            .map(|(id, _)| id.clone())
            .collect();
        for id in expired {
            self.sessions.remove(&id);
        }
    }

    pub fn snapshot(&self, now: u64, timing: &Timing) -> Snapshot {
        let mut sessions: Vec<SessionView> = self
            .sessions
            .values()
            .filter(|s| !s.should_remove(now, timing))
            .map(|s| SessionView {
                id: short_session_id(&s.id),
                activity: s.activity(now, timing),
                started_at: s.started_at,
                last_activity: s.last_activity,
                subagents: s.subagent_count(),
                model: s.model.as_deref().map(pretty_model),
                names: self.names.get(&s.id).cloned().unwrap_or_default(),
            })
            .collect();
        sessions.sort_by_key(|s| std::cmp::Reverse(s.last_activity));
        let activity = sessions
            .iter()
            .max_by_key(|s| (s.activity.priority(), s.last_activity))
            .map(|s| s.activity);
        let model = sessions
            .iter()
            .find_map(|s| s.model.clone())
            .or_else(|| self.last_model.as_ref().map(|(_, m)| pretty_model(m)));
        Snapshot {
            version: crate::VERSION.to_string(),
            activity,
            active_since: sessions.iter().map(|s| s.started_at).min(),
            session_count: sessions.len(),
            working_count: sessions.iter().filter(|s| s.activity.is_working()).count(),
            tokens_today: self.daily.total().into(),
            model,
            limits: self.limits.clone(),
            warnings: self
                .warnings
                .iter()
                .map(|(code, message)| Warning {
                    code: code.clone(),
                    message: message.clone(),
                })
                .collect(),
            sessions,
        }
    }

    pub fn has_session(&self, id: &str) -> bool {
        self.sessions.contains_key(id)
    }

    fn session_mut(&mut self, id: &str, ts: u64) -> &mut Session {
        if !self.sessions.contains_key(id) && self.sessions.len() >= MAX_SESSIONS {
            let oldest = self
                .sessions
                .values()
                .min_by_key(|s| s.last_activity)
                .map(|s| s.id.clone());
            if let Some(oldest) = oldest {
                self.sessions.remove(&oldest);
            }
        }
        self.sessions
            .entry(id.to_string())
            .or_insert_with(|| Session::new(id, ts))
    }

    fn revive_if_newer(&mut self, id: &str, ts: u64) -> bool {
        match self.ended.get(id) {
            Some(end) if ts <= *end => false,
            Some(_) => {
                self.ended.remove(id);
                self.ended_order.retain(|e| e != id);
                true
            }
            None => true,
        }
    }

    fn end_session(&mut self, id: &str, ts: u64) {
        self.sessions.remove(id);
        if self.ended.insert(id.to_string(), ts).is_none() {
            self.ended_order.push_back(id.to_string());
            if self.ended_order.len() > MAX_ENDED
                && let Some(old) = self.ended_order.pop_front()
            {
                self.ended.remove(&old);
            }
        }
    }
}

pub fn aggregate_label(activity: Option<Activity>) -> &'static str {
    activity.map(Activity::default_label).unwrap_or("No session")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hook(event: &str, session: &str, ts: u64) -> HookEvent {
        HookEvent {
            event: event.into(),
            ts,
            version: "0.1.0".into(),
            config_dir: None,
            session_id: session.into(),
            transcript_path: None,
            tool_name: None,
            tool_use_id: None,
            notification_type: None,
            agent_id: None,
            agent_type: None,
            prompt_id: None,
            is_interrupt: None,
        }
    }

    fn timing() -> Timing {
        Timing::from(&StatesConfig::default())
    }

    #[test]
    fn aggregates_sessions_by_priority() {
        let states = StatesConfig::default();
        let mut store = Store::default();
        store.apply_hook(&hook("UserPromptSubmit", "a", 1_000), &states, 1_000);
        store.apply_hook(&hook("Stop", "b", 1_000), &states, 1_000);
        let snap = store.snapshot(2_000, &timing());
        assert_eq!(snap.session_count, 2);
        assert_eq!(snap.working_count, 1);
        assert_eq!(snap.activity, Some(Activity::Thinking));

        let mut perm = hook("PermissionRequest", "b", 1_500);
        perm.tool_name = Some("Bash".into());
        store.apply_hook(&perm, &states, 1_500);
        assert_eq!(
            store.snapshot(2_000, &timing()).activity,
            Some(Activity::WaitingApproval)
        );
    }

    #[test]
    fn names_read_before_the_first_hook_are_kept_and_newer_ones_win() {
        let states = StatesConfig::default();
        let mut store = Store::default();
        let early = Names {
            ai_title: Some("Fix login".into()),
            project: Some("api".into()),
            ..Default::default()
        };
        store.apply_transcript_names("a", &early);
        store.apply_hook(&hook("UserPromptSubmit", "a", 1_000), &states, 1_000);
        store.apply_transcript_names(
            "a",
            &Names {
                title: Some("Release".into()),
                project: Some("web".into()),
                ..Default::default()
            },
        );
        let names = &store.snapshot(2_000, &timing()).sessions[0].names;
        assert_eq!(names.title.as_deref(), Some("Release"));
        assert_eq!(names.ai_title.as_deref(), Some("Fix login"));
        assert_eq!(names.project.as_deref(), Some("web"));
        for i in 0..MAX_SESSIONS + 10 {
            store.apply_transcript_names(&format!("s{i}"), &early);
        }
        assert!(store.names.len() <= MAX_SESSIONS);
    }

    #[test]
    fn session_end_removes_and_blocks_late_transcript_activity() {
        let states = StatesConfig::default();
        let mut store = Store::default();
        store.apply_hook(&hook("SessionStart", "a", 1), &states, 1);
        store.apply_hook(&hook("SessionEnd", "a", 2), &states, 2);
        store.apply_transcript_activity("a", 3, None, None);
        assert_eq!(store.snapshot(4, &timing()).session_count, 0);
        assert_eq!(store.snapshot(4, &timing()).activity, None);
    }

    #[test]
    fn resumed_session_with_the_same_id_is_tracked_again() {
        let states = StatesConfig::default();
        let mut store = Store::default();
        store.apply_hook(&hook("SessionStart", "a", 1_000), &states, 1_000);
        store.apply_hook(&hook("SessionEnd", "a", 2_000), &states, 2_000);
        let mut late = hook("PostToolUse", "a", 1_500);
        late.tool_use_id = Some("t".into());
        assert!(!store.apply_hook(&late, &states, 2_100));
        store.apply_transcript_activity("a", 2_500, None, None);
        assert!(!store.has_session("a"));
        assert!(store.apply_hook(&hook("SessionStart", "a", 60_000), &states, 60_000));
        store.apply_hook(&hook("UserPromptSubmit", "a", 60_001), &states, 60_001);
        let snap = store.snapshot(60_002, &timing());
        assert_eq!(snap.session_count, 1);
        assert_eq!(snap.activity, Some(Activity::Thinking));
    }

    #[test]
    fn resumed_session_is_revived_by_new_transcript_activity() {
        let states = StatesConfig::default();
        let mut store = Store::default();
        store.apply_hook(&hook("SessionEnd", "a", 1_000), &states, 1_000);
        store.apply_transcript_activity("a", 30_000, None, None);
        assert!(store.has_session("a"));
    }

    #[test]
    fn transcript_activity_keeps_sessions_alive_and_sets_model() {
        let mut store = Store::default();
        store.apply_transcript_activity("abcdef0123", 10, Some("claude-opus-5-5"), None);
        let snap = store.snapshot(20, &timing());
        assert_eq!(snap.sessions[0].id, "abcdef01");
        assert_eq!(snap.model.as_deref(), Some("Opus 5.5"));
        store.tick(10 + 1_800_000, &timing());
        assert!(!store.has_session("abcdef0123"));
    }
}
