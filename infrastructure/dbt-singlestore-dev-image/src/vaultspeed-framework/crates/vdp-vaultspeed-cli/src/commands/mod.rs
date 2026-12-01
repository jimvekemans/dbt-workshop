//! The commands this binary adds to `vdp`'s.

use std::io::{self, ErrorKind, Write as _};

pub mod history;
pub mod vaultspeed;

/// Writes `text` to stdout, returning `Ok(false)` instead of erroring when a downstream reader
/// (such as `head`) closes the pipe early.
pub(crate) fn write_stdout(text: &str) -> io::Result<bool> {
    let mut out = io::stdout().lock();
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == ErrorKind::BrokenPipe => Ok(false),
        Err(error) => Err(error),
    }
}
