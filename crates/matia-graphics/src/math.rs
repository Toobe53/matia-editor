// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 定点整数数学辅助（CORDIC 三角、整数开方、四舍五入除法）。
//!
//! 图形域全程只做 1/1000pt 定点几何（ADR-0002），这里不引入任何浮点类型。

/// Q30 定点比例因子（1.0 = 2^30）。
pub(crate) const Q30: i64 = 1 << 30;

/// 圆周率 π 的 Q30 表示。
const PI_Q30: i64 = 3_373_259_426;

/// CORDIC 旋转角表：`atan(2^-i)`，单位 Q30 弧度。
const ATAN_Q30: [i64; 30] = [
    843_314_857,
    497_837_829,
    263_043_837,
    133_525_159,
    67_021_687,
    33_543_516,
    16_775_851,
    8_388_437,
    4_194_283,
    2_097_149,
    1_048_576,
    524_288,
    262_144,
    131_072,
    65_536,
    32_768,
    16_384,
    8_192,
    4_096,
    2_048,
    1_024,
    512,
    256,
    128,
    64,
    32,
    16,
    8,
    4,
    2,
];

/// CORDIC 增益 `∏ 1/sqrt(1 + 2^-2i)` 的 Q30 值。
const CORDIC_GAIN_Q30: i64 = 652_032_874;

/// 1 度对应的微弧度分数的分子（分母 [`MICRO_RAD_PER_DEG_DEN`]）。
/// π/180 × 1e6 ≈ 17453.29252。
const MICRO_RAD_PER_DEG_NUM: i64 = 17_453_293;
/// 1 度对应的微弧度分数的分母。
const MICRO_RAD_PER_DEG_DEN: i64 = 1_000;

/// 整圈 360° 对应的微弧度（2π × 1e6，四舍五入）。
pub(crate) const FULL_TURN_MICRO: i64 = 6_283_185;

/// 四舍五入的整数除法（`den` 必须 > 0）。
pub(crate) fn div_round(num: i64, den: i64) -> i64 {
    if num >= 0 {
        (num + den / 2) / den
    } else {
        (num - den / 2) / den
    }
}

/// 四舍五入的 128 位整数除法（`den` 必须 > 0）。
pub(crate) fn div_round_i128(num: i128, den: i128) -> i128 {
    if num >= 0 {
        (num + den / 2) / den
    } else {
        (num - den / 2) / den
    }
}

/// 非负 64 位整数开方（向下取整，牛顿迭代）。
pub(crate) fn isqrt(value: u64) -> u64 {
    if value < 2 {
        return value;
    }
    let bits = 64 - value.leading_zeros();
    let mut x = 1u64 << bits.div_ceil(2);
    loop {
        let next = (x + value / x) / 2;
        if next >= x {
            return x;
        }
        x = next;
    }
}

/// 把度转换为微弧度（四舍五入）。
pub(crate) fn deg_to_micro(deg: i64) -> i64 {
    div_round(deg * MICRO_RAD_PER_DEG_NUM, MICRO_RAD_PER_DEG_DEN)
}

/// 返回 `(sin, cos)`，输入为微弧度，输出单位为 1e6（百万分之一）。
///
/// 该函数是确定性的整数 CORDIC 实现，误差在百万分之一量级。
pub(crate) fn sin_cos_micro(angle_micro_rad: i64) -> (i64, i64) {
    let angle_q30 = div_round_i128(angle_micro_rad as i128 * Q30 as i128, 1_000_000) as i64;
    let two_pi = 2 * PI_Q30;
    let mut angle = angle_q30 % two_pi;
    if angle > PI_Q30 {
        angle -= two_pi;
    }
    if angle < -PI_Q30 {
        angle += two_pi;
    }
    let sin_sign = if angle < 0 { -1i64 } else { 1 };
    let mut a = angle.abs();
    let mut cos_sign = 1i64;
    let half_pi = PI_Q30 / 2;
    if a > half_pi {
        a = PI_Q30 - a;
        cos_sign = -1;
    }
    let mut x = CORDIC_GAIN_Q30;
    let mut y = 0i64;
    let mut z = a;
    for (i, &atan) in ATAN_Q30.iter().enumerate() {
        let xi = x >> i;
        let yi = y >> i;
        if z >= 0 {
            let nx = x - yi;
            let ny = y + xi;
            x = nx;
            y = ny;
            z -= atan;
        } else {
            let nx = x + yi;
            let ny = y - xi;
            x = nx;
            y = ny;
            z += atan;
        }
    }
    let sin = div_round_i128(y as i128 * 1_000_000, Q30 as i128) as i64 * sin_sign;
    let cos = div_round_i128(x as i128 * 1_000_000, Q30 as i128) as i64 * cos_sign;
    (sin, cos)
}
