// R8 夹具①「已登记」。
//
// tools/fixtures/r8-api/surface.txt 里登记了本文件的 2 个 pub fn；负控制
// （tools/fixtures/r8-api-negative.sh 第 4 步）把它放进临时 crate 树里跑 R8，必须**绿**。
// 配套的「未登记」夹具是 unregistered.rs；两个夹具差异只在"有没有登记"，不在代码形态。

/// 已登记的自由函数（surface.txt 有对应行）。
pub fn r8_probe_registered() -> u32 {
    1
}

/// 已登记的类型，用于验证"类型 + 关联函数"也能登记。
pub struct R8Probe;

impl R8Probe {
    /// 已登记的关联函数（surface.txt 有对应行）。
    pub fn r8_probe_method() -> u32 {
        2
    }
}
