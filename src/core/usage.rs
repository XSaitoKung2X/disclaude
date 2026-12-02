use std::collections::HashMap;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    pub cache_creation: u64,
    pub cache_read: u64,
}

impl Usage {
    pub fn total(&self) -> u64 {
        self.input + self.output + self.cache_creation + self.cache_read
    }

    fn field_max(&self, other: &Usage) -> Usage {
        Usage {
            input: self.input.max(other.input),
            output: self.output.max(other.output),
            cache_creation: self.cache_creation.max(other.cache_creation),
            cache_read: self.cache_read.max(other.cache_read),
        }
    }

    fn add(&mut self, other: &Usage) {
        self.input += other.input;
        self.output += other.output;
        self.cache_creation += other.cache_creation;
        self.cache_read += other.cache_read;
    }

    fn sub(&mut self, other: &Usage) {
        self.input = self.input.saturating_sub(other.input);
        self.output = self.output.saturating_sub(other.output);
        self.cache_creation = self.cache_creation.saturating_sub(other.cache_creation);
        self.cache_read = self.cache_read.saturating_sub(other.cache_read);
    }
}

#[derive(Debug, Default)]
pub struct DailyUsage {
    day: Option<NaiveDate>,
    by_message: HashMap<String, Usage>,
    total: Usage,
}

impl DailyUsage {
    pub fn record(&mut self, today: NaiveDate, entry_day: NaiveDate, key: &str, usage: Usage) {
        self.roll_over(today);
        if entry_day != today {
            return;
        }
        let merged = match self.by_message.get(key) {
            Some(previous) => {
                let merged = previous.field_max(&usage);
                self.total.sub(previous);
                merged
            }
            None => usage,
        };
        self.total.add(&merged);
        self.by_message.insert(key.to_string(), merged);
    }

    pub fn roll_over(&mut self, today: NaiveDate) {
        if self.day != Some(today) {
            self.day = Some(today);
            self.by_message.clear();
            self.total = Usage::default();
        }
    }

    pub fn total(&self) -> Usage {
        self.total
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(input: u64, output: u64) -> Usage {
        Usage {
            input,
            output,
            cache_creation: 10,
            cache_read: 100,
        }
    }

    #[test]
    fn deduplicates_by_message_key_and_keeps_field_maximum() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
        let mut daily = DailyUsage::default();
        daily.record(today, today, "m1:r1", usage(1, 5));
        daily.record(today, today, "m1:r1", usage(3, 40));
        daily.record(today, today, "m2:r2", usage(2, 2));
        assert_eq!(
            daily.total(),
            Usage {
                input: 5,
                output: 42,
                cache_creation: 20,
                cache_read: 200
            }
        );
        assert_eq!(daily.total().total(), 267);
    }

    #[test]
    fn ignores_other_days_and_resets_at_midnight() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
        let tomorrow = today.succ_opt().unwrap();
        let mut daily = DailyUsage::default();
        daily.record(today, today.pred_opt().unwrap(), "old", usage(9, 9));
        daily.record(today, today, "a", usage(1, 1));
        assert_eq!(daily.total().input, 1);
        daily.record(tomorrow, tomorrow, "b", usage(2, 2));
        assert_eq!(daily.total().input, 2);
    }
}
