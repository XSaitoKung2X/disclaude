use std::io::Write;
use std::process::ExitCode;

use serde_json::Value;

use crate::claude::statusline::filter_payload;
use crate::cli::hook::{deliver, read_stdin};
use crate::core::paths::Paths;
use crate::core::time::now_ms;
use crate::setup::statusline::{DEPTH_ENV, read_previous, run_previous};

pub fn run(paths: &Paths) -> ExitCode {
    let ts = now_ms();
    let input = read_stdin().unwrap_or_default();
    let raw: Value = serde_json::from_slice(&input).unwrap_or(Value::Null);

    let label = filter_payload(&raw, ts)
        .and_then(|event| serde_json::to_string(&event).ok())
        .and_then(|body| deliver(paths, "/v1/statusline", &body))
        .and_then(|body| serde_json::from_str::<Value>(&body).ok())
        .and_then(|v| v.get("label").and_then(Value::as_str).map(str::to_string));

    let nested = std::env::var_os(DEPTH_ENV).is_some();
    if !nested
        && let Some(previous) = read_previous(paths)
        && let Some(output) = run_previous(&previous, &input)
    {
        let _ = std::io::stdout().write_all(&output);
        return ExitCode::SUCCESS;
    }
    println!("{}", own_line(&raw, label.as_deref()));
    ExitCode::SUCCESS
}

pub fn own_line(raw: &Value, label: Option<&str>) -> String {
    let mut parts = vec![label.unwrap_or("disclaude").to_string()];
    if let Some(model) = raw.pointer("/model/display_name").and_then(Value::as_str) {
        parts.push(model.chars().take(40).collect());
    }
    if let Some(used) = raw
        .pointer("/context_window/used_percentage")
        .and_then(Value::as_f64)
    {
        parts.push(format!("ctx {}%", used.round()));
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_line_shows_state_model_and_context() {
        let raw = serde_json::json!({
            "model": { "display_name": "Opus 5.5" },
            "context_window": { "used_percentage": 41.4 },
            "cwd": "/secret/project"
        });
        let line = own_line(&raw, Some("Writing code"));
        assert_eq!(line, "Writing code · Opus 5.5 · ctx 41%");
        assert_eq!(own_line(&Value::Null, None), "disclaude");
    }
}
