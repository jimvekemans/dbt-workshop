use std::any::{Any, TypeId, type_name};
use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, ThreadId};

use thiserror::Error;

use crate::{Config, CoreError, Environment, ProjectLayout, Runner};

/// A service could not be created (or was never registered).
#[derive(Debug, Clone, Error)]
#[error("{service}: {message}")]
pub struct ServiceError {
    pub service: String,
    pub message: String,
}

impl ServiceError {
    /// Creates an error for `service` with `message`.
    pub fn new(service: impl Into<String>, message: impl fmt::Display) -> Self {
        Self {
            service: service.into(),
            message: message.to_string(),
        }
    }

    fn of<T>(message: impl fmt::Display) -> Self {
        Self::new(short_type_name::<T>(), message)
    }
}

type AnyValue = Arc<dyn Any + Send + Sync>;
type Factory = Box<dyn Fn(&Context) -> Result<AnyValue, ServiceError> + Send + Sync>;

enum SlotState {
    Empty,
    /// The factory runs on this thread.
    Initialising(ThreadId),
    Ready(AnyValue),
    Failed(ServiceError),
}

struct Slot {
    name: String,
    factory: Factory,
    state: Mutex<SlotState>,
    /// Signalled whenever the state leaves `Initialising`.
    settled: Condvar,
}

/// Which thread waits for which: `waiter -> (owner, service)` while `waiter` waits for the service `owner` is
/// creating. A thread that would wait for a thread that (through others) waits for it is in a cycle and gets an error
/// instead of a deadlock.
#[derive(Default)]
struct Waits(Mutex<HashMap<ThreadId, (ThreadId, TypeId)>>);

impl Waits {
    fn lock(&self) -> MutexGuard<'_, HashMap<ThreadId, (ThreadId, TypeId)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Records that `waiter` waits for `owner` to create `service`; `false` (nothing recorded) when `owner` already
    /// waits, directly or through other threads, for `waiter`.
    fn start(&self, waiter: ThreadId, owner: ThreadId, service: TypeId) -> bool {
        let mut waits = self.lock();
        let mut current = Some(owner);
        for _ in 0..=waits.len() {
            match current {
                Some(thread) if thread == waiter => return false,
                Some(thread) => current = waits.get(&thread).map(|(next, _)| *next),
                None => break,
            }
        }
        waits.insert(waiter, (owner, service));
        true
    }

    fn stop(&self, waiter: ThreadId) {
        self.lock().remove(&waiter);
    }

    /// `service` settled: nobody waits for it any more.
    fn settled(&self, service: TypeId) {
        self.lock()
            .retain(|_, (_, waited_for)| *waited_for != service);
    }
}

/// The creation of one service by the current thread. It settles the slot: [`Creation::finish`] with the result, or,
/// when the factory unwinds, back to `Empty` (the next request runs the factory again), waking every waiter.
struct Creation<'a> {
    context: &'a Context,
    service: TypeId,
    slot: &'a Slot,
    finished: bool,
}

impl Creation<'_> {
    fn settle(&self, state: SlotState) {
        let mut current = lock(self.slot);
        *current = state;
        self.context.waits.settled(self.service);
        drop(current);
        self.slot.settled.notify_all();
    }

    fn finish(mut self, state: SlotState) {
        self.finished = true;
        self.settle(state);
    }
}

impl Drop for Creation<'_> {
    fn drop(&mut self) {
        if !self.finished {
            self.settle(SlotState::Empty);
        }
    }
}

/// What every module command receives: the environment, the project, the configuration and lazily created
/// shared services.
///
/// Services are keyed by type, usually a trait object handle such as `Arc<dyn SecretProvider>`. The composition
/// root registers a factory per service with [`ContextBuilder::provide`]; the first [`Context::service`] call
/// runs it (factories may ask the context for other services) and every later call returns the same value. A
/// failure is remembered too, so a broken Vault is reported once, not retried by every module.
pub struct Context {
    environment: Environment,
    project: Option<ProjectLayout>,
    cwd: PathBuf,
    config: Config,
    runner: Runner,
    slots: HashMap<TypeId, Slot>,
    waits: Waits,
}

