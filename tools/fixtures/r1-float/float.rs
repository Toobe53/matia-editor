// SPDX-License-Identifier: Apache-2.0
//! R1 负控制夹具（A-15）：`line/` 里出现浮点类型。
//!
//! 期望：**必须报违规**（AGENTS.md 三条硬禁令之一：长度一律定点整数，ADR-0002）。
#![deny(unsafe_code)]

fn probe_len() -> u32 {
    // 写法一：类型位置
    let scale: f32 = 1.0;
    // 写法二：字面量后缀（`\bf32\b` 抓不到这种，A-15 前是漏检的）
    let half = 0.5f64;
    16 * (scale as u32) + (half as u32)
}
