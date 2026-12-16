// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! Bounded lockstep I/O. Only the pump touches pipes; a blocked read *or write*
//! therefore cannot prevent the calling thread from enforcing the deadline.
use super::{failed, timeout};
use crate::PluginError;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::thread;
use std::time::{Duration, Instant};

const MAX_FRAME: usize = 1 << 20;

// Every exit path reaps the direct child, including malformed output and timeout.
struct Worker(Child);
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn remaining(deadline: Instant) -> Result<Duration, PluginError> {
    deadline
        .checked_duration_since(Instant::now())
        .ok_or_else(timeout)
}

pub(super) fn run(
    python: &Path,
    deadline: Instant,
    request: Value,
    mut dispatch: impl FnMut(&Value) -> Result<Value, PluginError>,
) -> Result<(), PluginError> {
    remaining(deadline)?;
    let mut child = Worker(
        Command::new(python)
            .args(["-I", "-S", "-B", "-u", "-c", include_str!("worker.py")])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| failed())?,
    );
    let stdin = child.0.stdin.take().ok_or_else(failed)?;
    let stdout = child.0.stdout.take().ok_or_else(failed)?;
    let (to_pump, replies) = mpsc::sync_channel(1);
    let (from_pump, frames) = mpsc::sync_channel(1);
    thread::Builder::new()
        .name("matia-python-rpc".into())
        .spawn(move || {
            let _ = pump(stdin, stdout, request, replies, from_pump);
        })
        .map_err(|_| failed())?;

    let mut next_id = 1u64;
    let mut complete = false;
    loop {
        let msg = frames
            .recv_timeout(remaining(deadline)?)
            .map_err(|err| match err {
                RecvTimeoutError::Timeout => timeout(),
                RecvTimeoutError::Disconnected => failed(),
            })?;
        let Some(msg) = msg else { break };
        if complete || msg.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
            return Err(failed());
        }
        if msg == json!({"jsonrpc":"2.0", "id":0, "result":null}) {
            complete = true;
            to_pump.try_send(None).map_err(|_| failed())?;
        } else {
            if msg.get("id").and_then(Value::as_u64) != Some(next_id)
                || msg.get("method").and_then(Value::as_str).is_none()
            {
                // Includes Python's error response to hook.call; never forward its text.
                return Err(failed());
            }
            let result = dispatch(&msg)?;
            to_pump
                .try_send(Some(
                    json!({"jsonrpc":"2.0", "id":next_id, "result":result}),
                ))
                .map_err(|_| failed())?;
            next_id += 1;
        }
    }
    if !complete {
        return Err(failed());
    }
    // EOF alone does not mean success: a plugin may still hang during shutdown.
    loop {
        let left = remaining(deadline)?;
        if let Some(status) = child.0.try_wait().map_err(|_| failed())? {
            return if status.success() {
                Ok(())
            } else {
                Err(failed())
            };
        }
        thread::sleep(left.min(Duration::from_millis(1)));
    }
}

fn write_frame(pipe: &mut ChildStdin, msg: &Value) -> Option<()> {
    let mut bytes = serde_json::to_vec(msg).ok()?;
    if bytes.len() >= MAX_FRAME {
        return None;
    }
    bytes.push(b'\n');
    pipe.write_all(&bytes).ok()
}

fn pump(
    mut stdin: ChildStdin,
    stdout: ChildStdout,
    request: Value,
    replies: Receiver<Option<Value>>,
    frames: SyncSender<Option<Value>>,
) -> Option<()> {
    write_frame(&mut stdin, &request)?;
    let mut stdin = Some(stdin);
    let mut reader = BufReader::new(stdout);
    loop {
        let mut bytes = Vec::new();
        let count = reader
            .by_ref()
            .take(MAX_FRAME as u64)
            .read_until(b'\n', &mut bytes)
            .ok()?;
        if count == 0 {
            return frames.send(None).ok();
        }
        if bytes.last() != Some(&b'\n') {
            return None;
        }
        frames
            .send(Some(serde_json::from_slice(&bytes).ok()?))
            .ok()?;
        match replies.recv().ok()? {
            Some(msg) => write_frame(stdin.as_mut()?, &msg)?,
            None => drop(stdin.take()),
        }
    }
}
