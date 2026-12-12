// 夹具：这些写法必须放行（唯一允许在 to_pdf_space 内翻转）
fn to_pdf_space(x: f64, y_down: f64, page_height: f64) -> (f32, f32) {
    (x as f32, (page_height - y_down) as f32)
}
