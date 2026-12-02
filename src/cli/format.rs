use crate::core::snapshot::Snapshot;

pub fn compact_number(n: u64) -> String {
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => trim(n as f64 / 1_000.0, "k"),
        1_000_000..1_000_000_000 => trim(n as f64 / 1_000_000.0, "M"),
        _ => trim(n as f64 / 1_000_000_000.0, "B"),
    }
}

fn trim(value: f64, unit: &str) -> String {
    let text = if value >= 100.0 {
        format!("{value:.0}")
    } else {
        format!("{value:.1}")
    };
    format!("{}{unit}", text.trim_end_matches(".0"))
}

pub fn snapshot_lines(snapshot: &Snapshot) -> Vec<String> {
    let mut lines = Vec::new();
    let activity = snapshot
        .activity
        .map(|a| a.default_label())
        .unwrap_or("No active session");
    lines.push(format!(
        "Activity: {activity} · {} session(s), {} working",
        snapshot.session_count, snapshot.working_count
    ));
    let t = &snapshot.tokens_today;
    lines.push(format!(
        "Tokens today: {} (input {}, output {}, cache write {}, cache read {})",
        compact_number(t.total),
        compact_number(t.usage.input),
        compact_number(t.usage.output),
        compact_number(t.usage.cache_creation),
        compact_number(t.usage.cache_read)
    ));
    if let Some(model) = &snapshot.model {
        lines.push(format!("Model: {model}"));
    }
    if let Some(limits) = &snapshot.limits {
        let mut parts = Vec::new();
        if let Some(p) = limits.five_hour.as_ref().and_then(|l| l.used_percentage) {
            parts.push(format!("5h limit {p:.0}%"));
        }
        if let Some(p) = limits.seven_day.as_ref().and_then(|l| l.used_percentage) {
            parts.push(format!("7d limit {p:.0}%"));
        }
        if let Some(p) = limits.context_used_percentage {
            parts.push(format!("context {p:.0}%"));
        }
        if !parts.is_empty() {
            lines.push(format!("Limits: {}", parts.join(" · ")));
        }
    }
    for session in &snapshot.sessions {
        lines.push(format!(
            "  {} {}{}",
            session.id,
            session.activity.default_label(),
            if session.subagents > 0 {
                format!(" ({} agents)", session.subagents)
            } else {
                String::new()
            }
        ));
    }
    for warning in &snapshot.warnings {
        lines.push(format!("Warning: {}", warning.message));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_compact_numbers() {
        assert_eq!(compact_number(999), "999");
        assert_eq!(compact_number(1_000), "1k");
        assert_eq!(compact_number(1_260), "1.3k");
        assert_eq!(compact_number(2_400_000), "2.4M");
        assert_eq!(compact_number(150_000_000), "150M");
    }
}
