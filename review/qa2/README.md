# QA2 交付：质量门评审 + 补丁（评审快照 2026-12-12 13:20）

> 本目录只放**新增**文件，不改 `crates/` 下任何现有文件（评审期间其他 agent 正在改
> `e2e_typeset.rs` / `layout.rs` / `svg.rs`，直接改会撞车）。
> 落地命令在文末，一条一条执行即可。

## 文件 → 目标位置

| 本目录文件 | 目标路径 | 现状（实测） |
|---|---|---|
| `e2e_content.rs` | `crates/matia-cli/tests/e2e_content.rs` | 3 绿 1 红（红的是真 bug：换页判定晚了一行，见下） |
| `dual_layout_content.rs` | `crates/matia-core/tests/dual_layout_content.rs` | 当前 3 绿（并行改动已修掉 deck id=0）；它仍能在 id 冲突/内容被换/被截时红 |
| `gate_g6_typeset.rs` | `crates/matia-core/tests/gate_g6_typeset.rs` | 红：行宽误差 7.30%、PDF 无文本层（设计如此，门就该红） |
| `proptest_invariants.rs` | `crates/matia-core/tests/proptest_invariants.rs` | 9 绿 2 红：①行宽超 0.5%（反例 `"，，，中，  abc中，x1，中中中"`@30pt，35000 vs 30000）②行尾出现禁尾字符（反例 `"中Latin（（2026《Latin中中"`@70pt） |
| `check-dead-fn-callers.py` | `tools/check-dead-fn-callers.py` | 3 个未挂账死代码：`Tree::to_canonical` / `Tree::from_canonical` / `Length::from_pt` |

已在 `tools/` 直接落地（新文件，无冲突）：

- `tools/check-assert-strength.py` —— 断言强度自检（现在报 2 条不达标）
- `tools/gate-g6-typeset.sh` —— G6 排版不变量门（跑上面的 gate 测试）
- `tools/check-verify-manifest.sh` + `tools/verify-manifest.lock` —— 清单条目防删
- `review/qa2/` 里的 `check-dead-fn-callers.py` 也建议复制到 `tools/`

## proptest 依赖

```toml
# crates/matia-core/Cargo.toml
[dev-dependencies]
proptest = "1"
```

## 落地

```bash
cd "$(git rev-parse --show-toplevel)"
cp review/qa2/e2e_content.rs        crates/matia-cli/tests/
cp review/qa2/dual_layout_content.rs crates/matia-core/tests/
cp review/qa2/gate_g6_typeset.rs     crates/matia-core/tests/
cp review/qa2/proptest_invariants.rs crates/matia-core/tests/
cp review/qa2/check-dead-fn-callers.py tools/
printf '\n[dev-dependencies]\nproptest = "1"\n' >> crates/matia-core/Cargo.toml
# 依赖上面的 layout.rs 两处修复（换页前置 + 演示版块号），否则 3 条会红
cargo test -p matia-core --test dual_layout_content
cargo test -p matia-cli  --test e2e_content
bash tools/gate-g6-typeset.sh
python3 tools/check-dead-fn-callers.py
python3 tools/check-assert-strength.py
bash tools/check-verify-manifest.sh
```

## 需要的源码修复（两处，共 17 行）

### 1) `layout_slides` 丢掉全局块号 → 演示版所有块 id=0

`crates/matia-core/src/layout.rs`：

```rust
// 原：for b in blocks { ... pages.extend(one.pages); }
for (i, b) in blocks.iter().enumerate() {
    let one = layout_blocks(std::slice::from_ref(b), font, setup);
    glyph_count += one.glyph_count;
    for mut page in one.pages {
        for blk in &mut page.blocks {
            blk.id = BlockId(i as u32); // 逐块调用时 block_seq 恒为 0
        }
        pages.push(page);
    }
}
```

### 2) 换页判定在"行落地之后" → 每页最后一行可能落在版心外

实测：A4 版心 700.158pt，第 0 页最后一行基线 708.750pt（溢出 8.59pt）。
`crates/matia-core/src/layout.rs` 的行循环里，把换页块**移到** `let baseline = ...` 之前：

```rust
// 换页：必须在“本行落地之前”判断，否则溢出页的行会留在上一页
if !current.blocks.is_empty() && cursor_y + line_h > setup.content_height() {
    current.blocks.push(block);
    pages.push(current);
    current = Page { blocks: Vec::new() };
    cursor_y = Length::ZERO;
    block = Block { id: BlockId(block_seq), kind, lines: Vec::new(), top: Length::ZERO };
}

let baseline = cursor_y + line_h;
// ...原有落行代码...
cursor_y = baseline;
from_glyph = end_glyph;
```

## 变异测试（证明新断言真能抓错）

`review/qa2/` 里没有放这个脚本，因为它会改源码：跑法见本次评审回复的表格第 6/7 行。
实测结论（8 个变异体，老 e2e 4 条只有 1 个能抓）：

| 变异 | 老 e2e(4) | 新 e2e_content(4) | 新 dual_layout(3) | G6 门 | core lib |
|---|---|---|---|---|---|
| 行高丢 1.5 行距 | 绿 | 红 | 绿 | 红 | 绿 |
| 基线不累加 | 绿 | 红 | 绿 | 红 | 绿 |
| 断行宽度×10 | 绿 | 绿 | 绿 | 红（断行忠实性 4 块） | 绿 |
| 正文截一半 | 绿 | 红 | 红 | — | 绿 |
| 分页阈值×10 | 绿 | 红 | 绿 | 绿 | 绿 |
| 演示版 id=0 | 绿 | 绿 | 红（3 条） | 绿 | 绿 |
| 禁则全放开 | 绿 | 绿 | 绿 | 红 | 红（已有 1 条） |
| PDF 漏一半字形 | 红 | 红 | 绿 | — | 绿 |

## 评审期间观察到的并行改动（快照差异）

- `crates/matia-core/src/layout.rs`：13:14 之后新增 `layout_blocks_at(..., id_offset)`，
  `layout_slides` 改为按块递增 offset —— **演示版 block id 全为 0 的缺陷已被并行修复**。
- `crates/matia-cli/tests/e2e_typeset.rs`：从 4 条变 6 条，新增"块 id + 字形序列"与"/Count 页数"两条。
- `crates/matia-core/src/layout.rs` 的 `test_dual_layout_block_sequence_identical` 已从"只比 kind"
  改为比 `(id, gid 序列)`。
- 仍未修：`layout_blocks_at` 里换页判定仍在落行之后（行 435），本目录 `e2e_content.rs` 的第 4 条断言就是抓它。
