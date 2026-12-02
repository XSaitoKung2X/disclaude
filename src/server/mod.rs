mod assets;
pub mod auth;

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use crate::core::config::{Config, EditableConfig};
use crate::core::event::{HookEvent, StatuslineEvent};
use crate::core::time::now_ms;
use crate::daemon::Shared;

pub const MAX_EVENT_BODY: usize = 16 * 1024;
pub const MAX_CONFIG_BODY: usize = 64 * 1024;
pub const CSRF_HEADER: &str = "x-disclaude-csrf";

type AppState = State<Arc<Shared>>;

pub async fn serve(shared: Arc<Shared>, listener: TcpListener) {
    let mut shutdown = shared.shutdown_signal();
    let app = router(shared);
    let result = axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            let _ = shutdown.changed().await;
        })
        .await;
    if let Err(e) = result {
        tracing::error!("http server stopped: {e}");
    }
}

pub fn router(shared: Arc<Shared>) -> Router {
    let v1 = Router::new()
        .route("/events", post(post_event))
        .route("/statusline", post(post_statusline))
        .route("/status", get(get_status))
        .route("/dashboard-code", post(post_dashboard_code))
        .route("/shutdown", post(post_shutdown))
        .route("/quit", post(post_quit))
        .layer(DefaultBodyLimit::max(MAX_EVENT_BODY))
        .layer(middleware::from_fn_with_state(shared.clone(), guard_v1));
    let api = Router::new()
        .route("/snapshot", get(api_snapshot))
        .route("/csrf", get(api_csrf))
        .route("/config", get(api_config_get).put(api_config_put))
        .route("/quit", post(api_quit))
        .route("/autostart", get(api_autostart_get).put(api_autostart_put))
        .layer(DefaultBodyLimit::max(MAX_CONFIG_BODY))
        .layer(middleware::from_fn_with_state(shared.clone(), guard_api));
    Router::new()
        .nest("/v1", v1)
        .nest("/api", api)
        .route("/auth", get(get_auth))
        .fallback(assets::serve)
        .layer(middleware::from_fn_with_state(shared.clone(), guard_host))
        .with_state(shared)
}

fn deny(status: StatusCode, message: &str) -> Response {
    (status, axum::Json(json!({ "error": message }))).into_response()
}

fn header_str(headers: &HeaderMap, name: header::HeaderName) -> Option<&str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

async fn guard_host(State(shared): AppState, req: Request, next: Next) -> Response {
    let host = header_str(req.headers(), header::HOST);
    let allowed = [
        format!("127.0.0.1:{}", shared.port),
        format!("localhost:{}", shared.port),
    ];
    if !host.is_some_and(|h| allowed.iter().any(|a| a == h)) {
        return deny(StatusCode::MISDIRECTED_REQUEST, "invalid host");
    }
    let mut response = next.run(req).await;
    let headers = response.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    response
}

async fn guard_v1(State(shared): AppState, req: Request, next: Next) -> Response {
    let headers = req.headers();
    if headers.contains_key(header::ORIGIN) {
        return deny(StatusCode::FORBIDDEN, "browser requests are not accepted");
    }
    if !shared
        .auth
        .check_bearer(header_str(headers, header::AUTHORIZATION))
    {
        return deny(StatusCode::UNAUTHORIZED, "missing or invalid token");
    }
    if req.method() == Method::POST && !is_json(header_str(headers, header::CONTENT_TYPE)) {
        return deny(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "content type must be application/json",
        );
    }
    next.run(req).await
}

