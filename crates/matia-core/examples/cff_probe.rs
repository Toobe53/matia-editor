fn main() {
    let bytes = std::fs::read("assets/fonts/SourceHanSerifSC-Regular.otf").unwrap();
    let font = skrifa::FontRef::new(&bytes).unwrap();

    // FontRef 直接暴露 table_data（read-fonts 的 FontRef 方法）
    let cff = font.table_data(skrifa::Tag::new(b"CFF "));
    match cff {
        Some(d) => {
            let b: &[u8] = d.as_bytes();
            println!(
                "CFF 表大小: {} 字节, 头部: {:02x?}",
                b.len(),
                &b[..8.min(b.len())]
            );
        }
        None => println!("拿不到 CFF 表"),
    }
}
