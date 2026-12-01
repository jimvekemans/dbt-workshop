//! The `initialized` milestone of a service, captured with a scoped subscriber.
//!
//! This test has a binary of its own on purpose: the unit tests emit the same milestone callsite on their threads, and
//! tracing-core lets a thread that registers a callsite while a scoped subscriber is being installed cache "never"
//! for it, which dropped this test's events about once in two hundred runs. Alone in its process nothing races it.

use std::fmt::Debug;
use std::sync::{Arc, Mutex, PoisonError};

use tracing::Subscriber;
use tracing::field::{Field, Visit};
use tracing_subscriber::layer::{Context as LayerContext, Layer, SubscriberExt as _};
use vdp_core::{Config, Context};

trait Greeter: Send + Sync {
    fn greet(&self) -> String;
}

struct Hello(String);

impl Greeter for Hello {
    fn greet(&self) -> String {
        format!("hello {}", self.0)
    }
}

#[derive(Clone)]
struct Name(String);

#[derive(Default)]
struct FieldVisitor {
    milestone: Option<String>,
    subject: Option<String>,
    message: Option<String>,
}

impl Visit for FieldVisitor {
    fn record_str(&mut self, field: &Field, value: &str) {
        match field.name() {
            "milestone" => self.milestone = Some(value.to_owned()),
            "subject" => self.subject = Some(value.to_owned()),
            "message" => self.message = Some(value.to_owned()),
            _ => {}
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        if field.name() == "message" {
            self.message = Some(format!("{value:?}"));
        }
    }
}

type CapturedMilestones = Arc<Mutex<Vec<(tracing::Level, String, String, String)>>>;
struct MilestoneLayer(CapturedMilestones);

impl<S: Subscriber> Layer<S> for MilestoneLayer {
    fn on_event(&self, event: &tracing::Event<'_>, _ctx: LayerContext<'_, S>) {
        let mut visitor = FieldVisitor::default();
        event.record(&mut visitor);
        if let Some(milestone) = visitor.milestone {
            self.0.lock().unwrap_or_else(PoisonError::into_inner).push((
                *event.metadata().level(),
                milestone,
                visitor.subject.unwrap_or_default(),
                visitor.message.unwrap_or_default(),
            ));
        }
    }
}

#[test]
fn service_init_emits_structured_initialized_milestone_once() {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let subscriber = tracing_subscriber::registry().with(MilestoneLayer(Arc::clone(&captured)));
    let context = Context::builder(Config::default())
        .provide(|_| Ok(Name("vdp".into())))
        .provide(|ctx| {
            let name = ctx.service::<Name>()?;
            Ok(Arc::new(Hello(name.0)) as Arc<dyn Greeter>)
        })
        .build();

    tracing::subscriber::with_default(subscriber, || {
        let greeter = context.service::<Arc<dyn Greeter>>().unwrap();
        assert_eq!(greeter.greet(), "hello vdp");
        let _ = context.service::<Arc<dyn Greeter>>().unwrap();
    });

    let events = captured
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    assert_eq!(
        events,
        vec![
            (
                tracing::Level::DEBUG,
                "initialized".into(),
                "name".into(),
                "service initialized".into()
            ),
            (
                tracing::Level::DEBUG,
                "initialized".into(),
                "greeter".into(),
                "service initialized".into()
            ),
        ]
    );
}
