// SPDX-License-Identifier: Apache-2.0
//! R2 负控制夹具（A-15）：非测试代码里出现 `unwrap`。
//!
//! 期望：**必须报违规**（AGENTS.md 三条硬禁令之一）。
#![deny(unsafe_code)]

fn probe_value() -> u8 {
    let v: Option<u8> = None;
    v.unwrap()
}
