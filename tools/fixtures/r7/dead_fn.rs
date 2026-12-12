// 夹具：这个文件里有 2 个"无生产调用者"的 pub fn。
// 负控制用途：tools/fixtures/r7-negative.sh 会把本文件临时塞进 crates/matia-core/src/，
// 跑 check-dead-code.py，必须报红；然后删除并验证恢复绿。
// 若哪天检测器失灵（例如又退回"按名字计数"），这个脚本会变绿 → 负控制失败 → CI 红。

/// 没有任何调用者的自由函数（应被 R7 抓到）
pub fn orphan_free_function_probe() -> u32 {
    42
}

/// 结构体上的孤儿方法（应被 R7 抓到）
pub struct ProbeStruct;

impl ProbeStruct {
    /// 没有任何调用者的方法
    pub fn orphan_method_probe(&self) -> u32 {
        7
    }
}
