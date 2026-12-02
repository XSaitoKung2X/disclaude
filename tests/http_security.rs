mod common;

use common::{TestEnv, raw_request};

fn post_event(port: u16, extra_headers: &str, content_type: &str, body: &str) -> u16 {
    raw_request(
        port,
        &format!(
            "POST /v1/events HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n{extra_headers}Connection: close\r\n\r\n{body}",
            body.len()
        ),
    )
    .0
}

fn valid_event() -> String {
    serde_json::json!({ "event": "Stop", "ts": 1, "version": "0.1.0", "session_id": "s" }).to_string()
}

struct Session {
    cookie: String,
}

fn login(port: u16, token: &str) -> Session {
    let code = code(port, token);
    let (status, response) = raw_request(
        port,
        &format!("GET /auth?code={code} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"),
    );
    assert_eq!(status, 303, "{response}");
    let cookie_line = response
        .lines()
        .find(|l| l.to_ascii_lowercase().starts_with("set-cookie:"))
        .expect("cookie");
    assert!(
        cookie_line.contains("HttpOnly")
            && cookie_line.contains("SameSite=Strict")
            && cookie_line.contains("Path=/api")
    );
    let cookie = cookie_line
        .split_once(':')
        .unwrap()
        .1
        .trim()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let (status, _) = raw_request(
        port,
        &format!("GET /auth?code={code} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"),
    );
    assert_eq!(status, 401, "a code must only be redeemable once");
    Session { cookie }
}

fn code(port: u16, token: &str) -> String {
    let response = disclaude::core::http_client::request(
        port,
        "POST",
        "/v1/dashboard-code",
        Some(token),
        Some("{}"),
        std::time::Duration::from_secs(2),
    )
    .unwrap();
    serde_json::from_str::<serde_json::Value>(&response.body).unwrap()["code"]
        .as_str()
        .unwrap()
        .to_string()
}

fn csrf(port: u16, session: &Session) -> String {
    let (status, body) = raw_request(
        port,
        &format!(
            "GET /api/csrf HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nCookie: {}\r\nConnection: close\r\n\r\n",
            session.cookie
        ),
    );
    assert_eq!(status, 200);
    assert!(!body.to_ascii_lowercase().contains("access-control-allow"));
    let json = body.split("\r\n\r\n").nth(1).unwrap();
    serde_json::from_str::<serde_json::Value>(json).unwrap()["token"]
        .as_str()
        .unwrap()
        .to_string()
}

fn put_config(port: u16, host: &str, headers: &str, body: &str) -> (u16, String) {
    raw_request(
        port,
        &format!(
            "PUT /api/config HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{headers}Connection: close\r\n\r\n{body}",
            body.len()
        ),
    )
}

