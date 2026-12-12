// SPDX-License-Identifier: Apache-2.0
//! R3 负控制的**反方向**夹具（A-14）：真正的 unsafe 出现在代码里。
//!
//! 期望：**必须报违规**。否则说明修复把门禁弄钝了（"绿得没有意义"）。
#![deny(unsafe_code)]

/// 真正的 unsafe 块（不是字符串里的字样）。
fn probe_read(p: *const u8) -> u8 {
    unsafe { *p }
}
