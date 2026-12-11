//! Shared probing helpers for the fuzz targets.
//!
//! `probe!(expr)` evaluates `expr` and formats the result with `{:?}` (and with `{}` as
//! well when it is a `Result` whose error implements `Display`), so that a panic in a
//! `Debug` or `Display` impl is found. Output goes to a bounded sink, never to memory.
#![allow(dead_code, unused_macros)]

use std::fmt::{self, Debug, Display, Write};

/// A `fmt::Write` sink that discards its input and stops after a size cap.
struct Sink(usize);

impl Write for Sink {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.0 += s.len();
        if self.0 > (1 << 20) {
            Err(fmt::Error)
        } else {
            Ok(())
        }
    }
}

fn debug<T: Debug + ?Sized>(value: &T) {
    let _ = write!(Sink(0), "{value:?}");
}

fn display<T: Display + ?Sized>(value: &T) {
    let _ = write!(Sink(0), "{value}");
}

pub struct Wrap<'a, T>(pub &'a T);

pub trait ViaResult {
    fn probe(&self);
}
impl<T: Debug, E: Debug + Display> ViaResult for Wrap<'_, Result<T, E>> {
    fn probe(&self) {
        match self.0 {
            Ok(value) => debug(value),
            Err(error) => {
                display(error);
                debug(error);
            }
        }
    }
}

pub trait ViaDebug {
    fn probe(&self);
}
impl<T: Debug> ViaDebug for &Wrap<'_, T> {
    fn probe(&self) {
        debug(self.0);
    }
}

/// Evaluates the expression, formats the value, and drops it.
macro_rules! probe {
    ($e:expr) => {{
        #[allow(unused_imports)]
        use $crate::common::{ViaDebug as _, ViaResult as _};
        let value = $e;
        (&$crate::common::Wrap(&value)).probe();
    }};
}

/// Evaluates the expression, formats the value, and hands the value back.
macro_rules! tap {
    ($e:expr) => {{
        #[allow(unused_imports)]
        use $crate::common::{ViaDebug as _, ViaResult as _};
        let value = $e;
        (&$crate::common::Wrap(&value)).probe();
        value
    }};
}

/// Formats only the error of a `Result` whose `Ok` type has no `Debug` impl.
pub fn probe_err<T, E: Debug + Display>(result: &Result<T, E>) {
    if let Err(error) = result {
        display(error);
        debug(error);
    }
}

/// Like `tap!`, for a `Result` whose `Ok` type is not `Debug`.
macro_rules! tap_err {
    ($e:expr) => {{
        let value = $e;
        $crate::common::probe_err(&value);
        value
    }};
}