#[test]
fn ingest_rejects_everything_but_authenticated_json() {
    let env = TestEnv::new();
    let daemon = env.start_daemon();
    let port = daemon.port();
    let auth = format!("Authorization: Bearer {}\r\n", daemon.token());
    let body = valid_event();

    assert_eq!(post_event(port, &auth, "application/json", &body), 202);
    assert_eq!(post_event(port, "", "application/json", &body), 401);
    assert_eq!(
        post_event(port, "Authorization: Bearer wrong\r\n", "application/json", &body),
        401
    );
    assert_eq!(
        post_event(
            port,
            &format!("{auth}Origin: http://evil.example\r\n"),
            "application/json",
            &body
        ),
        403
    );
    assert_eq!(post_event(port, &auth, "text/plain", &body), 415);
    let big = format!(r#"{{"pad":"{}"}}"#, "x".repeat(20 * 1024));
    assert_eq!(post_event(port, &auth, "application/json", &big), 413);
    let unknown =
        serde_json::json!({ "event": "Stop", "ts": 1, "version": "0.1.0", "session_id": "s", "prompt": "x" })
            .to_string();
    assert_eq!(post_event(port, &auth, "application/json", &unknown), 400);
}

#[test]
fn every_route_checks_the_host_header() {
    let env = TestEnv::new();
    let daemon = env.start_daemon();
    let port = daemon.port();
    for path in ["/", "/v1/status", "/api/snapshot"] {
        let (status, _) = raw_request(
            port,
            &format!(
                "GET {path} HTTP/1.1\r\nHost: evil.example:{port}\r\nAuthorization: Bearer {}\r\nConnection: close\r\n\r\n",
                daemon.token()
            ),
        );
        assert_eq!(status, 421, "{path}");
    }
    let (status, _) = raw_request(
        port,
        &format!("GET / HTTP/1.1\r\nHost: localhost:{port}\r\nConnection: close\r\n\r\n"),
    );
    assert_eq!(status, 200);
}

#[test]
fn dashboard_cookie_reads_but_never_writes_without_csrf_and_origin() {
    let env = TestEnv::new();
    let daemon = env.start_daemon();
    let port = daemon.port();
    let host = format!("127.0.0.1:{port}");

    let (status, _) = raw_request(
        port,
        &format!("GET /api/snapshot HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"),
    );
    assert_eq!(status, 401);

    let session = login(port, &daemon.token());
    let cookie = format!("Cookie: {}\r\n", session.cookie);
    let (status, _) = raw_request(
        port,
        &format!("GET /api/snapshot HTTP/1.1\r\nHost: {host}\r\n{cookie}Connection: close\r\n\r\n"),
    );
    assert_eq!(status, 200);

    let body = valid_event();
    assert_eq!(
        post_event(port, &cookie, "application/json", &body),
        401,
        "cookie must not authorize ingest"
    );

    let token = csrf(port, &session);
    let config = r#"{"presence":{"rotationSecs":30},"states":{}}"#;
    let origin = format!("Origin: http://{host}\r\n");
    let csrf_header = format!("X-Disclaude-CSRF: {token}\r\n");
    assert_eq!(
        put_config(port, &host, &format!("{cookie}{origin}"), config).0,
        403,
        "missing csrf"
    );
    assert_eq!(
        put_config(
            port,
            &host,
            &format!("{cookie}{origin}X-Disclaude-CSRF: nope\r\n"),
            config
        )
        .0,
        403
    );
    assert_eq!(
        put_config(port, &host, &format!("{cookie}{csrf_header}"), config).0,
        403,
        "missing origin"
    );
    assert_eq!(
        put_config(
            port,
            &host,
            &format!("{cookie}{csrf_header}Origin: http://127.0.0.1:3000\r\n"),
            config
        )
        .0,
        403,
        "other port"
    );
    assert_eq!(
        put_config(
            port,
            &host,
            &format!("{cookie}{csrf_header}Origin: http://localhost:{port}\r\n"),
            config
        )
        .0,
        403,
        "origin must match this request's host"
    );
    let (status, response) = put_config(port, &host, &format!("{cookie}{csrf_header}{origin}"), config);
    assert_eq!(status, 200, "{response}");

    let (status, response) = raw_request(
        port,
        &format!(
            "OPTIONS /api/config HTTP/1.1\r\nHost: {host}\r\nOrigin: http://evil.example\r\nAccess-Control-Request-Method: PUT\r\nConnection: close\r\n\r\n"
        ),
    );
    assert!(status >= 400, "{response}");
    assert!(!response.to_ascii_lowercase().contains("access-control-allow"));
}

#[test]
fn config_editor_only_changes_whitelisted_fields_and_reloads() {
    let env = TestEnv::new();
    env.write_config(&serde_json::json!({
        "server": { "port": 0 },
        "plugins": [{ "name": "keep", "command": "keep-me" }]
    }));
    let daemon = env.start_daemon();
    let port = daemon.port();
    let host = format!("127.0.0.1:{port}");
    let session = login(port, &daemon.token());
    let token = csrf(port, &session);
    let headers = format!(
        "Cookie: {}\r\nX-Disclaude-CSRF: {token}\r\nOrigin: http://{host}\r\n",
        session.cookie
    );

    for body in [
        r#"{"plugins":[]}"#,
        r#"{"server":{"port":1}}"#,
        r#"{"discord":{"clientId":"1"}}"#,
        r#"{"claude":{"configDir":"/tmp"}}"#,
    ] {
        let (status, response) = put_config(port, &host, &headers, body);
        assert_eq!(status, 400, "{body}: {response}");
    }
    let (status, response) = put_config(
        port,
        &host,
        &headers,
        r#"{"presence":{"rotationSecs":1},"states":{}}"#,
    );
    assert_eq!(status, 400);
    assert!(response.contains("presence.rotationSecs"), "{response}");

    let (status, response) = put_config(
        port,
        &host,
        &headers,
        r#"{"presence":{"rotationSecs":45,"showRateLimits":true},"states":{"idleAfterSecs":300}}"#,
    );
    assert_eq!(status, 200, "{response}");
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(env.paths().config_file()).unwrap()).unwrap();
    assert_eq!(saved["presence"]["rotationSecs"], 45);
    assert_eq!(saved["states"]["idleAfterSecs"], 300);
    assert_eq!(saved["plugins"][0]["command"], "keep-me");
}

