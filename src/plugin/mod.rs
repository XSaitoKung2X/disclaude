pub mod external;
pub mod protocol;

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use tokio::sync::watch;

use crate::core::config::Config;
use crate::core::snapshot::Snapshot;
use crate::daemon::Shared;
use crate::discord::presence::PresencePlugin;

pub trait Plugin: Send + 'static {
    fn name(&self) -> &str;
    fn run(self: Box<Self>, ctx: PluginContext) -> Pin<Box<dyn Future<Output = ()> + Send>>;
}

pub struct PluginContext {
    name: String,
    shared: Arc<Shared>,
}

impl PluginContext {
    pub fn new(name: &str, shared: Arc<Shared>) -> Self {
        Self {
            name: name.to_string(),
            shared,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn snapshots(&self) -> watch::Receiver<Arc<Snapshot>> {
        self.shared.subscribe_snapshot()
    }

    pub fn config(&self) -> watch::Receiver<Arc<Config>> {
        self.shared.subscribe_config()
    }

    pub fn shutdown(&self) -> watch::Receiver<bool> {
        self.shared.shutdown_signal()
    }

    pub fn set_warning(&self, code: &str, message: Option<String>) {
        let code = format!("{}-{code}", self.name);
        let mut store = self.shared.store();
        let changed = store.warning(&code) != message.as_deref();
        store.set_warning(&code, message);
        drop(store);
        if changed {
            self.shared.mark_dirty();
        }
    }
}

pub fn builtin() -> Vec<Box<dyn Plugin>> {
    vec![Box::new(PresencePlugin)]
}

pub fn start_all(shared: Arc<Shared>, tasks: &mut tokio::task::JoinSet<()>) {
    let config = shared.config();
    let externals = config
        .plugins
        .iter()
        .filter(|p| p.enabled)
        .cloned()
        .map(|p| Box::new(external::ExternalPlugin::new(p)) as Box<dyn Plugin>);
    for plugin in builtin().into_iter().chain(externals) {
        let ctx = PluginContext::new(plugin.name(), shared.clone());
        tasks.spawn(plugin.run(ctx));
    }
}
