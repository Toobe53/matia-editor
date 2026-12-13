# image 必须验证清单（T-075 图像管线 v1：png 解码 + PageItem::Image 三格式渲染）

> 规则：每条以括号标出的测试名，必须在 `cargo test --list` 中存在（G5）。**条目只增不删**。
> 本文件对应 `docs/dev/work-split.md` T-075；入库提交 `99528fb`（经 `ea554a5` 进 main）。
> 口径提醒：**渲染通道已接，不代表"已支持插图"**——排版侧（Figure 节点 → 图像放置）尚未接（R-30）。

- [ ] PNG 解码内容等式：RGB→RGBA、RGBA 原样、8-bit 灰度/灰度+alpha 展开逐像素相等；坏 magic/超限/截断 → 明确错误不 panic（test_png_decode_roundtrip）
- [ ] PDF 图像 XObject：`/Subtype /Image` + `/Width /Height /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode`，页内容流 `cm /ImN Do` 手算精确、`/XObject` 资源字典关联正确；Type3 兜底路径同一 ImageMatrix（test_image_xobject_emitted）
- [ ] SVG/HTML 图像几何内容等式 + data URI 解回像素与输入逐字节相等；无图文档不出现 `<image`/`<img`（test_image_rendered_svg_html）
- [ ] 非法图像/超限输入 → `Err` 且码 MT-4001、文案含"图像"，三格式导出不 panic（test_invalid_image_rejected）
- [ ] 无图文档零变化：样张三形态 sha 与改前逐字节相同（PDF 165489 B 等）（test_no_image_document_unchanged）