#[test]
fn manual_config_edits_reload_and_invalid_files_keep_the_old_config() {
    let env = TestEnv::new();
    let daemon = env.start_daemon();
    let mut config: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(env.paths().config_file()).unwrap()).unwrap();
    config["states"] = serde_json::json!({ "toolMap": { "Edit": "researching" } });
    env.write_config(&config);
    std::thread::sleep(std::time::Duration::from_millis(400));
    let mut pre = common::hook_payload("PreToolUse", "s");
    pre["tool_name"] = "Edit".into();
    pre["tool_use_id"] = "t1".into();
    env.hook(&pre);
    daemon.wait_for("remapped tool", |s| s["activity"] == "researching");

    std::fs::write(env.paths().config_file(), "{ invalid").unwrap();
    daemon.wait_for("config warning", |s| {
        s["warnings"]
            .as_array()
            .is_some_and(|w| w.iter().any(|w| w["code"] == "config-invalid"))
    });
    let mut pre = common::hook_payload("PreToolUse", "s");
    pre["tool_name"] = "Edit".into();
    pre["tool_use_id"] = "t2".into();
    env.hook(&pre);
    daemon.wait_for("old config still active", |s| s["activity"] == "researching");
}

#[cfg(unix)]
#[test]
fn state_files_are_private() {
    use disclaude::core::fsutil::mode_of;
    let env = TestEnv::new();
    let _daemon = env.start_daemon();
    let paths = env.paths();
    assert_eq!(mode_of(&paths.state_dir), Some(0o700));
    assert_eq!(mode_of(&paths.token_file()), Some(0o600));
    assert_eq!(mode_of(&paths.daemon_file()), Some(0o600));
    assert_eq!(mode_of(&paths.lock_file()), Some(0o600));
}

#[test]
fn dashboard_assets_are_served_with_a_strict_policy() {
    let env = TestEnv::new();
    let daemon = env.start_daemon();
    let port = daemon.port();
    let (status, page) = raw_request(
        port,
        &format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"),
    );
    assert_eq!(status, 200);
    assert!(page.contains("script-src 'self'"));
    assert!(page.contains("frame-ancestors 'none'"));
    if !std::path::Path::new("web/dist/index.html").exists() {
        return;
    }
    let script = page
        .split("src=\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("index.html references a script")
        .to_string();
    let (status, body) = raw_request(
        port,
        &format!("GET {script} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"),
    );
    assert_eq!(status, 200);
    assert!(
        body.to_ascii_lowercase()
            .contains("content-type: text/javascript")
    );
    let (status, _) = raw_request(
        port,
        &format!("GET /assets/missing.js HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"),
    );
    assert_eq!(status, 404);
}

fn api(port: u16, method: &str, path: &str, headers: &str, content_type: &str, body: &str) -> (u16, String) {
    raw_request(
        port,
        &format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n{headers}Connection: close\r\n\r\n{body}",
            body.len()
        ),
    )
}

#[test]
fn quit_and_autostart_need_a_dashboard_session_csrf_and_origin() {
    let env = TestEnv::new();
    let daemon = env.start_daemon();
    let port = daemon.port();
    let session = login(port, &daemon.token());
    let token = csrf(port, &session);
    let cookie = format!("Cookie: {}\r\n", session.cookie);
    let csrf_header = format!("X-Disclaude-CSRF: {token}\r\n");
    let origin = format!("Origin: http://127.0.0.1:{port}\r\n");
    let json = "application/json";

    for (path, method, body) in [
        ("/api/quit", "POST", "{}"),
        ("/api/autostart", "PUT", r#"{"enabled":true}"#),
    ] {
        assert_eq!(
            api(port, method, path, "", json, body).0,
            401,
            "{path} without cookie"
        );
        assert_eq!(
            api(port, method, path, &format!("{cookie}{origin}"), json, body).0,
            403,
            "{path} without csrf"
        );
        assert_eq!(
            api(
                port,
                method,
                path,
                &format!("{cookie}{csrf_header}Origin: http://evil.test\r\n"),
                json,
                body
            )
            .0,
            403,
            "{path} with a foreign origin"
        );
        let all = format!("{cookie}{csrf_header}{origin}");
        let status = api(
            port,
            method,
            path,
            &all,
            "application/x-www-form-urlencoded",
            "enabled=true",
        )
        .0;
        assert!((400..500).contains(&status), "{path} as a form post: {status}");
        let status = api(
            port,
            method,
            path,
            &all,
            json,
            r#"{"enabled":true,"command":"x"}"#,
        )
        .0;
        assert!(
            (400..500).contains(&status),
            "{path} with an unknown field: {status}"
        );
    }
    let (status, _) = raw_request(
        port,
        &format!(
            "POST /v1/quit HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
        ),
    );
    assert_eq!(status, 401, "/v1/quit without token");
    assert!(disclaude::daemon::instance::is_running(&env.paths()));
    assert!(!env.paths().quit_requested());

    let all = format!("{cookie}{csrf_header}{origin}");
    assert_eq!(api(port, "POST", "/api/quit", &all, json, "{}").0, 202);
    assert!(
        daemon.wait_exit(std::time::Duration::from_secs(5)),
        "the daemon must exit after quit"
    );
    assert!(env.paths().quit_requested());
}
