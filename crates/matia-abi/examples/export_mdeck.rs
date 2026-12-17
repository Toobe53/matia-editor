// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! Export and validate an offline deck through the same ABI as the desktop shell.

use std::fs;
use std::ptr;
use std::time::{Duration, Instant};

use matia_abi::{
    matia_export_mdeck, matia_kernel_close, matia_last_error, matia_open, matia_poll_event,
    MATIA_OK,
};
use matia_kernel::anim::Timeline;
use serde_json::Value;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let (Some(input), Some(output), None) = (args.next(), args.next(), args.next()) else {
        return Err("usage: export_mdeck INPUT.mta OUTPUT.mdeck".into());
    };
    let output = output.to_str().ok_or("output path must be UTF-8")?;
    let doc = fs::read(input)?;
    // SAFETY: The document bytes are valid for the call. The returned handle is
    // owned here until close, which also drains any outstanding export work.
    unsafe {
        let kernel = matia_open(doc.as_ptr(), doc.len()) as u64;
        if kernel == 0 {
            return Err(format!("open failed: MT-{}", matia_last_error(0)).into());
        }
        let result = export(kernel, output);
        let closed = matia_kernel_close(kernel);
        result?;
        if closed != MATIA_OK {
            return Err(format!("close failed: {closed}").into());
        }
    }
    Timeline::open_mdeck(&fs::read(output)?)?;
    println!("已校验演示包 {output}");
    Ok(())
}

/// The caller must keep `kernel` open until the function returns.
unsafe fn export(kernel: u64, output: &str) -> Result<(), Box<dyn std::error::Error>> {
    let task = unsafe { matia_export_mdeck(kernel, output.as_ptr(), output.len()) };
    if task == 0 {
        return Err(format!("export submission failed: MT-{}", unsafe {
            matia_last_error(kernel)
        })
        .into());
    }
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut size = 0;
    while size == 0 {
        let status = unsafe { matia_poll_event(kernel, ptr::null_mut(), &mut size) };
        if status != MATIA_OK {
            return Err(format!("poll failed: {status}").into());
        }
        if size == 0 {
            if Instant::now() >= deadline {
                return Err(format!("export task {task} timed out").into());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    let mut event = vec![0; usize::try_from(size)?];
    let status = unsafe { matia_poll_event(kernel, event.as_mut_ptr(), &mut size) };
    if status != MATIA_OK {
        return Err(format!("reading export event failed: {status}").into());
    }
    let event: Value = serde_json::from_slice(&event)?;
    if event["task_id"].as_u64() != Some(task) || event["error"].as_i64() != Some(0) {
        return Err(format!("export task {task} failed: {event}").into());
    }
    Ok(())
}
