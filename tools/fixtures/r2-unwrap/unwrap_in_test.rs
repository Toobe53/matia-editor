// SPDX-License-Identifier: Apache-2.0
//! R2 负控制的**反方向**夹具（A-15）：`unwrap` 只出现在 `#[cfg(test)]` 里。
//!
//! 期望：**不报违规**。这条证明 R2 真的做了 `strip_cfg_test`，而不是整文件 grep——
//! 否则仓内数千个测试里的 unwrap 会让 R2 永久红，"永远红"和"永远绿"一样没有信息量。
#![deny(unsafe_code)]

pub const PROBE_LIMIT: u8 = 7;

#[cfg(test)]
mod tests {
    #[test]
    fn probe_inside_test() {
        let v: Option<u8> = Some(1);
        assert_eq!(v.unwrap(), 1);
    }
}
