// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! `shape::units` 的验收测试（T-21 / ADR-0018 第 1 项 / STD-A16）。
//!
//! 三件事：
//! 1. **往返**：`milli_to_hb266(hb266_to_milli(v))` 与 `v` 差 ≤ 1（26.6 与 1/1000pt 不可公约，必有精度损失）；
//! 2. **溢出**：`i32::MIN`/`i32::MAX`、0、±1、±32、±64 不 panic、不回绕（饱和）；
//! 3. **对拍**：与浮点参考 `(v as f64 / 64.0 * 1000.0).round()` 差 ≤ 1，另加一个
//!    与整数公式**算法不同**的 i128 余数参考（全 i32 域）。
//!
//! 随机数用自带的 xorshift64（固定种子），不用 proptest：**同一个种子同一组样本**，
//! 偏差数字可以被下一个人复算出来，而不是"某次跑出来的"。

use matia_core::geom::Length;
use matia_core::shape::units::{hb266_to_milli, milli_to_hb266};

/// 26.6 能安全映射进 i32 长度域的上界：`i32::MAX × 64 / 1000` = 137_438_953。
///
/// 超过它的 26.6 值（如 `i32::MAX` 本身）换算结果放不进 `Length`，走饱和分支。
const SAFE_HB_MAX: i64 = (i32::MAX as i64 * 64) / 1000;

/// 固定种子的 xorshift64 —— 确定性样本，可复算。
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed)
    }
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    /// 均匀覆盖整个 i32 域（含负数与两个端点附近）。
    fn next_i32(&mut self) -> i32 {
        (self.next_u64() >> 32) as u32 as i32
    }
    /// `[-bound, bound]` 内的 i32。
    fn next_in(&mut self, bound: i32) -> i32 {
        let span = bound as i64 * 2 + 1;
        ((self.next_u64() % span as u64) as i64 - bound as i64) as i32
    }
}

/// 独立参考实现（算法不同）：商 + 余数 + 余数比较，用 i128 保证**任何** i32 输入都不溢出。
///
/// `div_euclid` 是向下取整，所以"远离零的四舍五入"在边界 32 处要按符号分：正数进 1、负数不进。
fn ref_i128_round_away(num_scale: i128, den: i128) -> i128 {
    let q = num_scale.div_euclid(den);
    let r = num_scale.rem_euclid(den); // 0..den
    if r > den / 2 || (r == den / 2 && num_scale > 0) {
        q + 1
    } else {
        q
    }
}

#[test]
fn test_hb266_exact_whole_points() {
    // 64 个 1/64pt = 1pt = 1000 milli-pt；32 个半磅。
    assert_eq!(hb266_to_milli(0).milli(), 0);
    assert_eq!(hb266_to_milli(64).milli(), 1_000);
    assert_eq!(hb266_to_milli(128).milli(), 2_000);
    assert_eq!(hb266_to_milli(32).milli(), 500);
    assert_eq!(hb266_to_milli(-32).milli(), -500);
    assert_eq!(hb266_to_milli(-64).milli(), -1_000);
    assert_eq!(hb266_to_milli(-128).milli(), -2_000);
    // 12pt 字的一个 em 在 26.6 里是 768/64 pt。
    assert_eq!(hb266_to_milli(768).milli(), 12_000);
    // 1 个 26.6 单位 = 1/64 pt = 15.625 milli-pt → 16（0.0156pt）。
    assert_eq!(hb266_to_milli(1).milli(), 16);
    // 半格样点：v ≡ 4 (mod 8) 时商恰为 x.5，规则是**远离零**进位。
    assert_eq!(hb266_to_milli(4).milli(), 63); // 62.5 → 63
    assert_eq!(hb266_to_milli(-4).milli(), -63); // -62.5 → -63
}

#[test]
fn test_hb266_negative_rounds_away_from_zero() {
    // 反例（直接用 `(v*1000+32)/64`）：-1 → -15（向零截断），比正确值偏小半格。
    // 符号分治后必须得到 -16。
    assert_eq!(hb266_to_milli(-1).milli(), -16);
    assert_eq!(hb266_to_milli(-2).milli(), -31); // -31.25 → -31
    assert_eq!(hb266_to_milli(-3).milli(), -47); // -46.875 → -47
    assert_eq!(hb266_to_milli(-5).milli(), -78); // -78.125 → -78

    // 正数同规则，用于对照（不是向零截断）。
    assert_eq!(hb266_to_milli(2).milli(), 31);
    assert_eq!(hb266_to_milli(3).milli(), 47);
    assert_eq!(hb266_to_milli(5).milli(), 78);
}

