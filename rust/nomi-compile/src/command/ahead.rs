//! What a command makes of each of many files ahead of the one it is at.

use std::sync::mpsc::sync_channel;
use std::thread::{available_parallelism, scope, Builder};

use super::{Broken, STACK};

/// How many threads make things, at most. Each holds what it made until it is
/// taken, so that is how far ahead of `take` they get.
const THREADS: usize = 4;

/// Gives `take` each of `items` with what `make` makes of it, in order, until
/// `take` says no. The things are made on other threads while `take` is at the
/// ones before them. An error is of a thread that does not start or that broke
/// down.
pub fn ahead<T: Sync, M: Send>(
    items: &[T],
    make: impl Fn(&T) -> M + Sync,
    mut take: impl FnMut(&T, M) -> bool,
) -> Result<(), Broken> {
    // Half of the machine is left to what `take` does.
    let threads = available_parallelism().map_or(1, |x| x.get() / 2);
    let threads = threads.clamp(1, THREADS).min(items.len());
    scope(|scope| {
        let mut made = Vec::new();
        for first in 0..threads {
            let (give, given) = sync_channel(0);
            let make = &make;
            let work = move || {
                // It ends early when nothing takes them any more.
                let mut own = items.iter().skip(first).step_by(threads);
                let _ = own.try_for_each(|x| give.send(make(x)));
            };
            let thread = Builder::new().stack_size(STACK);
            let thread = thread.spawn_scoped(scope, work).map_err(Broken::Thread)?;
            made.push((given, thread));
        }
        for (at, item) in items.iter().enumerate() {
            let Ok(of) = made[at % threads].0.recv() else {
                return made
                    .swap_remove(at % threads)
                    .1
                    .join()
                    .map_err(|_| Broken::Panic);
            };
            if !take(item, of) {
                break;
            }
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn each_is_taken_in_order_and_none_is_made_far_ahead() {
        let (items, taken) = ((0..50).collect::<Vec<usize>>(), AtomicUsize::new(0));
        let make = |&x: &usize| {
            let at = taken.load(Ordering::SeqCst);
            assert!(x <= at + THREADS, "{x} is made when {at} are taken");
            x * 2
        };
        let mut all = Vec::new();
        let done = ahead(&items, make, |&x, made| {
            assert_eq!(made, x * 2);
            all.push(x);
            taken.fetch_add(1, Ordering::SeqCst);
            true
        });
        assert!(done.is_ok());
        assert_eq!(all, items);
    }

    #[test]
    fn it_ends_when_no_more_is_taken() {
        let made = AtomicUsize::new(0);
        let make = |_: &usize| made.fetch_add(1, Ordering::SeqCst);
        let items: Vec<usize> = (0..1000).collect();
        let done = ahead(&items, make, |&x, _| x < 3);
        assert!(done.is_ok());
        assert!(made.into_inner() <= 4 + THREADS);
        assert!(ahead(&[] as &[usize], |x| *x, |_, _| false).is_ok());
    }

    #[test]
    fn one_that_breaks_down_is_an_error() {
        let make = |&x: &usize| match x {
            2 => panic!("on purpose"),
            x => x,
        };
        let mut all = Vec::new();
        let done = ahead(&[0, 1, 2, 3], make, |&x, _| {
            all.push(x);
            true
        });
        assert!(matches!(done, Err(Broken::Panic)));
        assert_eq!(all, [0, 1]);
    }
}