impl fmt::Debug for Context {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Context")
            .field("environment", &self.environment)
            .field("project", &self.project)
            .field("cwd", &self.cwd)
            .field("services", &self.slots.len())
            .finish_non_exhaustive()
    }
}

impl Context {
    /// Starts a context on `config`: the default environment, no project, the current directory and not in CI.
    pub fn builder(config: Config) -> ContextBuilder {
        ContextBuilder {
            context: Self {
                environment: config.core.default_environment,
                project: None,
                cwd: PathBuf::from("."),
                config,
                runner: Runner::Local,
                slots: HashMap::new(),
                waits: Waits::default(),
            },
        }
    }

    /// The environment commands run against.
    pub const fn environment(&self) -> Environment {
        self.environment
    }

    /// The merged configuration.
    pub const fn config(&self) -> &Config {
        &self.config
    }

    /// The working directory.
    pub fn cwd(&self) -> &Path {
        &self.cwd
    }

    /// Where the process runs (set by the composition root, usually [`Runner::detect`]).
    pub const fn runner(&self) -> Runner {
        self.runner
    }

    /// Whether this runs in GitLab CI ([`Runner::Ci`]).
    pub const fn in_ci(&self) -> bool {
        self.runner.is_ci()
    }

    /// The dbt project, or an error naming where it was looked for.
    ///
    /// # Errors
    ///
    /// [`CoreError::NoProject`] when no dbt project was found at or above the working directory.
    pub fn project(&self) -> Result<&ProjectLayout, CoreError> {
        self.project
            .as_ref()
            .ok_or_else(|| CoreError::NoProject(self.cwd.clone()))
    }

    /// The dbt project, if one was found.
    pub const fn project_opt(&self) -> Option<&ProjectLayout> {
        self.project.as_ref()
    }

    /// The directory with the organisation's CA certificates.
    pub fn assets_dir(&self) -> PathBuf {
        self.config
            .core
            .resolve_assets_dir(self.project.as_ref().map(|p| p.root.as_path()), self.runner)
    }

    /// The SingleStore CA certificate of the current environment (`VDP_SSL_CA`); `None` when `ca_certificate` is empty
    /// (no TLS, as in a local stack).
    pub fn ca_certificate(&self) -> Option<PathBuf> {
        let name = self.config.environment(self.environment).ca_certificate;
        (!name.trim().is_empty()).then(|| self.assets_dir().join(name))
    }

    /// The Vault CA certificate of the current environment: `vault_ca_certificate`, else `ca_certificate`
    /// ([`crate::EnvironmentSettings::vault_ca_file`]); `None` when both are empty.
    pub fn vault_ca_certificate(&self) -> Option<PathBuf> {
        let settings = self.config.environment(self.environment);
        let name = settings.vault_ca_file();
        (!name.trim().is_empty()).then(|| self.assets_dir().join(name))
    }

