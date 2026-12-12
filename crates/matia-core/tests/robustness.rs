// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 稳健性测试：畸形输入**不得 panic**（开发规范 §3；fuzz 的廉价替代）。
//!
//! 为什么不用 cargo-fuzz：本阶段要的是"CI 每次都能跑、无外部依赖"的护栏；
//! 真正的 libFuzzer 目标在 M1 补（见 .github/workflows/fuzz.yml）。

use matia_core::doc::{is_readable, Tree};

/// 确定性伪随机（LCG），避免引入 rand 依赖。
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0
    }
    fn pick<T: Copy>(&mut self, xs: &[T]) -> T {
        xs[(self.next() % xs.len() as u64) as usize]
    }
}

#[test]
fn test_robust_canonical_random_input_never_panics() {
    let atoms = [
        "format_version\t2",
        "format_version\t99999",
        "format_version\t-1",
        "format_version\t",
        "a-0001\tText\t-\t0",
        "a-0001\tText\t9999\t1",
        "a-0001\tText\t-\t7",
        "a-0001\tText",
        "",
        "\t\t\t",
        "🇨🇳\t汉字\t-\t0",
        "x\tText\t-1\t0",
    ];
    let mut rng = Lcg(0xC0FF_EE00_1234_5678);
    for _ in 0..5000 {
        let n = (rng.next() % 6) as usize;
        let mut s = String::new();
        for _ in 0..n {
            s.push_str(rng.pick(&atoms));
            s.push('\n');
        }
        // 只要求"不 panic 且返回 Result"
        let r = Tree::from_canonical(&s);
        if let Ok(t) = r {
            // 成功解析后必须能再次往返（不静默丢字段）
            let again = Tree::from_canonical(&t.to_canonical()).expect("往返必须成功");
            assert_eq!(t, again);
        }
    }
}

#[test]
fn test_robust_canonical_length_bounds() {
    // 超长输入不得导致 panic 或异常内存行为
    let long_id = "a".repeat(100_000);
    let s = format!("format_version\t2\n{long_id}\tText\t-\t0\n");
    let r = Tree::from_canonical(&s);
    assert!(r.is_ok());
    assert_eq!(r.unwrap().nodes.len(), 1);
}

#[test]
fn test_robust_version_gate() {
    // v3 引擎：可读 v1..v3（PRD 附录B：至少读 当前-2）
    // 版本门（STD-D04）：闭区间 [1, 当前]；D-11 把当前升到 4
    assert!(is_readable(1) && is_readable(2) && is_readable(3) && is_readable(4));
    assert!(!is_readable(0), "v0 不存在");
    assert!(!is_readable(5), "未来版本必须拒绝");
    assert!(Tree::from_canonical("format_version\t65535\n").is_err());
}
