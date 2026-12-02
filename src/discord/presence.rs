use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use tokio::time::Instant;

use crate::discord::format::activity_payload;
use crate::discord::ipc::Client;
use crate::discord::pacer::{Desired, Pacer};
use crate::plugin::{Plugin, PluginContext};

const DEFAULT_MIN_INTERVAL: Duration = Duration::from_secs(15);
const DEFAULT_CLEAR_GRACE: Duration = Duration::from_secs(60);
const DEFAULT_HEARTBEAT: Duration = Duration::from_secs(60);
const MAX_BACKOFF: Duration = Duration::from_secs(60);
const SEND_TIMEOUT: Duration = Duration::from_secs(5);

fn env_duration(name: &str, default: Duration) -> Duration {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .map(Duration::from_millis)
        .unwrap_or(default)
}

pub struct PresencePlugin;

impl Plugin for PresencePlugin {
    fn name(&self) -> &str {
        "presence"
    }

    fn run(self: Box<Self>, ctx: PluginContext) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        Box::pin(run(ctx))
    }
}

struct Connection {
    client: Option<Client>,
    client_id: Option<String>,
    next_attempt: Instant,
    backoff: Duration,
}

impl Connection {
    fn drop_client(&mut self, now: Instant) {
        self.client = None;
        self.next_attempt = now + self.backoff;
        self.backoff = (self.backoff * 2).min(MAX_BACKOFF);
    }
}

async fn run(ctx: PluginContext) {
    let mut snapshots = ctx.snapshots();
    let mut configs = ctx.config();
    let mut shutdown = ctx.shutdown();
    let mut pacer = Pacer::new(
        env_duration("DISCLAUDE_PRESENCE_MIN_INTERVAL_MS", DEFAULT_MIN_INTERVAL),
        env_duration("DISCLAUDE_PRESENCE_CLEAR_GRACE_MS", DEFAULT_CLEAR_GRACE),
    );
    let heartbeat = env_duration("DISCLAUDE_PRESENCE_HEARTBEAT_MS", DEFAULT_HEARTBEAT);
    let mut conn = Connection {
        client: None,
        client_id: None,
        next_attempt: Instant::now(),
        backoff: Duration::from_secs(1),
    };
    let mut rotation = 0usize;
    let mut rotation_secs = configs.borrow().presence.rotation_secs;
    let mut rotation_timer = tokio::time::interval(Duration::from_secs(rotation_secs));
    let mut heartbeat_timer = tokio::time::interval(heartbeat);
    rotation_timer.tick().await;
    heartbeat_timer.tick().await;

    loop {
        let config = configs.borrow_and_update().clone();
        let snapshot = snapshots.borrow_and_update().clone();
        let now = Instant::now();

        if config.presence.rotation_secs != rotation_secs {
            rotation_secs = config.presence.rotation_secs;
            rotation_timer = tokio::time::interval(Duration::from_secs(rotation_secs));
            rotation_timer.tick().await;
        }

        let wanted = config
            .discord
            .enabled
            .then(|| config.discord.client_id.clone())
            .flatten();
        if wanted != conn.client_id {
            if let Some(client) = conn.client.as_mut() {
                let _ = tokio::time::timeout(SEND_TIMEOUT, client.set_activity(None)).await;
            }
            conn.client = None;
            conn.client_id = wanted.clone();
            conn.next_attempt = now;
            conn.backoff = Duration::from_secs(1);
            pacer.reset_connection();
        }
        ctx.set_warning(
            "client-id",
            (config.discord.enabled && wanted.is_none()).then(|| {
                "Discord Rich Presence is off until discord.clientId is set in config.json (see docs/discord.md).".to_string()
            }),
        );

        if conn.client.is_none()
            && let Some(id) = &wanted
            && now >= conn.next_attempt
        {
            match Client::connect(id).await {
                Ok(client) => {
                    tracing::info!("connected to Discord");
                    conn.client = Some(client);
                    conn.backoff = Duration::from_secs(1);
                    pacer.reset_connection();
                    ctx.set_warning("unavailable", None);
                }
                Err(e) => {
                    ctx.set_warning(
                        "unavailable",
                        Some(format!(
                            "Discord is not reachable: {e:#}. Is the Discord desktop app (or arRPC) running?"
                        )),
                    );
                    conn.drop_client(now);
                }
            }
        }

        let desired = pacer.desired(
            activity_payload(&snapshot, &config.presence, rotation),
            now.into_std(),
        );
        let mut wake = pacer.grace_deadline().map(Instant::from_std);
        match conn.client.as_mut() {
            Some(client) => {
                if let Some(due) = pacer.due(&desired, now.into_std()).map(Instant::from_std) {
                    if due <= now {
                        let value = match &desired {
                            Desired::Show(v) => Some(v),
                            Desired::Clear => None,
                        };
                        match tokio::time::timeout(SEND_TIMEOUT, client.set_activity(value)).await {
                            Ok(Ok(())) => pacer.mark_sent(desired, now.into_std()),
                            Ok(Err(e)) => {
                                tracing::warn!("Discord update failed: {e:#}");
                                conn.drop_client(now);
                                pacer.reset_connection();
                            }
                            Err(_) => {
                                tracing::warn!("Discord update timed out");
                                conn.drop_client(now);
                                pacer.reset_connection();
                            }
                        }
                        continue;
                    }
                    wake = Some(wake.map_or(due, |w| w.min(due)));
                }
            }
            None if wanted.is_some() => {
                wake = Some(wake.map_or(conn.next_attempt, |w| w.min(conn.next_attempt)));
            }
            None => {}
        }
        let sleep = tokio::time::sleep_until(wake.unwrap_or(now + Duration::from_secs(3600)));

        tokio::select! {
            _ = snapshots.changed() => {}
            _ = configs.changed() => {}
            _ = rotation_timer.tick() => rotation = rotation.wrapping_add(1),
            _ = heartbeat_timer.tick() => pacer.force_resend(),
            _ = sleep => {}
            _ = shutdown.changed() => {
                if let Some(client) = conn.client.as_mut() {
                    let _ = tokio::time::timeout(Duration::from_secs(1), client.set_activity(None)).await;
                }
                break;
            }
        }
    }
}