#[test]
fn test_hb266_odd_symmetry() {
    // 换算应对 0 奇对称：±v 只差符号。半格进位规则本身不破坏这一点。
    for v in 0..=20_000 {
        let pos = hb266_to_milli(v).milli();
        let neg = hb266_to_milli(-v).milli();
        assert_eq!(pos, -neg, "v={v} 不对称：+{pos} vs {neg}");
    }
}

#[test]
fn test_milli_to_hb266_exact_whole_points() {
    assert_eq!(milli_to_hb266(Length::from_milli(0)), 0);
    assert_eq!(milli_to_hb266(Length::from_milli(1_000)), 64);
    assert_eq!(milli_to_hb266(Length::from_milli(2_000)), 128);
    assert_eq!(milli_to_hb266(Length::from_milli(-1_000)), -64);
    assert_eq!(milli_to_hb266(Length::from_milli(500)), 32);
    assert_eq!(milli_to_hb266(Length::from_milli(-500)), -32);
    assert_eq!(milli_to_hb266(Length::from_milli(12_000)), 768);
    // 反向对齐（对称性）：1 milli-pt = 0.064 个 26.6 → 0；32 → 2；64 → 4。
    assert_eq!(milli_to_hb266(Length::from_milli(1)), 0);
    assert_eq!(milli_to_hb266(Length::from_milli(-1)), 0);
    assert_eq!(milli_to_hb266(Length::from_milli(32)), 2);
    assert_eq!(milli_to_hb266(Length::from_milli(-32)), -2);
    assert_eq!(milli_to_hb266(Length::from_milli(64)), 4);
    assert_eq!(milli_to_hb266(Length::from_milli(-64)), -4);
    // 半格（0.5 个 26.6 单位）不存在：64m ≡ 500 (mod 1000) 无解（左偶右奇）→ 无 tie 分支。
    for m in -5_000..=5_000 {
        let a = milli_to_hb266(Length::from_milli(m));
        let b = milli_to_hb266(Length::from_milli(-m));
        assert_eq!(a, -b, "m={m} 不对称：{a} vs {b}");
    }
}

#[test]
fn test_boundary_values_do_not_overflow() {
    // i64 中间量：|v| × 1000 ≈ 2.1e12、|m| × 64 ≈ 1.4e11，都在 i64 内（9.2e18）。
    // 两个端点的精确商（i128 算出来的）分别是 ±33_554_431_984 / ±137_438_953，
    // 前者放不进 i32 → 必须饱和，而不是回绕。
    let cases: [(i32, i32); 9] = [
        (i32::MIN, i32::MIN),
        (i32::MAX, i32::MAX),
        (0, 0),
        (1, 16),
        (-1, -16),
        (32, 500),
        (-32, -500),
        (64, 1_000),
        (-64, -1_000),
    ];
    for (v, want) in cases {
        assert_eq!(hb266_to_milli(v).milli(), want, "hb266_to_milli({v})");
    }
    // 反向：全 i32 域都在 i32 内（|m| × 64 / 1000 ≤ 1.374e8），不饱和也不回绕。
    assert_eq!(milli_to_hb266(Length::from_milli(i32::MAX)), 137_438_953);
    assert_eq!(milli_to_hb266(Length::from_milli(i32::MIN)), -137_438_953);
}

#[test]
fn test_saturation_is_not_wraparound() {
    // 回绕（`as i32`）会把 i32::MAX 的 3.35e10 变成 1_763_556_912 —— 一个"看起来合理"的正长度，
    // 断行不会报错，只会给出离谱的结果。饱和则明确停在端点。
    let hi = hb266_to_milli(i32::MAX).milli();
    let lo = hb266_to_milli(i32::MIN).milli();
    assert_eq!(hi, i32::MAX, "i32::MAX 必须饱和到上限");
    assert_eq!(lo, i32::MIN, "i32::MIN 必须饱和到下限");
    // 饱和前一刻仍精确：|v| = SAFE_HB_MAX 不饱和。
    let edge = hb266_to_milli(SAFE_HB_MAX as i32).milli();
    assert_eq!(edge, 2_147_483_641, "SAFE_HB_MAX 的商必须仍落在 i32 内");
    assert!(edge < i32::MAX);
    // 再大 1 就饱和。
    assert_eq!(hb266_to_milli(SAFE_HB_MAX as i32 + 1).milli(), i32::MAX);
}

