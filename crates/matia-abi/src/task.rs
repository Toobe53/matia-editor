// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread::{Builder, JoinHandle};

use matia_kernel::doc::Tree;

use crate::{MT_INTERNAL, MT_INVALID};

pub(super) enum Effect {
    Export,
    Heading(Option<Arc<Tree>>),
    UndoHeading,
}

type Work = Box<dyn FnOnce() -> Result<Effect, i32> + Send>;

pub(super) struct Completion {
    pub(super) id: u64,
    pub(super) result: Result<Effect, i32>,
}

struct Worker {
    submit: Sender<(u64, Work)>,
    complete: Receiver<Completion>,
    thread: JoinHandle<()>,
}

impl Worker {
    fn start() -> std::io::Result<Self> {
        let (submit, jobs) = mpsc::channel::<(u64, Work)>();
        let (events, complete) = mpsc::channel();
        let thread = Builder::new().name("matia-task".into()).spawn(move || {
            for (id, work) in jobs {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
                    .unwrap_or(Err(MT_INTERNAL));
                if events.send(Completion { id, result }).is_err() {
                    break;
                }
            }
        })?;
        Ok(Self {
            submit,
            complete,
            thread,
        })
    }
}

// Bound both queued work and completed events that the caller has not consumed.
const MAX_OUTSTANDING: usize = 16;

#[derive(Default)]
pub(super) struct TaskQueue {
    worker: Option<Worker>,
    last_id: u64,
    outstanding: usize,
    front: Option<Completion>,
}

impl Drop for TaskQueue {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            // Drain accepted work before returning to the host, which may unload the library.
            drop(worker.submit);
            let _ = worker.thread.join();
        }
    }
}

impl TaskQueue {
    pub(super) fn submit(
        &mut self,
        work: impl FnOnce() -> Result<Effect, i32> + Send + 'static,
    ) -> Result<u64, i32> {
        if self.outstanding == MAX_OUTSTANDING {
            return Err(MT_INVALID);
        }
        let id = self.last_id.checked_add(1).ok_or(MT_INTERNAL)?;
        if self.worker.is_none() {
            self.worker = Some(Worker::start().map_err(|_| MT_INTERNAL)?);
        }
        self.worker
            .as_ref()
            .ok_or(MT_INTERNAL)?
            .submit
            .send((id, Box::new(work)))
            .map_err(|_| MT_INTERNAL)?;
        self.last_id = id;
        self.outstanding += 1;
        Ok(id)
    }

    pub(super) fn peek(&mut self) -> Result<Option<&Completion>, i32> {
        if self.front.is_none() {
            if let Some(worker) = &self.worker {
                match worker.complete.try_recv() {
                    Ok(event) => self.front = Some(event),
                    Err(mpsc::TryRecvError::Empty) => {}
                    Err(mpsc::TryRecvError::Disconnected) => return Err(MT_INTERNAL),
                }
            }
        }
        Ok(self.front.as_ref())
    }

    pub(super) fn consume(&mut self) -> Option<Completion> {
        let event = self.front.take()?;
        self.outstanding -= 1;
        Some(event)
    }
}
