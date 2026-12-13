# A-10 验收样张（最小文档）

**专用于 A-10（`.mta → PDF` 主路径）验收，故意不使用任何未支持特性。**

## 为什么单独做一份，而不复用 B1 压力书

B1 的 `manifest.json` 声明了 `table / figure / math / toc / crossref / multicolumn` 六项，
而本版本一样都排不出来。TD-12 起 `matia build` 会**按 `docs/mta-spec.md §2` 拒绝打开**
（`MT-1005`，exit 1，不产出 PDF）。**那个拒绝是对的**——为了「看到 PDF」去放宽特性门，
等于把刚建立的诚实又丢掉一次。

所以 A-10 需要一份「特性门放行、但内容真的能排出来」的文档：

| 项 | 本文件 | B1 压力书 |
|---|---|---|
| `features_required` | **完全不写** | 声明 6 项 |
| 节点类型 | 只用 `Heading` / `Paragraph` | 20 种（含表格/公式/图/目录） |
| `matia build` | **成功**，出真实多页 PDF | **拒绝**，MT-1005 |
| 用途 | 验「语义树 → layout → PDF」这条主路径 | 验语义树完整性与边界覆盖 |

## 生成

```bash
python3 bench/a10-minimal/make_book.py     # 写 book.mta（字节可复现）
```

## 验收

```bash
matia build bench/a10-minimal/book.mta -o /tmp/a10.pdf
# → 已导出 /tmp/a10.pdf（2 页 / 19 块 / 1573 字形（T-072 编号默认后 +5） / ... 字节）
pdfinfo /tmp/a10.pdf | grep Pages          # Pages: 2
pdftotext /tmp/a10.pdf - | head -3         # 文本层可提取
```

`book.mta` 的 `manifest.json` 里**没有** `features_required` 这个键，这是刻意的：
TD-12 的特性门对「未声明必需特性」的文档一律放行（`test_doc_features_empty_requirement_always_ok`）。
