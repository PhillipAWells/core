//! A minimal executor for tests.

use std::future::Future;
use std::pin::{Pin, pin};
use std::task::{Context, Poll, Waker};

/// The poll budget of [`block_on`] and [`poll_interleaved`]: a future still pending after this
/// many polls makes them panic instead of hanging the test.
pub const MAX_POLLS: u64 = 10_000_000;

/// Drives `future` to completion on the current thread with a no-op waker.
///
/// The future is polled in a loop, so it must make progress on its own: futures that wait for a
/// real wake-up (timers, I/O, other threads) are not supported. Futures that are ready, or that
/// become ready after being polled a few times, work. The loop polls at most [`MAX_POLLS`] times;
/// [`block_on_bounded`] takes the budget as an argument.
///
/// # Panics
///
/// When the future is still pending after [`MAX_POLLS`] polls, with the message
/// `future did not complete after {MAX_POLLS} polls`.
///
/// ```
/// let value = pawells_common::testing::block_on(async { 1 + 2 });
/// assert_eq!(value, 3);
/// ```
#[track_caller]
pub fn block_on<F: Future>(future: F) -> F::Output {
    block_on_bounded(future, MAX_POLLS)
}

/// Drives `future` to completion like [`block_on`], polling it at most `max_polls` times.
///
/// # Panics
///
/// When the future is still pending after `max_polls` polls, with the message
/// `future did not complete after {max_polls} polls`.
///
/// ```
/// let value = pawells_common::testing::block_on_bounded(async { 7 }, 1);
/// assert_eq!(value, 7);
/// ```
#[track_caller]
pub fn block_on_bounded<F: Future>(future: F, max_polls: u64) -> F::Output {
    let mut future = pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    for _ in 0..max_polls {
        if let Poll::Ready(value) = future.as_mut().poll(&mut cx) {
            return value;
        }
        std::hint::spin_loop();
    }
    panic!("future did not complete after {max_polls} polls");
}

/// Polls a pinned future once with a no-op waker.
///
/// Use it to observe a single step, for example that a future is still pending.
///
/// ```
/// use std::pin::pin;
/// use std::task::Poll;
///
/// let mut future = pin!(async { 5 });
/// assert_eq!(pawells_common::testing::poll_once(future.as_mut()), Poll::Ready(5));
/// ```
pub fn poll_once<F: Future>(future: Pin<&mut F>) -> Poll<F::Output> {
    future.poll(&mut Context::from_waker(Waker::noop()))
}

/// Drives two futures to completion by polling them alternately, `a` first, and returns both
/// outputs.
///
/// Each round polls `a` once, then `b` once, skipping a future that has already finished, so
/// the interleaving is deterministic. The same no-progress caveat as [`block_on`] applies; the
/// loop runs at most [`MAX_POLLS`] rounds.
///
/// # Panics
///
/// When either future is still pending after [`MAX_POLLS`] rounds, with the message
/// `future did not complete after {MAX_POLLS} polls`.
///
/// ```
/// use std::cell::RefCell;
/// use pawells_common::testing::poll_interleaved;
///
/// struct YieldOnce(bool);
/// impl std::future::Future for YieldOnce {
///     type Output = ();
///     fn poll(mut self: std::pin::Pin<&mut Self>, _: &mut std::task::Context<'_>) -> std::task::Poll<()> {
///         if self.0 { std::task::Poll::Ready(()) } else { self.0 = true; std::task::Poll::Pending }
///     }
/// }
///
/// let log = RefCell::new(Vec::new());
/// let a = async { log.borrow_mut().push("a1"); YieldOnce(false).await; log.borrow_mut().push("a2"); };
/// let b = async { log.borrow_mut().push("b1"); YieldOnce(false).await; log.borrow_mut().push("b2"); };
/// poll_interleaved(a, b);
/// assert_eq!(*log.borrow(), ["a1", "b1", "a2", "b2"]);
/// ```
#[track_caller]
pub fn poll_interleaved<A, B>(a: A, b: B) -> (A::Output, B::Output)
where
    A: Future,
    B: Future,
{
    poll_interleaved_bounded(a, b, MAX_POLLS)
}

/// Drives two futures like [`poll_interleaved`], running at most `max_rounds` rounds.
///
/// # Panics
///
/// When either future is still pending after `max_rounds` rounds, with the message
/// `future did not complete after {max_rounds} polls`.
#[track_caller]
pub fn poll_interleaved_bounded<A, B>(a: A, b: B, max_rounds: u64) -> (A::Output, B::Output)
where
    A: Future,
    B: Future,
{
    let mut a = pin!(a);
    let mut b = pin!(b);
    let mut out_a = None;
    let mut out_b = None;
    let mut cx = Context::from_waker(Waker::noop());
    for _ in 0..max_rounds {
        if out_a.is_none()
            && let Poll::Ready(v) = a.as_mut().poll(&mut cx)
        {
            out_a = Some(v);
        }
        if out_b.is_none()
            && let Poll::Ready(v) = b.as_mut().poll(&mut cx)
        {
            out_b = Some(v);
        }
        match (out_a, out_b) {
            (Some(x), Some(y)) => return (x, y),
            (oa, ob) => {
                out_a = oa;
                out_b = ob;
            }
        }
        std::hint::spin_loop();
    }
    panic!("future did not complete after {max_rounds} polls");
}
