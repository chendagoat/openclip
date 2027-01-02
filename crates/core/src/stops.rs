//! Lets a test end openclip between any two writes, as if the computer had gone off.

#[cfg(not(test))]
#[inline(always)]
pub(crate) fn here() {}

#[cfg(test)]
pub(crate) use counting::{after, here};

#[cfg(test)]
mod counting {
    use std::cell::Cell;

    thread_local!(static LEFT: Cell<Option<u32>> = const { Cell::new(None) });

    pub(crate) fn here() {
        LEFT.with(|left| match left.get() {
            Some(0) => {
                left.set(None);
                std::panic::resume_unwind(Box::new("stopped")); // without a message on the screen
            }
            Some(n) => left.set(Some(n - 1)),
            None => {}
        });
    }

    /// Runs `f` up to the write with this number. Returns whether it got to the end before that.
    pub(crate) fn after(writes: u32, f: impl FnOnce()) -> bool {
        LEFT.set(Some(writes));
        let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
        LEFT.set(None);
        match ended {
            Ok(()) => true,
            Err(e) if e.downcast_ref() == Some(&"stopped") => false,
            Err(e) => std::panic::resume_unwind(e),
        }
    }
}
