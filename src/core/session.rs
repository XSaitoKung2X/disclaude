use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};

use crate::core::activity::Activity;
use crate::core::config::StatesConfig;

const MAX_PENDING: usize = 512;
const FOLD_BATCH: usize = 256;
const MAX_DEDUP_KEYS: usize = 2048;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ev {
    SessionStart,
    Prompt,
    PreTool { id: String, activity: Activity },
    PostTool { id: String, interrupted: bool },
    PermissionRequest,
    Notification(String),
    SubagentStart(String),
    SubagentStop(String),
    PreCompact,
    PostCompact,
    Stop,
    Interrupt,
    SessionEnd,
}

impl Ev {
    fn rank(&self) -> u8 {
        match self {
            Ev::SessionStart => 0,
            Ev::Prompt => 1,
            Ev::SubagentStart(_) => 2,
            Ev::PreCompact => 3,
            Ev::PreTool { .. } => 3,
            Ev::PermissionRequest => 4,
            Ev::Notification(_) => 5,
            Ev::PostTool { .. } => 6,
            Ev::PostCompact => 6,
            Ev::SubagentStop(_) => 7,
            Ev::Stop | Ev::Interrupt => 8,
            Ev::SessionEnd => 9,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Timing {
    pub interrupt_grace_ms: u64,
    pub open_tool_limit_ms: u64,
    pub idle_after_ms: u64,
    pub remove_after_ms: u64,
}

impl From<&StatesConfig> for Timing {
    fn from(states: &StatesConfig) -> Self {
        Self {
            interrupt_grace_ms: states.interrupt_grace_secs * 1000,
            open_tool_limit_ms: states.open_tool_limit_secs * 1000,
            idle_after_ms: states.idle_after_secs * 1000,
            remove_after_ms: states.remove_after_secs * 1000,
        }
    }
}

#[derive(Debug, Clone, Default)]
struct Core {
    turn_active: bool,
    open_tools: BTreeMap<String, (u64, Activity)>,
    closed_tools: HashSet<String>,
    subagents: BTreeSet<String>,
    awaiting_approval: bool,
    compacting: bool,
    ended: bool,
}

impl Core {
    fn fold(&mut self, ts: u64, ev: &Ev) {
        match ev {
            Ev::SessionStart => {}
            Ev::Prompt => {
                self.turn_active = true;
                self.awaiting_approval = false;
                self.open_tools.clear();
                self.closed_tools.clear();
            }
            Ev::PreTool { id, activity } => {
                self.turn_active = true;
                self.awaiting_approval = false;
                if !self.closed_tools.contains(id) {
                    self.open_tools.insert(id.clone(), (ts, *activity));
                }
            }
            Ev::PostTool { id, interrupted } => {
                self.awaiting_approval = false;
                self.open_tools.remove(id);
                self.closed_tools.insert(id.clone());
                if *interrupted {
                    self.end_turn();
                }
            }
            Ev::PermissionRequest => self.awaiting_approval = true,
            Ev::Notification(kind) => match kind.as_str() {
                "permission_prompt" => self.awaiting_approval = true,
                "idle_prompt" => self.end_turn(),
                _ => {}
            },
            Ev::SubagentStart(id) => {
                self.subagents.insert(id.clone());
            }
            Ev::SubagentStop(id) => {
                self.subagents.remove(id);
            }
            Ev::PreCompact => self.compacting = true,
            Ev::PostCompact => self.compacting = false,
            Ev::Stop | Ev::Interrupt => {
                self.end_turn();
                self.compacting = false;
            }
            Ev::SessionEnd => self.ended = true,
        }
    }

    fn end_turn(&mut self) {
        self.turn_active = false;
        self.awaiting_approval = false;
        self.open_tools.clear();
    }
}

#[derive(Debug, Clone)]
pub struct Session {
    pub id: String,
    pub started_at: u64,
    pub last_activity: u64,
    pub model: Option<String>,
    base: Core,
    base_ts: u64,
    pending: Vec<(u64, u8, Ev)>,
    seen: HashSet<String>,
    seen_order: VecDeque<String>,
}

impl Session {
    pub fn new(id: &str, now: u64) -> Self {
        Self {
            id: id.to_string(),
            started_at: now,
            last_activity: now,
            model: None,
            base: Core::default(),
            base_ts: 0,
            pending: Vec::new(),
            seen: HashSet::new(),
            seen_order: VecDeque::new(),
        }
    }

    pub fn apply(&mut self, ts: u64, ev: Ev, dedup_key: &str) -> bool {
        if ts < self.base_ts || !self.remember(dedup_key) {
            return false;
        }
        let rank = ev.rank();
        let pos = self.pending.partition_point(|(t, r, _)| (*t, *r) <= (ts, rank));
        self.pending.insert(pos, (ts, rank, ev));
        self.started_at = self.started_at.min(ts);
        self.touch(ts);
        if self.pending.len() > MAX_PENDING {
            for (t, _, ev) in self.pending.drain(..FOLD_BATCH) {
                self.base.fold(t, &ev);
                self.base_ts = t;
            }
        }
        true
    }

    pub fn touch(&mut self, ts: u64) {
        self.last_activity = self.last_activity.max(ts);
    }

    fn remember(&mut self, key: &str) -> bool {
        if !self.seen.insert(key.to_string()) {
            return false;
        }
        self.seen_order.push_back(key.to_string());
        if self.seen_order.len() > MAX_DEDUP_KEYS
            && let Some(old) = self.seen_order.pop_front()
        {
            self.seen.remove(&old);
        }
        true
    }

    fn core(&self) -> Core {
        let mut core = self.base.clone();
        for (ts, _, ev) in &self.pending {
            core.fold(*ts, ev);
        }
        core
    }

    pub fn is_ended(&self) -> bool {
        self.core().ended
    }

    pub fn subagent_count(&self) -> usize {
        self.core().subagents.len()
    }

    pub fn activity(&self, now: u64, timing: &Timing) -> Activity {
        let core = self.core();
        let quiet = now.saturating_sub(self.last_activity);
        if quiet >= timing.idle_after_ms {
            return Activity::Idle;
        }
        if core.awaiting_approval {
            return Activity::WaitingApproval;
        }
        let busy_allowed = quiet < timing.open_tool_limit_ms;
        if core.compacting && busy_allowed {
            return Activity::Compacting;
        }
        if busy_allowed
            && let Some((_, activity)) = core.open_tools.values().max_by_key(|(started, _)| *started)
        {
            return *activity;
        }
        if busy_allowed && !core.subagents.is_empty() {
            return Activity::Delegating;
        }
        if core.turn_active && quiet < timing.interrupt_grace_ms {
            return Activity::Thinking;
        }
        Activity::WaitingReply
    }

    pub fn should_remove(&self, now: u64, timing: &Timing) -> bool {
        self.is_ended() || now.saturating_sub(self.last_activity) >= timing.remove_after_ms
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: Timing = Timing {
        interrupt_grace_ms: 90_000,
        open_tool_limit_ms: 600_000,
        idle_after_ms: 600_000,
        remove_after_ms: 1_800_000,
    };

    fn pre(id: &str, activity: Activity) -> Ev {
        Ev::PreTool {
            id: id.into(),
            activity,
        }
    }

    fn post(id: &str) -> Ev {
        Ev::PostTool {
            id: id.into(),
            interrupted: false,
        }
    }

    fn run(events: &[(u64, Ev)]) -> Session {
        let mut s = Session::new("s", events.first().map(|e| e.0).unwrap_or(0));
        for (i, (ts, ev)) in events.iter().enumerate() {
            s.apply(*ts, ev.clone(), &format!("{i}"));
        }
        s
    }

    #[test]
    fn derives_states_from_a_normal_turn() {
        type Case = (Vec<(u64, Ev)>, u64, Activity);
        let cases: Vec<Case> = vec![
            (vec![(0, Ev::SessionStart)], 1, Activity::WaitingReply),
            (vec![(0, Ev::Prompt)], 1, Activity::Thinking),
            (
                vec![(0, Ev::Prompt), (1, pre("a", Activity::Coding))],
                2,
                Activity::Coding,
            ),
            (
                vec![(0, Ev::Prompt), (1, pre("a", Activity::Coding)), (2, post("a"))],
                3,
                Activity::Thinking,
            ),
            (vec![(0, Ev::Prompt), (5, Ev::Stop)], 6, Activity::WaitingReply),
            (
                vec![
                    (0, Ev::Prompt),
                    (1, pre("a", Activity::Running)),
                    (2, Ev::PermissionRequest),
                ],
                3,
                Activity::WaitingApproval,
            ),
            (
                vec![(0, Ev::Prompt), (1, Ev::Notification("permission_prompt".into()))],
                2,
                Activity::WaitingApproval,
            ),
            (
                vec![(0, Ev::Prompt), (1, Ev::Notification("idle_prompt".into()))],
                2,
                Activity::WaitingReply,
            ),
        ];
        for (events, now, expected) in cases {
            assert_eq!(run(&events).activity(now, &T), expected, "{events:?}");
        }
    }

    #[test]
    fn handles_reordered_and_duplicate_events() {
        let mut s = Session::new("s", 0);
        s.apply(0, Ev::Prompt, "p");
        s.apply(20, post("a"), "post-a");
        s.apply(10, pre("a", Activity::Coding), "pre-a");
        s.apply(10, pre("a", Activity::Coding), "pre-a");
        assert_eq!(s.activity(21, &T), Activity::Thinking);
        s.apply(30, Ev::Stop, "stop");
        s.apply(25, pre("b", Activity::Reading), "pre-b");
        assert_eq!(s.activity(31, &T), Activity::WaitingReply);
    }

    #[test]
    fn same_timestamp_orders_pre_before_post() {
        let s = run(&[(0, Ev::Prompt), (5, post("a")), (5, pre("a", Activity::Coding))]);
        assert_eq!(s.activity(6, &T), Activity::Thinking);
    }

    #[test]
    fn parallel_tools_show_the_latest_and_survive_partial_completion() {
        let s = run(&[
            (0, Ev::Prompt),
            (1, pre("a", Activity::Reading)),
            (2, pre("b", Activity::Running)),
        ]);
        assert_eq!(s.activity(3, &T), Activity::Running);
        let s = run(&[
            (0, Ev::Prompt),
            (1, pre("a", Activity::Reading)),
            (2, pre("b", Activity::Running)),
            (3, post("b")),
        ]);
        assert_eq!(s.activity(4, &T), Activity::Reading);
    }

    #[test]
    fn denied_permission_returns_to_thinking() {
        let s = run(&[
            (0, Ev::Prompt),
            (1, pre("a", Activity::Running)),
            (2, Ev::PermissionRequest),
            (
                3,
                Ev::PostTool {
                    id: "a".into(),
                    interrupted: false,
                },
            ),
        ]);
        assert_eq!(s.activity(4, &T), Activity::Thinking);
    }

    #[test]
    fn nested_subagents_delegate_until_all_stop() {
        let s = run(&[
            (0, Ev::Prompt),
            (1, Ev::SubagentStart("x".into())),
            (2, Ev::SubagentStart("y".into())),
            (3, Ev::SubagentStop("y".into())),
        ]);
        assert_eq!(s.activity(4, &T), Activity::Delegating);
        assert_eq!(s.subagent_count(), 1);
    }

    #[test]
    fn compacting_without_follow_up_expires() {
        let s = run(&[(0, Ev::PreCompact)]);
        assert_eq!(s.activity(1_000, &T), Activity::Compacting);
        assert_eq!(s.activity(T.open_tool_limit_ms, &T), Activity::Idle);
    }

    #[test]
    fn interrupt_without_open_tool_falls_back_after_grace() {
        let s = run(&[(0, Ev::Prompt)]);
        assert_eq!(s.activity(89_999, &T), Activity::Thinking);
        assert_eq!(s.activity(90_000, &T), Activity::WaitingReply);
    }

    #[test]
    fn open_tool_has_no_grace_but_an_upper_limit() {
        let timing = Timing {
            idle_after_ms: 1_200_000,
            ..T
        };
        let s = run(&[(0, Ev::Prompt), (1, pre("a", Activity::Running))]);
        assert_eq!(s.activity(300_000, &timing), Activity::Running);
        assert_eq!(s.activity(600_001, &timing), Activity::WaitingReply);
    }

    #[test]
    fn interrupt_signals_end_the_turn_immediately() {
        let s = run(&[
            (0, Ev::Prompt),
            (1, pre("a", Activity::Running)),
            (
                2,
                Ev::PostTool {
                    id: "a".into(),
                    interrupted: true,
                },
            ),
        ]);
        assert_eq!(s.activity(3, &T), Activity::WaitingReply);
        let s = run(&[
            (0, Ev::Prompt),
            (1, pre("a", Activity::Running)),
            (2, Ev::Interrupt),
        ]);
        assert_eq!(s.activity(3, &T), Activity::WaitingReply);
    }

    #[test]
    fn goes_idle_and_is_removed() {
        let s = run(&[(0, Ev::Prompt), (1, Ev::Stop)]);
        assert_eq!(s.activity(600_001, &T), Activity::Idle);
        assert!(!s.should_remove(1_000_000, &T));
        assert!(s.should_remove(1_800_001, &T));
        assert!(run(&[(0, Ev::SessionEnd)]).should_remove(1, &T));
    }

    #[test]
    fn folds_old_events_and_ignores_events_older_than_the_fold() {
        let mut s = Session::new("s", 0);
        for i in 0..(MAX_PENDING as u64 + 1) {
            s.apply(
                i * 2,
                pre(&format!("t{i}"), Activity::Reading),
                &format!("pre{i}"),
            );
            s.apply(i * 2 + 1, post(&format!("t{i}")), &format!("post{i}"));
        }
        assert!(!s.apply(0, Ev::Stop, "late-stop"));
        assert_eq!(s.activity(2_000, &T), Activity::Thinking);
    }
}