#[test]
fn test_roundtrip_random_i32_within_one_hb_unit() {
    let mut rng = Rng::new(0x9E37_79B9_7F4A_7C15);
    let mut max_off = 0i64;
    let mut in_range = 0usize;
    let mut saturated = 0usize;
    // 第一轮：全 i32 域。域内走往返断言，域外走饱和断言（两条分支都必须被采到）。
    for _ in 0..10_000 {
        let v = rng.next_i32();
        let milli = hb266_to_milli(v);
        let back = milli_to_hb266(milli) as i64;
        let vv = v as i64;
        if vv.abs() <= SAFE_HB_MAX {
            in_range += 1;
            let off = (back - vv).abs();
            max_off = max_off.max(off);
            assert!(
                off <= 1,
                "v={v} 往返偏差 {off} > 1（milli={}）",
                milli.milli()
            );
            // 中间那一步也要真等于精确商：milli 必须等于 v × 1000/64 的半格进位结果。
            let exact = ref_i128_round_away(vv as i128 * 1000, 64);
            assert_eq!(
                milli.milli() as i128,
                exact,
                "v={v} 的 milli={} 与精确商 {exact} 不等",
                milli.milli()
            );
        } else {
            // 域外：饱和到端点，往返必然不复原（这是设计，不是 bug）。
            saturated += 1;
            let want = if v > 0 { i32::MAX } else { i32::MIN };
            assert_eq!(milli.milli(), want, "v={v} 域外未饱和");
        }
    }
    // 第二轮：10000 个**域内** i32（|v| ≤ SAFE_HB_MAX）——任务书 Step 2 的往返判据。
    for _ in 0..10_000 {
        let v = rng.next_in(SAFE_HB_MAX as i32);
        let back = milli_to_hb266(hb266_to_milli(v)) as i64;
        let off = (back - v as i64).abs();
        max_off = max_off.max(off);
        assert!(off <= 1, "v={v} 域内往返偏差 {off} > 1");
    }
    println!(
        "随机 i32：第一轮 10000 个全域样本 → 域内 {in_range} / 域外饱和 {saturated}；第二轮 10000 个域内样本；最大往返偏差 {max_off} 个 26.6 单位"
    );
    assert!(in_range > 0, "全域样本没采到域内值（{in_range}）");
    assert!(
        saturated > 0,
        "全域样本没采到域外值（{saturated}）：饱和分支没被测到"
    );
    // 契约界是 ≤1；实测是 0（见下一条断言的理由）。
    assert!(max_off <= 1, "往返最大偏差 {max_off} 超界");
    assert_eq!(
        max_off, 0,
        "生产方向（26.6 → 1/1000pt → 26.6）在整数下应无损：中间值只偏 ≤0.5 milli，\n\
         折算回 26.6 只扰动 ≤0.5/15.625 = 0.032 个 26.6 单位，扰动不了整数的舍入"
    );
}

#[test]
fn test_roundtrip_milli_is_bounded_by_half_hb_cell() {
    // 反方向（1/1000pt → 26.6 → 1/1000pt）**必然**丢信息：26.6 的格子是 15.625 milli，
    // 比 1 milli 粗 15 倍。所以 ≤1 milli 的往返不存在，真实的界是**半格 = 8 milli**
    // （0.5 个 26.6 单位 = 0.5/64 pt = 7.8125 milli）。
    //
    // 手算反例（也是钉死这个界的证据）：
    //   8 milli → 8×64/1000 = 0.512 → 四舍五入 1 个 26.6 → 1×15.625 = 16 milli → 偏 8。
    assert_eq!(milli_to_hb266(Length::from_milli(8)), 1);
    assert_eq!(hb266_to_milli(1).milli(), 16);
    // 992 milli（≈1pt）→ 63.488 → 63 → 63×15.625 = 984.375 → 984，同样偏 8。
    assert_eq!(milli_to_hb266(Length::from_milli(992)), 63);
    assert_eq!(hb266_to_milli(63).milli(), 984);

    let mut rng = Rng::new(0x0DDB_1A5E_5BAD_5EED);
    let mut max_off = 0i64;
    for _ in 0..10_000 {
        let x = rng.next_in(16_000_000);
        let hb = milli_to_hb266(Length::from_milli(x));
        let back = hb266_to_milli(milli_to_hb266(Length::from_milli(x))).milli();
        let off = (back as i64 - x as i64).abs();
        max_off = max_off.max(off);
        assert!(
            off <= 8,
            "x={x} 往返偏差 {off} 超过半格（26.6={hb}，回来={back}）"
        );
    }
    println!("随机 milli 往返：10000 个样本（|x| ≤ 16e6），最大偏差 {max_off} milli（理论上界 8）");
    assert!(
        max_off >= 8,
        "样本没打到半格边界（{max_off}），这条界的证据不充分"
    );
}

