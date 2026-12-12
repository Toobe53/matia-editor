// 夹具：这些写法都必须被 R6 抓到
fn a(h: f64, y: f64) -> f64 { h - y }
fn b(h: f64, y: f64) -> f64 { h - (y) }
fn c(page_height: f64, y_down: f64) -> f64 { page_height - y_down }
fn d(height: f64, t: f64) -> f64 { height - t }
