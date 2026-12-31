/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

//! The generic progress + cancellation plumbing for background operations
//! (ticket #014), built once here and reused by every later flow (#015's
//! migration copy, #017's packages page, #018's wizard).
//!
//! The old GUI ran long operations through Tauri's per-call async channels:
//! an `{channel}:progress` stream, a `{channel}:finished` message, and a
//! `{channel}:cancel` event that aborted the tokio task
//! (`vrc-get-gui/src/commands/async_command.rs`). GPUI has no per-call
//! channels, so the spec (001 decision #3) maps the same lifecycle onto a
//! task spawned on the shared tokio runtime whose events ride an mpsc
//! channel the view drains on the main thread — the pattern
//! [`crate::projects_view::ProjectsView`] already uses for its core
//! listeners.
//!
//! Cancellation is two-fold, mirroring the old GUI:
//! - **cooperative**: the operation's future holds a [`CancelToken`] and
//!   checks it at its await points (the plumbing hands the token to the
//!   caller, never consumes it);
//! - **hard**: [`TrackedOperation::cancel`] aborts the worker at its next
//!   await point, exactly the old GUI's `handle.abort()` — which is why a
//!   canceled operation leaves the project in the same state as canceling
//!   in the old UI: neither rolls anything back, both stop mid-flight.

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use alcom_core::error::RustError;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::task::JoinHandle;

/// A cooperative cancellation handle for one background operation.
///
/// Clones share the flag: handing a clone to the operation's future lets it
/// notice the cancel at its own await points, while the screen keeps the
/// original to trigger it.
#[derive(Clone)]
pub struct CancelToken {
    inner: Arc<AtomicBool>,
}

