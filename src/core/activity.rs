use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Activity {
    Thinking,
    Reading,
    Coding,
    Running,
    Researching,
    Delegating,
    UsingTools,
    Compacting,
    WaitingApproval,
    WaitingReply,
    Idle,
}

impl Activity {
    pub const ALL: [Activity; 11] = [
        Activity::Thinking,
        Activity::Reading,
        Activity::Coding,
        Activity::Running,
        Activity::Researching,
        Activity::Delegating,
        Activity::UsingTools,
        Activity::Compacting,
        Activity::WaitingApproval,
        Activity::WaitingReply,
        Activity::Idle,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Activity::Thinking => "thinking",
            Activity::Reading => "reading",
            Activity::Coding => "coding",
            Activity::Running => "running",
            Activity::Researching => "researching",
            Activity::Delegating => "delegating",
            Activity::UsingTools => "usingTools",
            Activity::Compacting => "compacting",
            Activity::WaitingApproval => "waitingApproval",
            Activity::WaitingReply => "waitingReply",
            Activity::Idle => "idle",
        }
    }

    pub fn default_label(self) -> &'static str {
        match self {
            Activity::Thinking => "Thinking",
            Activity::Reading => "Reading code",
            Activity::Coding => "Writing code",
            Activity::Running => "Running commands",
            Activity::Researching => "Researching",
            Activity::Delegating => "Directing agents",
            Activity::UsingTools => "Using tools",
            Activity::Compacting => "Compacting context",
            Activity::WaitingApproval => "Waiting for approval",
            Activity::WaitingReply => "Waiting for reply",
            Activity::Idle => "Idle",
        }
    }

    pub fn is_working(self) -> bool {
        !matches!(
            self,
            Activity::WaitingApproval | Activity::WaitingReply | Activity::Idle
        )
    }

    pub fn priority(self) -> u8 {
        match self {
            Activity::WaitingApproval => 4,
            a if a.is_working() => 3,
            Activity::WaitingReply => 2,
            _ => 1,
        }
    }
}
