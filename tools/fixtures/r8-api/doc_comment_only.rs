// R8 夹具③「假信号」。
//
// 本文件里出现的 `pub fn` 全在**注释**或**字符串**里，R8 必须当作没看见：
// 把本文件加进「已登记」夹具树跑，仍必须**绿**（证明 R8 不产生假红）。
//
// 反面教材（真实踩过）：`pub unsafe extern "C" fn` 里的 `"C"` 是字符串字面量，
// 若扫描前把字符串连引号一起抹掉，签名会变成 `extern fn` 那样不成立的形态，
// 整个 matia-ffi 的 7 个 C ABI 函数会被静默漏登记。所以 strip_noise 只抹内容、留引号。
//
// 下面三处都是"看起来像公开函数"的诱饵：
//
//   pub fn r8_ghost_in_line_comment() -> u32 { 0 }
/*  pub fn r8_ghost_in_block_comment() -> u32 { 999 }  */
pub const R8_FAKE_SNIPPET: &str = "pub fn r8_ghost_in_string() -> u32 { 0 }";

/// 文档注释里也写一个：`pub fn r8_ghost_in_doc_comment() -> u32 { 0 }`。
pub fn r8_ghost_anchor() -> u32 {
    5
}