    /// The shared service of type `T`, created on first use.
    ///
    /// # Errors
    ///
    /// [`ServiceError`] when no provider for `T` is registered, when its factory failed (the failure is cached and returned
    /// again on later calls), or when the services depend on each other in a cycle.
    ///
    /// A thread asking for a service another thread is creating waits for that result. A factory that panics leaves
    /// the service uncreated: the next request runs it again.
    pub fn service<T: Any + Send + Sync + Clone>(&self) -> Result<T, ServiceError> {
        let service = TypeId::of::<T>();
        let slot = self.slots.get(&service).ok_or_else(|| {
            ServiceError::of::<T>("not available in this build or command (no provider registered)")
        })?;
        let me = thread::current().id();
        let cycle = || ServiceError::of::<T>("dependency cycle between services");
        let mut state = lock(slot);
        loop {
            match &*state {
                SlotState::Ready(value) => return Ok(downcast::<T>(value)),
                SlotState::Failed(error) => return Err(error.clone()),
                SlotState::Initialising(owner) if *owner == me => return Err(cycle()),
                SlotState::Initialising(owner) => {
                    if !self.waits.start(me, *owner, service) {
                        return Err(cycle());
                    }
                    state = slot
                        .settled
                        .wait(state)
                        .unwrap_or_else(PoisonError::into_inner);
                    self.waits.stop(me);
                }
                SlotState::Empty => {
                    *state = SlotState::Initialising(me);
                    break;
                }
            }
        }
        // The lock is released while the factory runs, so it can resolve other services.
        drop(state);
        let creation = Creation {
            context: self,
            service,
            slot,
            finished: false,
        };
        match (slot.factory)(self) {
            Ok(value) => {
                let typed = downcast::<T>(&value);
                creation.finish(SlotState::Ready(value));
                crate::milestone::initialized_debug(&slot.name, "service initialized");
                Ok(typed)
            }
            Err(error) => {
                creation.finish(SlotState::Failed(error.clone()));
                Err(error)
            }
        }
    }

    /// Whether a provider for `T` is registered (without creating it).
    pub fn has_service<T: Any>(&self) -> bool {
        self.slots.contains_key(&TypeId::of::<T>())
    }
}

fn lock(slot: &Slot) -> MutexGuard<'_, SlotState> {
    slot.state.lock().unwrap_or_else(PoisonError::into_inner)
}

fn downcast<T: Any + Clone>(value: &AnyValue) -> T {
    value
        .downcast_ref::<T>()
        .expect("slots are keyed by the type they hold")
        .clone()
}

fn short_type_name<T>() -> String {
    // `alloc::sync::Arc<dyn vdp_secrets::SecretProvider>` becomes `Arc<dyn SecretProvider>`.
    let full = type_name::<T>();
    let mut out = String::with_capacity(full.len());
    let mut word = String::new();
    for c in full.chars().chain(std::iter::once(' ')) {
        if c.is_alphanumeric() || c == '_' || c == ':' {
            word.push(c);
        } else {
            out.push_str(word.rsplit("::").next().unwrap_or(&word));
            word.clear();
            out.push(c);
        }
    }
    out.trim_end().to_owned()
}

fn human_service_name<T>() -> String {
    let short = short_type_name::<T>();
    let ident = short
        .trim_end_matches('>')
        .split(['<', ':', ' '])
        .rfind(|part| !part.is_empty() && *part != "dyn")
        .unwrap_or("service");
    let mut human = String::with_capacity(ident.len() + 4);
    let mut prev_lower_or_digit = false;
    for ch in ident.chars() {
        if ch == '_' {
            if !human.is_empty() && !human.ends_with(' ') {
                human.push(' ');
            }
            prev_lower_or_digit = false;
            continue;
        }
        if ch.is_uppercase() && prev_lower_or_digit {
            human.push(' ');
        }
        for lower in ch.to_lowercase() {
            human.push(lower);
        }
        prev_lower_or_digit = ch.is_lowercase() || ch.is_ascii_digit();
    }
    if human.is_empty() {
        "service".into()
    } else {
        human
    }
}

/// Assembles a [`Context`].
#[derive(Debug)]
pub struct ContextBuilder {
    context: Context,
}

impl ContextBuilder {
    /// Sets the environment.
    #[must_use]
    pub fn environment(mut self, environment: Environment) -> Self {
        self.context.environment = environment;
        self
    }

    /// Sets the dbt project (`None`: no project).
    #[must_use]
    pub fn project(mut self, project: Option<ProjectLayout>) -> Self {
        self.context.project = project;
        self
    }

    /// Sets the working directory.
    #[must_use]
    pub fn cwd(mut self, cwd: PathBuf) -> Self {
        self.context.cwd = cwd;
        self
    }

    /// Sets where the process runs (default [`Runner::Local`]; the composition root passes [`Runner::detect`]).
    #[must_use]
    pub const fn runner(mut self, runner: Runner) -> Self {
        self.context.runner = runner;
        self
    }

