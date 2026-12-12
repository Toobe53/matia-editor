// R8 夹具②「未登记」。
//
// 本文件的 pub fn 故意**不在** tools/fixtures/r8-api/surface.txt 里；
// 负控制（tools/fixtures/r8-api-negative.sh 第 4 步）把它放进临时 crate 树里跑 R8，必须**红**，
// 且报错里要点名这一个函数——不能连已登记的夹具一起报（证明不是"永远红"）。

/// 未登记的公开函数：R8 必须抓住它。
pub fn r8_probe_unregistered() -> u32 {
    3
}