async fn guard_api(State(shared): AppState, req: Request, next: Next) -> Response {
    let headers = req.headers();
    let Some(session) = shared
        .auth
        .session_from_cookie(header_str(headers, header::COOKIE))
    else {
        return deny(
            StatusCode::UNAUTHORIZED,
            "open the dashboard with `disclaude dashboard`",
        );
    };
    if req.method() != Method::GET && req.method() != Method::HEAD {
        let host = header_str(headers, header::HOST).unwrap_or("");
        let origin_ok = header_str(headers, header::ORIGIN) == Some(&format!("http://{host}"));
        let csrf_ok = match (
            headers.get(CSRF_HEADER).and_then(|v| v.to_str().ok()),
            shared.auth.csrf_for(&session),
        ) {
            (Some(sent), Some(expected)) => auth::constant_time_eq(sent, &expected),
            _ => false,
        };
        if !origin_ok || !csrf_ok {
            return deny(StatusCode::FORBIDDEN, "cross-site request rejected");
        }
    }
    next.run(req).await
}

fn is_json(content_type: Option<&str>) -> bool {
    content_type
        .and_then(|ct| ct.split(';').next())
        .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("application/json"))
}

async fn post_event(State(shared): AppState, body: Bytes) -> Response {
    match serde_json::from_slice::<HookEvent>(&body) {
        Ok(event) if event.is_well_formed() => {
            shared.ingest_hook(event);
            StatusCode::ACCEPTED.into_response()
        }
        _ => deny(StatusCode::BAD_REQUEST, "invalid event"),
    }
}

async fn post_statusline(State(shared): AppState, body: Bytes) -> Response {
    match serde_json::from_slice::<StatuslineEvent>(&body) {
        Ok(event) if event.is_well_formed() => {
            shared.ingest_statusline(event);
            let snapshot = shared.snapshot();
            let config = shared.config();
            let label = snapshot.activity.map(|a| config.presence.label(a).to_string());
            axum::Json(json!({ "label": label })).into_response()
        }
        _ => deny(StatusCode::BAD_REQUEST, "invalid statusline event"),
    }
}

async fn get_status(State(shared): AppState) -> Response {
    axum::Json(json!({
        "pid": std::process::id(),
        "port": shared.port,
        "version": crate::VERSION,
        "snapshot": *shared.snapshot(),
    }))
    .into_response()
}

// The bodies of these requests carry nothing, but they are read anyway: closing a connection with
// unread data makes the OS send a reset, and Windows clients then lose the response.
async fn post_dashboard_code(State(shared): AppState, _body: Bytes) -> Response {
    axum::Json(json!({ "code": shared.auth.issue_code() })).into_response()
}