#[test]
fn test_reference_ieee754_double_agrees_within_one() {
    // 浮点参考只在这里出现（测试代码不在 G2b R1 的扫描目录里，也不进生产路径）。
    // 它给出"如果当初写了浮点会得到什么"，用来证明整数实现的偏差是**舍入**而不是**算法**。
    let mut rng = Rng::new(0xA5A5_5A5A_1234_5678);
    let mut max_dev = 0i64;
    for _ in 0..10_000 {
        let v = rng.next_in(SAFE_HB_MAX as i32);
        let reference = (f64::from(v) / 64.0 * 1000.0).round() as i64;
        let ours = hb266_to_milli(v).milli() as i64;
        let dev = (ours - reference).abs();
        max_dev = max_dev.max(dev);
        assert!(dev <= 1, "v={v}：整数 {ours} vs 浮点参考 {reference}");
    }
    println!("对拍 f64 参考：10000 个样本（|v| ≤ {SAFE_HB_MAX}），最大偏差 {max_dev}");
    assert_eq!(
        max_dev, 0,
        "本域内浮点参考与整数实现应逐步相等（125/8 在二进制里精确）"
    );
}

#[test]
fn test_independent_i128_rounding_full_range() {
    // 全 i32 域对拍：i128 余数法（向下取整 + 余数比较）与生产公式（符号分治 + 截断除）算法不同。
    // 生产公式饱和前的商必须与它逐步相等。
    let mut rng = Rng::new(0xFEED_FACE_CAFE_BEEF);
    let mut checked = 0usize;
    for _ in 0..10_000 {
        let v = rng.next_i32();
        let exact = ref_i128_round_away(v as i128 * 1000, 64);
        let ours = hb266_to_milli(v).milli() as i128;
        let want = if exact > i32::MAX as i128 {
            i32::MAX as i128
        } else if exact < i32::MIN as i128 {
            i32::MIN as i128
        } else {
            exact
        };
        assert_eq!(ours, want, "v={v}：整数公式 {ours} ≠ i128 精确 {exact}");
        checked += 1;
    }
    assert_eq!(checked, 10_000);

    // 反向同理（全 i32 milli 域）。
    for _ in 0..10_000 {
        let m = rng.next_i32();
        let exact = ref_i128_round_away(m as i128 * 64, 1000);
        let ours = milli_to_hb266(Length::from_milli(m)) as i128;
        assert_eq!(
            ours, exact,
            "m={m}：反向整数公式 {ours} ≠ i128 精确 {exact}"
        );
    }
}

#[test]
fn test_advance_accumulation_stays_bounded() {
    // 为什么必须整数：一行的宽度是 advance 的累加。逐个换算再累加，与"先累加再换算"之间
    // 只能差 ±半格 × 字形数；整数实现把这个界**钉死**，浮点实现没有可声明的界。
    let mut rng = Rng::new(0x1234_5678_9ABC_DEF0);
    let mut sum_milli: i64 = 0;
    let mut sum_hb: i128 = 0;
    const N: usize = 1_000;
    for _ in 0..N {
        let adv = rng.next_in(2_048); // 一个 12pt 汉字的 26.6 advance 量级
        sum_hb += adv as i128;
        sum_milli += hb266_to_milli(adv).milli() as i64;
    }
    let exact = ref_i128_round_away(sum_hb * 1000, 64);
    let drift = (sum_milli as i128 - exact).abs();
    println!(
        "{N} 个 advance 累加：逐字换算合计 {sum_milli}，先累加再换算 {exact}，漂移 {drift} milli"
    );
    // 界：每个字形至多丢半格（0.5 milli），N 个字形 → N/2 milli。
    assert!(
        drift <= N as i128 / 2,
        "{N} 个 advance 的漂移 {drift} 超过 N/2={}",
        N / 2
    );
}

#[test]
fn test_hb266_grid_costs_half_a_cell_that_the_conversion_does_not() {
    // 这条钉死一个**归因**：8 milli 的损失来自"把 advance 先量化到 26.6"，不是来自换算函数。
    //
    // 实测输入（T-20，2026-12-12；思源宋体 `A` = 718 设计单位 / upem 1000 / @10.5pt）：
    //   · `hb_font_set_scale(font, 10500, 10500)` → HarfBuzz 输出 7539 = 718 × 10.5，精确；
    //   · `hb_font_set_scale(font, 672, 672)`   → HarfBuzz 输出 482，再过本模块 → 7531。
    let exact_milli = 718 * 10_500 / 1_000;
    assert_eq!(exact_milli, 7_539, "718 × 10.5 pt 的精确毫点值");
    assert_eq!(
        hb266_to_milli(482).milli(),
        7_531,
        "26.6 路线把 7539 掉到 7531"
    );
    assert_eq!(7_539 - 7_531, 8, "差的正好是半格 8 milli（= 0.5/64 pt）");
    // 反证：同一条链在 1/1000pt 单位上不做量化，逐 milli 相等。
    assert_eq!(Length::from_milli(exact_milli).milli(), 7_539);
    // 纯中文用例对这个坑是盲的：CJK advance = 1em = 10.5pt → 672 除得尽，两条路线同值。
    let cjk_hb266 = 10_500 * 64 / 1_000;
    assert_eq!(cjk_hb266, 672);
    assert_eq!(hb266_to_milli(cjk_hb266).milli(), 10_500);
}
