use std::time::{Duration, Instant};

use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub enum Desired {
    Show(Value),
    Clear,
}

#[derive(Debug)]
pub struct Pacer {
    min_interval: Duration,
    clear_grace: Duration,
    sent: Option<Desired>,
    next_allowed: Option<Instant>,
    empty_since: Option<Instant>,
    last_shown: Option<Value>,
}

impl Pacer {
    pub fn new(min_interval: Duration, clear_grace: Duration) -> Self {
        Self {
            min_interval,
            clear_grace,
            sent: None,
            next_allowed: None,
            empty_since: None,
            last_shown: None,
        }
    }

    pub fn desired(&mut self, payload: Option<Value>, now: Instant) -> Desired {
        match payload {
            Some(value) => {
                self.empty_since = None;
                self.last_shown = Some(value.clone());
                Desired::Show(value)
            }
            None => {
                let since = *self.empty_since.get_or_insert(now);
                match &self.last_shown {
                    Some(last) if now.duration_since(since) < self.clear_grace => Desired::Show(last.clone()),
                    _ => {
                        self.last_shown = None;
                        Desired::Clear
                    }
                }
            }
        }
    }

    pub fn grace_deadline(&self) -> Option<Instant> {
        self.last_shown
            .as_ref()
            .and(self.empty_since)
            .map(|since| since + self.clear_grace)
    }

    pub fn due(&self, desired: &Desired, now: Instant) -> Option<Instant> {
        let unchanged = match (&self.sent, desired) {
            (Some(sent), d) => sent == d,
            (None, Desired::Clear) => true,
            (None, Desired::Show(_)) => false,
        };
        if unchanged {
            return None;
        }
        Some(self.next_allowed.filter(|t| *t > now).unwrap_or(now))
    }

    pub fn mark_sent(&mut self, desired: Desired, now: Instant) {
        self.sent = Some(desired);
        self.next_allowed = Some(now + self.min_interval);
    }

    pub fn force_resend(&mut self) {
        if matches!(self.sent, Some(Desired::Show(_))) {
            self.sent = None;
        }
    }

    pub fn reset_connection(&mut self) {
        self.sent = None;
        self.next_allowed = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn pacer() -> Pacer {
        Pacer::new(Duration::from_secs(15), Duration::from_secs(60))
    }

    #[test]
    fn first_update_is_immediate_then_throttled() {
        let t0 = Instant::now();
        let mut p = pacer();
        let a = p.desired(Some(json!({"details": "a"})), t0);
        assert_eq!(p.due(&a, t0), Some(t0));
        p.mark_sent(a.clone(), t0);
        assert_eq!(p.due(&a, t0), None);
        let t1 = t0 + Duration::from_secs(1);
        let b = p.desired(Some(json!({"details": "b"})), t1);
        assert_eq!(p.due(&b, t1), Some(t0 + Duration::from_secs(15)));
        let t2 = t0 + Duration::from_secs(16);
        assert_eq!(p.due(&b, t2), Some(t2));
    }

    #[test]
    fn keeps_last_activity_during_grace_then_clears() {
        let t0 = Instant::now();
        let mut p = pacer();
        let a = p.desired(Some(json!({"details": "a"})), t0);
        p.mark_sent(a.clone(), t0);
        let t1 = t0 + Duration::from_secs(20);
        let d = p.desired(None, t1);
        assert_eq!(d, a);
        assert_eq!(p.due(&d, t1), None);
        assert_eq!(p.grace_deadline(), Some(t1 + Duration::from_secs(60)));
        let t2 = t1 + Duration::from_secs(60);
        let cleared = p.desired(None, t2);
        assert_eq!(cleared, Desired::Clear);
        assert_eq!(p.due(&cleared, t2), Some(t2));
    }

    #[test]
    fn nothing_to_clear_before_anything_was_shown() {
        let t0 = Instant::now();
        let mut p = pacer();
        let d = p.desired(None, t0);
        assert_eq!(p.due(&d, t0), None);
    }

    #[test]
    fn reconnect_resends_immediately() {
        let t0 = Instant::now();
        let mut p = pacer();
        let a = p.desired(Some(json!({"details": "a"})), t0);
        p.mark_sent(a.clone(), t0);
        p.reset_connection();
        let t1 = t0 + Duration::from_secs(1);
        assert_eq!(p.due(&a, t1), Some(t1));
    }
}
