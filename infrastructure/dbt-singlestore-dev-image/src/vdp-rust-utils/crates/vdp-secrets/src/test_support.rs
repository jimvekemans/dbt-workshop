//! Test helpers shared by the modules: capturing the warnings a piece of code logs.

use std::fmt;
use std::sync::{Arc, Mutex};

use tracing::Subscriber;
use tracing::field::{Field, Visit};
use tracing_subscriber::layer::{Context as LayerContext, Layer, SubscriberExt as _};

#[derive(Default)]
struct WarningCapture(Vec<String>);

impl Visit for WarningCapture {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.0.push(format!("{}={value}", field.name()));
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.0.push(format!("{}={value:?}", field.name()));
    }
}

/// Records every WARN event as one line of `field=value` pairs.
pub(crate) struct WarnLayer(pub(crate) Arc<Mutex<Vec<String>>>);

impl<S: Subscriber> Layer<S> for WarnLayer {
    fn on_event(&self, event: &tracing::Event<'_>, _ctx: LayerContext<'_, S>) {
        if *event.metadata().level() != tracing::Level::WARN {
            return;
        }
        let mut capture = WarningCapture::default();
        event.record(&mut capture);
        self.0.lock().unwrap().push(capture.0.join(" "));
    }
}

/// Runs `body` on this thread and returns its result with the warnings it logged.
pub(crate) fn capture_warnings<T>(body: impl FnOnce() -> T) -> (T, Vec<String>) {
    let warnings = Arc::new(Mutex::new(Vec::new()));
    let subscriber = tracing_subscriber::registry().with(WarnLayer(Arc::clone(&warnings)));
    let result = tracing::subscriber::with_default(subscriber, body);
    let captured = warnings.lock().unwrap().clone();
    (result, captured)
}