    /// Registers the factory for service `T` with a human-readable default name, replacing an earlier one.
    #[must_use]
    pub fn provide<T, F>(self, factory: F) -> Self
    where
        T: Any + Send + Sync + Clone,
        F: Fn(&Context) -> Result<T, ServiceError> + Send + Sync + 'static,
    {
        self.provide_named(human_service_name::<T>(), factory)
    }

    /// Registers the factory for service `T` under `name` (reported in init milestones), replacing an earlier one.
    #[must_use]
    pub fn provide_named<T, F>(mut self, name: impl Into<String>, factory: F) -> Self
    where
        T: Any + Send + Sync + Clone,
        F: Fn(&Context) -> Result<T, ServiceError> + Send + Sync + 'static,
    {
        let factory: Factory =
            Box::new(move |ctx| factory(ctx).map(|value| Arc::new(value) as AnyValue));
        self.context.slots.insert(
            TypeId::of::<T>(),
            Slot {
                name: name.into(),
                factory,
                state: Mutex::new(SlotState::Empty),
                settled: Condvar::new(),
            },
        );
        self
    }

    /// Registers a ready-made value for service `T` (tests, or values computed up front).
    #[must_use]
    pub fn provide_value<T: Any + Send + Sync + Clone>(self, value: T) -> Self {
        self.provide(move |_| Ok(value.clone()))
    }

    /// Registers a ready-made value for service `T` under `name`.
    #[must_use]
    pub fn provide_value_named<T: Any + Send + Sync + Clone>(
        self,
        name: impl Into<String>,
        value: T,
    ) -> Self {
        self.provide_named(name, move |_| Ok(value.clone()))
    }