async fn post_shutdown(State(shared): AppState, _body: Bytes) -> Response {
    shared.request_shutdown();
    StatusCode::ACCEPTED.into_response()
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct AutostartRequest {
    enabled: bool,
}

fn quit(shared: &Shared) -> Response {
    if let Err(e) = shared.paths.mark_quit() {
        tracing::error!("cannot write the quit marker: {e:#}");
        return deny(StatusCode::INTERNAL_SERVER_ERROR, "cannot close disclaude");
    }
    tracing::info!("closed by the user");
    shared.request_shutdown();
    StatusCode::ACCEPTED.into_response()
}

async fn post_quit(State(shared): AppState, body: Bytes) -> Response {
    if serde_json::from_slice::<Empty>(&body).is_err() {
        return deny(StatusCode::BAD_REQUEST, "expected {}");
    }
    quit(&shared)
}

async fn api_quit(State(shared): AppState, axum::Json(_): axum::Json<Empty>) -> Response {
    quit(&shared)
}

fn autostart_state() -> Value {
    match crate::setup::autostart::installed() {
        Some(installed) => json!({ "enabled": true, "description": installed.describe() }),
        None => json!({ "enabled": false, "description": null }),
    }
}

async fn api_autostart_get() -> Response {
    match tokio::task::spawn_blocking(autostart_state).await {
        Ok(state) => axum::Json(state).into_response(),
        Err(_) => deny(
            StatusCode::INTERNAL_SERVER_ERROR,
            "cannot read the autostart state",
        ),
    }
}

/// Always points autostart at the binary of this daemon, never at anything from the request.
async fn api_autostart_put(axum::Json(request): axum::Json<AutostartRequest>) -> Response {
    let result = tokio::task::spawn_blocking(move || {
        if request.enabled {
            crate::setup::autostart::install(&crate::setup::current_exe()?)
        } else {
            crate::setup::autostart::uninstall()
        }
        .map(|_| autostart_state())
    })
    .await;
    match result {
        Ok(Ok(state)) => axum::Json(state).into_response(),
        Ok(Err(e)) => {
            tracing::warn!("autostart: {e:#}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                axum::Json(json!({ "error": format!("{e:#}") })),
            )
                .into_response()
        }
        Err(_) => deny(StatusCode::INTERNAL_SERVER_ERROR, "cannot change autostart"),
    }
}

async fn get_auth(State(shared): AppState, Query(query): Query<HashMap<String, String>>) -> Response {
    let session = query
        .get("code")
        .and_then(|code| shared.auth.redeem_code(code, now_ms()));
    let Some(session) = session else {
        return (
            StatusCode::UNAUTHORIZED,
            "This link has expired or was already used. Run `disclaude dashboard` again.",
        )
            .into_response();
    };
    let cookie = format!(
        "{}={session}; HttpOnly; SameSite=Strict; Path=/api",
        shared.auth.cookie_name()
    );
    Response::builder()
        .status(StatusCode::SEE_OTHER)
        .header(header::LOCATION, "/")
        .header(header::SET_COOKIE, cookie)
        .body(Body::empty())
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

async fn api_snapshot(State(shared): AppState) -> Response {
    axum::Json(json!(*shared.snapshot())).into_response()
}

async fn api_csrf(State(shared): AppState, headers: HeaderMap) -> Response {
    let token = shared
        .auth
        .session_from_cookie(header_str(&headers, header::COOKIE))
        .and_then(|s| shared.auth.csrf_for(&s));
    match token {
        Some(token) => axum::Json(json!({ "token": token })).into_response(),
        None => deny(StatusCode::UNAUTHORIZED, "no session"),
    }
}

async fn api_config_get(State(shared): AppState) -> Response {
    let config = shared.config();
    axum::Json(json!({
        "editable": EditableConfig::from_config(&config),
        "info": {
            "discordClientIdSet": config.discord.client_id.is_some(),
            "discordEnabled": config.discord.enabled,
            "pluginCount": config.plugins.len(),
            "port": shared.port,
        }
    }))
    .into_response()
}

fn field_errors(errors: BTreeMap<String, String>) -> Response {
    (StatusCode::BAD_REQUEST, axum::Json(json!({ "errors": errors }))).into_response()
}

async fn api_config_put(State(shared): AppState, body: Bytes) -> Response {
    let Ok(value) = serde_json::from_slice::<Value>(&body) else {
        return field_errors(BTreeMap::from([("body".into(), "invalid JSON".into())]));
    };
    let Some(object) = value.as_object() else {
        return field_errors(BTreeMap::from([("body".into(), "expected an object".into())]));
    };
    let protected: BTreeMap<String, String> = object
        .keys()
        .filter(|k| *k != "presence" && *k != "states")
        .map(|k| (k.clone(), "cannot be changed from the dashboard".to_string()))
        .collect();
    if !protected.is_empty() {
        return field_errors(protected);
    }
    let editable: EditableConfig = match serde_json::from_value(value) {
        Ok(editable) => editable,
        Err(e) => return field_errors(BTreeMap::from([("body".into(), e.to_string())])),
    };
    let path = shared.paths.config_file();
    let mut config = match Config::load(&path) {
        Ok(config) => config,
        Err(_) => {
            return (
                StatusCode::CONFLICT,
                axum::Json(json!({ "errors": { "config": "config.json is invalid, fix it first" } })),
            )
                .into_response();
        }
    };
    editable.apply_to(&mut config);
    let errors = config.validate();
    if !errors.is_empty() {
        return field_errors(errors);
    }
    if let Err(e) = config.save(&path) {
        tracing::error!("cannot save config: {e:#}");
        return deny(StatusCode::INTERNAL_SERVER_ERROR, "cannot save config.json");
    }
    let editable = EditableConfig::from_config(&config);
    shared.set_config(config);
    axum::Json(json!({ "editable": editable })).into_response()
}
