use std::fmt::Debug;
use std::panic::Location;

use crate::collector::Collector;
use crate::entry::Message;

/// Shows a value in the debug bar's messages tab, under a label. Does nothing when the bar is off.
///
/// ```
/// debugbar::message("cart total", 4200);
/// ```
#[track_caller]
pub fn message(label: impl Into<String>, value: impl Debug) {
    let location = Location::caller();

    record(|| (label.into(), None), &value, location.file(), location.line());
}

/// Shows an expression and its value in the debug bar's messages tab, then gives the value back,
/// like `dbg!`. Does nothing more than evaluate the expression when the bar is off.
///
/// ```
/// let total = debugbar::dump!(40 + 2);
/// assert_eq!(total, 42);
/// ```
#[macro_export]
macro_rules! dump {
    ($value:expr $(,)?) => {
        match $value {
            value => {
                $crate::__dump(stringify!($value), &value, file!(), line!());
                value
            }
        }
    };
}

#[doc(hidden)]
pub fn __dump<T: Debug>(expression: &str, value: &T, file: &str, line: u32) {
    record(
        || (expression.to_owned(), Some(std::any::type_name::<T>().to_owned())),
        value,
        file,
        line,
    );
}

fn record(describe: impl FnOnce() -> (String, Option<String>), value: &dyn Debug, file: &str, line: u32) {
    let _uncounted = crate::profile::pause_counting();
    let Some(collector) = Collector::of_current() else {
        return;
    };
    let (label, type_name) = describe();

    collector.add_message(Message {
        label,
        type_name,
        value: format!("{value:#?}"),
        location: format!("{file}:{line}"),
        at_ms: collector.elapsed_ms(),
    });
}

pub(crate) fn record_error(error: &laravel::Error) {
    let Some(collector) = Collector::of_current() else {
        return;
    };

    collector.add_exception(crate::entry::Exception {
        message: error.to_string(),
        status: error.status().as_u16(),
        chain: error.chain().map(ToString::to_string).collect(),
        location: error.location().map(ToString::to_string),
        at_ms: collector.elapsed_ms(),
    });
}