    /// Finishes the context.
    pub fn build(self) -> Context {
        self.context
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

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

    #[test]
    fn services_are_created_once_and_can_depend_on_each_other() {
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let context = Context::builder(Config::default())
            .provide(|_| Ok(Name("vdp".into())))
            .provide(move |ctx| {
                counter.fetch_add(1, Ordering::SeqCst);
                let name = ctx.service::<Name>()?;
                Ok(Arc::new(Hello(name.0)) as Arc<dyn Greeter>)
            })
            .build();
        for _ in 0..3 {
            assert_eq!(
                context.service::<Arc<dyn Greeter>>().unwrap().greet(),
                "hello vdp"
            );
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn missing_and_failing_services_name_themselves() {
        let context = Context::builder(Config::default())
            .provide(|_| Err::<Name, _>(ServiceError::new("vault", "unreachable")))
            .build();
        let missing = context.service::<Arc<dyn Greeter>>().err().unwrap();
        assert!(
            missing.to_string().starts_with("Arc<dyn Greeter>:"),
            "{missing}"
        );
        assert_eq!(
            context.service::<Name>().err().unwrap().to_string(),
            "vault: unreachable"
        );
    }

    /// `ca_certificate()` is the SingleStore CA, `vault_ca_certificate()` the Vault one: different for `CBT`, the same
    /// file elsewhere, and both `None` when nothing is configured.
    #[test]
    fn the_vault_ca_and_the_database_ca_are_resolved_separately() {
        let assets = PathBuf::from("/assets");
        let config = Config::from_documents(vec![(
            "test.toml".into(),
            format!(
                "[core]\nassets_dir = {:?}\n[environments.qa-1]\nca_certificate = \"\"\n",
                assets.display().to_string()
            )
            .parse()
            .unwrap(),
        )])
        .unwrap();
        let qa = config.environment_named("qa-1").unwrap();
        let context = |env| Context::builder(config.clone()).environment(env).build();

        let cbt = context(Environment::CBT);
        assert_eq!(
            cbt.ca_certificate(),
            Some(assets.join("root_intermediate_nonprod.cert"))
        );
        assert_eq!(
            cbt.vault_ca_certificate(),
            Some(assets.join("root_intermediate_prod.cert"))
        );
        for env in [Environment::LDV, Environment::PRD] {
            let ctx = context(env);
            assert_eq!(ctx.vault_ca_certificate(), ctx.ca_certificate(), "{env}");
            assert!(ctx.ca_certificate().is_some(), "{env}");
        }
        let qa = context(qa);
        assert_eq!(qa.ca_certificate(), None);
        assert_eq!(qa.vault_ca_certificate(), None);
    }

    #[test]
    fn cycles_are_reported_instead_of_deadlocking() {
        let context = Context::builder(Config::default())
            .provide(Context::service::<Name>)
            .build();
        let error = context.service::<Name>().err().unwrap();
        assert!(error.to_string().contains("cycle"), "{error}");
    }

    /// A second thread asking for a service another thread is creating waits for it instead of seeing a "cycle".
    #[test]
    fn a_second_thread_waits_for_a_service_being_created() {
        use std::sync::mpsc;
        use std::time::Duration;

        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let (entered_tx, entered_rx) = mpsc::channel::<()>();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let entered_tx = Mutex::new(entered_tx);
        let release_rx = Mutex::new(release_rx);
        let context = Context::builder(Config::default())
            .provide(move |_| {
                counter.fetch_add(1, Ordering::SeqCst);
                entered_tx.lock().unwrap().send(()).unwrap();
                release_rx.lock().unwrap().recv().unwrap();
                Ok(Name("vdp".into()))
            })
            .build();
        std::thread::scope(|scope| {
            let first = scope.spawn(|| context.service::<Name>().map(|n| n.0));
            entered_rx.recv().unwrap();
            let (done_tx, done_rx) = mpsc::channel();
            let context = &context;
            let second = scope.spawn(move || {
                let result = context.service::<Name>().map(|n| n.0);
                done_tx.send(()).unwrap();
                result
            });
            // While the first thread is inside the factory, the second one must not return.
            let early = done_rx.recv_timeout(Duration::from_millis(200)).is_ok();
            release_tx.send(()).unwrap();
            let first = first.join().unwrap();
            let second = second.join().unwrap();
            assert!(!early, "the second thread returned early: {second:?}");
            assert_eq!(first.unwrap(), "vdp");
            assert_eq!(second.unwrap(), "vdp");
        });
        assert_eq!(calls.load(Ordering::SeqCst), 1, "created once");
    }

    /// Two threads that each create one service of a cycle get a cycle error instead of waiting for each other.
    #[test]
    fn a_cycle_across_threads_is_reported_instead_of_deadlocking() {
        use std::sync::Barrier;

        #[derive(Clone, Debug)]
        struct Other;
        let barrier = Arc::new(Barrier::new(2));
        let (b1, b2) = (barrier.clone(), barrier);
        let context = Context::builder(Config::default())
            .provide(move |ctx| {
                b1.wait();
                ctx.service::<Other>().map(|_| Name("x".into()))
            })
            .provide(move |ctx| {
                b2.wait();
                ctx.service::<Name>().map(|_| Other)
            })
            .build();
        std::thread::scope(|scope| {
            let name = scope.spawn(|| context.service::<Name>().err());
            let other = scope.spawn(|| context.service::<Other>().err());
            let name = name.join().unwrap().expect("an error");
            let other = other.join().unwrap().expect("an error");
            assert!(name.to_string().contains("cycle"), "{name}");
            assert!(other.to_string().contains("cycle"), "{other}");
        });
    }

    /// A factory that panics leaves the slot empty: the next request runs the factory again.
    #[test]
    fn a_panicking_factory_does_not_leave_the_service_initialising() {
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let context = Context::builder(Config::default())
            .provide(move |_| {
                assert!(
                    counter.fetch_add(1, Ordering::SeqCst) > 0,
                    "first call panics"
                );
                Ok(Name("vdp".into()))
            })
            .build();
        let panicked =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| context.service::<Name>()));
        assert!(panicked.is_err());
        assert_eq!(context.service::<Name>().unwrap().0, "vdp");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }
}