impl CancelToken {
    /// A fresh, un-cancelled token.
    pub fn new() -> Self {
        Self {
            inner: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Requests cancellation; every clone of this token observes it.
    pub fn cancel(&self) {
        self.inner.store(true, Ordering::SeqCst);
    }

    /// Whether cancellation has been requested.
    pub fn is_cancelled(&self) -> bool {
        self.inner.load(Ordering::SeqCst)
    }
}

impl Default for CancelToken {
    fn default() -> Self {
        Self::new()
    }
}

/// One lifecycle event of a tracked background operation, announced on the
/// operation's channel: the replacement for the old GUI's per-call
/// `{channel}:progress` / `{channel}:finished` events.
#[derive(Debug)]
pub enum TaskEvent<P, R> {
    /// The operation started running on the runtime.
    Started,
    /// A progress notification emitted by the operation (the old
    /// `{channel}:progress` payload).
    Progress(P),
    /// The operation completed, with its result or localizable error.
    Finished(Result<R, RustError>),
}

/// A worker sends one terminal event. If it exits without one, release
/// the waiting control through its usual failure path on the next drain.
pub(crate) fn task_result<T>(
    rx: &mut UnboundedReceiver<TaskEvent<(), T>>,
    stopped: &'static str,
) -> Option<Result<T, RustError>> {
    use tokio::sync::mpsc::error::TryRecvError;

    loop {
        match rx.try_recv() {
            Ok(TaskEvent::Finished(result)) => return Some(result),
            Ok(_) => continue,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => {
                return Some(Err(RustError::unrecoverable_str(stopped)));
            }
        }
    }
}

/// A running tracked operation: the cooperative cancel token plus the
/// worker's abortable join handle.
pub struct TrackedOperation {
    cancel: CancelToken,
    join: JoinHandle<()>,
}

impl TrackedOperation {
    /// Cancels the operation: sets the cooperative flag **and** aborts the
    /// worker at its next await point (the old GUI's cancel listener did
    /// both — emit `cancelled`, then `handle.abort()`).
    pub fn cancel(&self) {
        self.cancel.cancel();
        self.join.abort();
    }

    /// The cooperative cancel token handed to the operation.
    pub fn cancel_token(&self) -> &CancelToken {
        &self.cancel
    }

    /// Tests can pause the UI between the worker finishing and its result being drained.
    #[cfg(test)]
    pub(crate) fn is_finished(&self) -> bool {
        self.join.is_finished()
    }

    /// Hands over the worker's join handle (the old GUI's abortable task
    /// handle) so the caller can await its completion.
    pub fn into_join_handle(self) -> JoinHandle<()> {
        self.join
    }
}

/// Spawns `fut` on `tokio` and announces its lifecycle on `tx`:
/// [`TaskEvent::Started`] immediately, then [`TaskEvent::Finished`] with
/// the outcome. `cancel` is the caller's token — hand a clone to the
/// operation's future when it should cooperate with cancellation.
///
/// Dropping the returned [`TrackedOperation`] does not cancel the worker
/// (matching the old GUI, where the frontend kept the handle until the
/// cancel event).
pub fn spawn_task<P, R, F>(
    tokio: &tokio::runtime::Handle,
    tx: &UnboundedSender<TaskEvent<P, R>>,
    cancel: &CancelToken,
    fut: F,
) -> TrackedOperation
where
    P: Send + 'static,
    R: Send + 'static,
    F: Future<Output = Result<R, RustError>> + Send + 'static,
{
    spawn_task_with_wake(tokio, tx, cancel, fut, || {})
}

/// An unexpectedly dropped worker must release its waiting control even if
/// no further input arrives. Explicit cancellation already closes the UI.
struct TaskCompletion<P, R, W: FnOnce()> {
    tx: UnboundedSender<TaskEvent<P, R>>,
    cancel: CancelToken,
    wake: Option<W>,
}

impl<P, R, W: FnOnce()> Drop for TaskCompletion<P, R, W> {
    fn drop(&mut self) {
        if let Some(wake) = self.wake.take()
            && !self.cancel.is_cancelled()
        {
            let error =
                RustError::unrecoverable_str("The background operation stopped unexpectedly");
            let _ = self.tx.send(TaskEvent::Finished(Err(error)));
            wake();
        }
    }
}

/// Notify a render-driven receiver after the result has been enqueued.
/// A wake from inside the future can race the final channel send.
pub(crate) fn spawn_task_with_wake<P, R, F>(
    tokio: &tokio::runtime::Handle,
    tx: &UnboundedSender<TaskEvent<P, R>>,
    cancel: &CancelToken,
    fut: F,
    wake: impl FnOnce() + Send + 'static,
) -> TrackedOperation
where
    P: Send + 'static,
    R: Send + 'static,
    F: Future<Output = Result<R, RustError>> + Send + 'static,
{
    let mut completion = TaskCompletion {
        tx: tx.clone(),
        cancel: cancel.clone(),
        wake: Some(wake),
    };
    let join = tokio.spawn(async move {
        let _ = completion.tx.send(TaskEvent::Started);
        let result = fut.await;
        let _ = completion.tx.send(TaskEvent::Finished(result));
        if let Some(wake) = completion.wake.take() {
            wake();
        }
    });
    TrackedOperation {
        cancel: cancel.clone(),
        join,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

    /// The event channel of one flavor of progress/result.
    type Channel<P, R> = (
        UnboundedSender<TaskEvent<P, R>>,
        UnboundedReceiver<TaskEvent<P, R>>,
    );

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    }

    /// The old GUI's started-then-finished lifecycle: the channel sees
    /// `Started` before the work runs and `Finished` with its result.
    #[test]
    fn spawn_task_announces_started_then_finished() {
        let runtime = runtime();
        let (tx, mut rx): Channel<usize, i32> = unbounded_channel();
        let cancel = CancelToken::new();
        let handle = runtime.handle().clone();
        runtime.block_on(async move {
            let op = spawn_task(&handle, &tx, &cancel, async { Ok(42) });
            // The caller's sender is done; the worker's clone keeps the
            // channel open until the worker finishes.
            drop(tx);
            assert!(matches!(rx.recv().await, Some(TaskEvent::Started)));
            match rx.recv().await {
                Some(TaskEvent::Finished(Ok(value))) => assert_eq!(value, 42),
                other => panic!("expected Finished(Ok(42)), got {other:?}"),
            }
            assert!(rx.recv().await.is_none());
            op.into_join_handle().await.unwrap();
        });
    }

    /// A failing operation reports its localizable error on `Finished`,
    /// the old GUI's `FinishedMessage::Failed`.
    #[test]
    fn spawn_task_announces_errors() {
        let runtime = runtime();
        let (tx, mut rx): Channel<usize, ()> = unbounded_channel();
        let cancel = CancelToken::new();
        let handle = runtime.handle().clone();
        runtime.block_on(async move {
            let op = spawn_task(&handle, &tx, &cancel, async {
                Err(RustError::unrecoverable_str("boom"))
            });
            drop(tx);
            assert!(matches!(rx.recv().await, Some(TaskEvent::Started)));
            match rx.recv().await {
                Some(TaskEvent::Finished(Err(err))) => {
                    assert!(format!("{err:?}").contains("boom"));
                }
                other => panic!("expected Finished(Err), got {other:?}"),
            }
            op.into_join_handle().await.unwrap();
        });
    }

    /// Progress notifications ride the same channel between `Started` and
    /// `Finished` — the old `{channel}:progress` stream.
    #[test]
    fn spawn_task_forwards_progress_notifications() {
        let runtime = runtime();
        let (tx, mut rx): Channel<usize, ()> = unbounded_channel();
        let cancel = CancelToken::new();
        let handle = runtime.handle().clone();
        runtime.block_on(async move {
            let op_tx = tx.clone();
            let op = spawn_task(&handle, &tx, &cancel, async move {
                let _ = op_tx.send(TaskEvent::Progress(1usize));
                let _ = op_tx.send(TaskEvent::Progress(2usize));
                Ok(())
            });
            drop(tx);
            assert!(matches!(rx.recv().await, Some(TaskEvent::Started)));
            assert!(matches!(rx.recv().await, Some(TaskEvent::Progress(1))));
            assert!(matches!(rx.recv().await, Some(TaskEvent::Progress(2))));
            assert!(matches!(rx.recv().await, Some(TaskEvent::Finished(Ok(())))));
            op.into_join_handle().await.unwrap();
        });
    }

    /// Canceling aborts a long-running worker: no `Finished` ever arrives
    /// and the join handle completes as aborted — the old GUI's
    /// `handle.abort()` semantics, which is what keeps the project state
    /// identical to the old UI's cancel.
    #[test]
    fn cancel_aborts_the_worker_without_finishing() {
        let runtime = runtime();
        let (tx, mut rx): Channel<usize, ()> = unbounded_channel();
        let cancel = CancelToken::new();
        let handle = runtime.handle().clone();
        runtime.block_on(async move {
            let op = spawn_task(&handle, &tx, &cancel, async {
                // A worker that never completes on its own.
                std::future::pending::<()>().await;
                Ok(())
            });
            drop(tx);
            assert!(matches!(rx.recv().await, Some(TaskEvent::Started)));
            op.cancel();
            assert!(cancel.is_cancelled());
            let outcome = op.into_join_handle().await;
            assert!(outcome.unwrap_err().is_cancelled());
            // The aborted worker announced nothing after `Started`.
            assert!(rx.recv().await.is_none());
        });
    }

    #[test]
    fn interrupted_worker_wakes_the_view_with_a_terminal_error() {
        let runtime = runtime();
        runtime.block_on(async {
            let (tx, mut rx): Channel<(), ()> = unbounded_channel();
            let (wake, woken) = tokio::sync::oneshot::channel();
            let op = spawn_task_with_wake(
                runtime.handle(),
                &tx,
                &CancelToken::new(),
                std::future::pending(),
                move || {
                    let _ = wake.send(());
                },
            );
            drop(tx);
            assert!(matches!(rx.recv().await, Some(TaskEvent::Started)));
            // Losing the worker without a user cancellation leaves a control waiting.
            let join = op.into_join_handle();
            join.abort();
            assert!(join.await.unwrap_err().is_cancelled());
            assert!(woken.await.is_ok());
            assert!(matches!(rx.try_recv(), Ok(TaskEvent::Finished(Err(_)))));
            assert!(rx.recv().await.is_none());
        });
    }

    /// The cancel token is cooperative across clones: canceling one clone
    /// is visible to the handle the operation holds.
    #[test]
    fn cancel_token_is_shared_and_cooperative() {
        let token = CancelToken::new();
        let operation_side = token.clone();
        assert!(!token.is_cancelled());
        token.cancel();
        assert!(operation_side.is_cancelled());
    }
}
