// Stops reading or writing a text that takes too much memory, or for longer than anyone waits.
// Only `within` sets limits: without them nothing here takes part.

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::ptr;
use std::rc::Rc;

use crate::js::Regex;

// Bytes between two looks at the time, of which each charge counts at least 1 in 64.
const LOOK_EVERY: usize = 64 * 1024;

// Bytes from which a text to search is long.
const LONG: usize = 64 * 1024;

// How far work on a text may go.
#[derive(Clone)]
pub struct Limits {
    // Most bytes it may hold at once, by an estimate on the high side.
    pub memory: usize,
    pub goes_on: Rc<dyn Fn() -> bool>,
}

// Why work on a text ended early.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stopped {
    TooLarge,
    // `goes_on` said so.
    Ended,
}

struct Meter {
    limits: Limits,
    held: usize,
    // Of `held`, what goes with the work in `briefly`.
    brief: usize,
    unlooked: usize,
    // Copies of the built-in patterns, by where those are, for searches of long texts.
    regexes: HashMap<*const Regex, Rc<Regex>>,
}

thread_local! {
    static METER: RefCell<Option<Meter>> = const { RefCell::new(None) };
}

// `work` within `limits`.
pub(crate) fn within<T>(limits: &Limits, work: impl FnOnce() -> T) -> Result<T, Stopped> {
    let meter = Meter {
        limits: limits.clone(),
        held: 0,
        brief: 0,
        unlooked: 0,
        regexes: HashMap::new(),
    };
    let before = METER.replace(Some(meter));
    let done = catch_unwind(AssertUnwindSafe(work));
    METER.set(before);
    done.or_else(
        |thrown: Box<dyn Any + Send>| match thrown.downcast::<Stopped>() {
            Ok(stopped) => Err(*stopped),
            Err(thrown) => resume_unwind(thrown),
        },
    )
}

// Counts `bytes` as held. Past a limit it unwinds to `within`, as that ends work at any depth.
pub(crate) fn charge(bytes: usize) {
    let stopped = METER.with_borrow_mut(|meter| {
        let meter = meter.as_mut()?;
        meter.held = meter.held.saturating_add(bytes);
        meter.unlooked += bytes.max(LOOK_EVERY / 64);
        if meter.held > meter.limits.memory {
            return Some(Stopped::TooLarge);
        }
        if meter.unlooked < LOOK_EVERY {
            return None;
        }
        meter.unlooked = 0;
        (!(meter.limits.goes_on)()).then_some(Stopped::Ended)
    });
    if let Some(stopped) = stopped {
        resume_unwind(Box::new(stopped));
    }
}

// `charge` for what lasts only as long as the innermost `briefly`.
pub(crate) fn charge_brief(bytes: usize) {
    charge(bytes);
    METER.with_borrow_mut(|meter| {
        if let Some(meter) = meter {
            meter.brief += bytes;
        }
    });
}

// `work`, at whose end what `charge_brief` counted in it is held no more.
pub(crate) fn briefly<T>(work: impl FnOnce() -> T) -> T {
    let brief = || METER.with_borrow(|meter| meter.as_ref().map_or(0, |meter| meter.brief));
    let before = brief();
    let done = work();
    release(brief() - before);
    METER.with_borrow_mut(|meter| {
        if let Some(meter) = meter {
            meter.brief = before;
        }
    });
    done
}

// Counts `bytes` as held no more.
pub(crate) fn release(bytes: usize) {
    METER.with_borrow_mut(|meter| {
        if let Some(meter) = meter {
            meter.held = meter.held.saturating_sub(bytes);
        }
    });
}

// A `find` in a text of `length` bytes. A regex keeps for good all it held for its longest match,
// on each thread, so within limits a long text is searched with a copy, let go at the end.
pub(crate) fn search<T>(regex: &Regex, length: usize, find: impl FnOnce(&Regex) -> T) -> T {
    if length <= LONG {
        return find(regex);
    }
    let copy = METER.with_borrow_mut(|meter| {
        let regexes = &mut meter.as_mut()?.regexes;
        let copy = regexes
            .entry(ptr::from_ref(regex))
            .or_insert_with(|| Rc::new(regex.copy()));
        Some(Rc::clone(copy))
    });
    find(copy.as_deref().unwrap_or(regex))
}

// Lets go of the copy of `regex` once it found `length` bytes, if those are many.
pub(crate) fn found(regex: &Regex, length: usize) {
    if length > LONG {
        METER.with_borrow_mut(|meter| {
            if let Some(meter) = meter {
                meter.regexes.remove(&ptr::from_ref(regex));
            }
        });
    }
}

pub(crate) fn held() -> usize {
    METER.with_borrow(|meter| meter.as_ref().map_or(0, |meter| meter.held))
}

// Counts `bytes` as all that is held.
pub(crate) fn hold_only(bytes: usize) {
    METER.with_borrow_mut(|meter| {
        if let Some(meter) = meter {
            meter.held = bytes;
        }
    });
}
