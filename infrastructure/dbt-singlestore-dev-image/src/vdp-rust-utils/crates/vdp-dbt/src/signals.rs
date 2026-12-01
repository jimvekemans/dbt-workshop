//! Signals while dbt runs.
//!
//! While a dbt child runs, SIGINT, SIGTERM, SIGHUP and SIGQUIT do not stop this process; they are forwarded to dbt,
//! which is what a scheduler, `docker kill` or `kill <pid>` mean when they signal the wrapper's pid only. SIGINT is
//! the signal dbt handles gracefully (it cancels the statements running in the warehouse).
//!
//! A Ctrl-C in a terminal is not forwarded: the terminal sends SIGINT to the whole foreground process group, dbt
//! included, so forwarding it would signal dbt twice. The kernel marks such a signal (`si_code` `SI_KERNEL`), while
//! one sent by a process with `kill`, `sigqueue` or `tgkill` carries a code of 0 or below. SIGTERM, SIGHUP and SIGQUIT
//! are forwarded whatever their origin, as before.
//!
//! When no dbt runs any more, the four signals have their default action again (they stop this process):
//! signal-hook never restores the previous disposition when its handlers are removed, so a conditional default
//! action stays registered for the rest of the process and is switched on whenever no run is active.

use std::io;
use std::process::{Child, ExitStatus};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use nix::sys::signal::{Signal, kill};
use signal_hook::consts::{SIGHUP, SIGINT, SIGQUIT, SIGTERM};
use signal_hook::iterator::exfiltrator::WithRawSiginfo;
use signal_hook::iterator::{Handle, SignalsInfo};

use crate::DbtError;
use crate::engine::pid_of;

const FORWARDED: [i32; 4] = [SIGINT, SIGTERM, SIGHUP, SIGQUIT];

/// How often the run checks whether dbt has ended.
const POLL: Duration = Duration::from_millis(20);

/// Whether a signal reaches dbt: SIGINT only when a process sent it (the terminal already sent it to dbt), the
/// others always.
pub(crate) const fn forwards(signal: i32, origin: Origin) -> bool {
    signal != SIGINT || matches!(origin, Origin::Process)
}

/// Who sent a signal, from `siginfo_t.si_code`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Origin {
    /// `kill`, `sigqueue`, `tgkill`, ...: `si_code` is `SI_USER` (0) or a negative `SI_*` code.
    Process,
    /// The kernel, for example the terminal driver on Ctrl-C (`SI_KERNEL`, 0x80).
    Kernel,
}

impl Origin {
    pub(crate) const fn from_code(si_code: i32) -> Self {
        // Outside Linux `si_code` is not reliable for this (macOS leaves it 0 for every signal): treat every
        // SIGINT as the terminal's, as the wrapper always did.
        if cfg!(target_os = "linux") && si_code <= 0 {
            Self::Process
        } else {
            Self::Kernel
        }
    }
}

/// The process-wide part: how many runs are active, and the flag that switches the default action on.
struct Idle {
    active_runs: Mutex<usize>,
    default_action: Arc<AtomicBool>,
}

static IDLE: OnceLock<Result<Idle, String>> = OnceLock::new();

fn idle() -> Result<&'static Idle, DbtError> {
    IDLE.get_or_init(|| {
        let default_action = Arc::new(AtomicBool::new(true));
        for signal in FORWARDED {
            signal_hook::flag::register_conditional_default(signal, Arc::clone(&default_action))
                .map_err(|e| e.to_string())?;
        }
        Ok(Idle {
            active_runs: Mutex::new(0),
            default_action,
        })
    })
    .as_ref()
    .map_err(|e| DbtError::Signals(e.clone()))
}

impl Idle {
    fn runs(&self) -> MutexGuard<'_, usize> {
        self.active_runs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn enter(&self) {
        let mut runs = self.runs();
        *runs += 1;
        self.default_action.store(false, Ordering::SeqCst);
    }

    fn leave(&self) {
        let mut runs = self.runs();
        *runs = runs.saturating_sub(1);
        if *runs == 0 {
            self.default_action.store(true, Ordering::SeqCst);
        }
    }
}

/// The signal handling of one run: started before dbt, ended when dbt has been waited for.
pub(crate) struct Forwarding {
    idle: &'static Idle,
    signals: Option<SignalsInfo<WithRawSiginfo>>,
    handle: Handle,
}

impl Forwarding {
    /// Takes over the four signals for one run.
    pub(crate) fn start() -> Result<Self, DbtError> {
        let idle = idle()?;
        let signals = SignalsInfo::<WithRawSiginfo>::new(FORWARDED)
            .map_err(|e| DbtError::Signals(e.to_string()))?;
        idle.enter();
        let handle = signals.handle();
        Ok(Self {
            idle,
            signals: Some(signals),
            handle,
        })
    }

    /// Waits for `child`, forwarding signals to it until it has ended.
    ///
    /// The child is reaped only while the forwarder cannot signal: after that its pid may belong to another process.
    pub(crate) fn wait(mut self, child: &mut Child) -> io::Result<ExitStatus> {
        let reaped = Arc::new(Mutex::new(false));
        let forwarder = self
            .signals
            .take()
            .map(|signals| forward(signals, child, Arc::clone(&reaped)));
        let status = loop {
            let mut reaped = reaped.lock().unwrap_or_else(PoisonError::into_inner);
            match child.try_wait() {
                Ok(Some(status)) => {
                    *reaped = true;
                    break Ok(status);
                }
                Ok(None) => {}
                Err(error) => {
                    *reaped = true;
                    break Err(error);
                }
            }
            drop(reaped);
            std::thread::sleep(POLL);
        };
        self.handle.close();
        if let Some(forwarder) = forwarder {
            let _ = forwarder.join();
        }
        status
    }
}

impl Drop for Forwarding {
    fn drop(&mut self) {
        self.handle.close();
        self.idle.leave();
    }
}

fn forward(
    mut signals: SignalsInfo<WithRawSiginfo>,
    child: &Child,
    reaped: Arc<Mutex<bool>>,
) -> JoinHandle<()> {
    let pid = pid_of(child);
    std::thread::spawn(move || {
        for info in signals.forever() {
            let origin = Origin::from_code(info.si_code);
            if !forwards(info.si_signo, origin) {
                continue;
            }
            let (Some(pid), Ok(signal)) = (pid, Signal::try_from(info.si_signo)) else {
                continue;
            };
            let reaped = reaped.lock().unwrap_or_else(PoisonError::into_inner);
            if !*reaped {
                let _ = kill(pid, signal);
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_terminal_ctrl_c_is_not_forwarded_a_kill_is() {
        const SI_USER: i32 = 0;
        const SI_KERNEL: i32 = 0x80;
        const SI_QUEUE: i32 = -1;
        const SI_TKILL: i32 = -6;
        let int = |code| forwards(SIGINT, Origin::from_code(code));
        assert!(int(SI_USER) && int(SI_QUEUE) && int(SI_TKILL));
        assert!(
            !int(SI_KERNEL),
            "Ctrl-C already reached dbt from the terminal"
        );
        assert!(forwards(SIGTERM, Origin::Kernel) && forwards(SIGHUP, Origin::Process));
    }
}
