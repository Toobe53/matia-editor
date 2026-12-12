# STD-R · 交付规范

> 族前缀 `STD-R`。权威来源：`Matia-产品开发文档-v1.1.md` §21（交付切片 S1–S5）、§25（范围冻结）、§13（提交与 PR）、
> §33 C（PR 模板），`docs/dev/architecture-review-2026-12.md` §二/§六（切片验收的真实状态）、
> `docs/dev/output-matrix.md`（四形态输出契约）。
> 本文件由 `tools/check-standards.py`（G2c）解析：表格格式固定，检查方式只能取 `00-index.md` §2 的标记。

## 1. 适用范围

切片划分与验收、关键路径、范围冻结条款、PR 大小与描述，以及"什么才算交付物"的判定。

## 2. 规则表

| 编号 | 等级 | 规则 | 检查方式 | 违反示例 |
|---|---|---|---|---|
| STD-R01 | MUST | 每 2 周一个能给人看的可交付切片；PR ≤ 3 天工作量，超过就拆（§17.1 / §13） | REVIEW | `git show --stat HEAD => 7 files changed, 1204 insertions(+), 96 deletions(-)` |
| STD-R02 | MUST NOT | M2（2028-12）前不得新增输出形态或文档节点类型；要加必须先砍一个并在 PRD §4 标明替换关系（§25） | REVIEW | `pub enum NodeKind { …, MathBlock }`（第 41 种节点，冻结条款外新增） |
| STD-R03 | MUST | 每个切片必须有"外部人做一次动作"的验收人与验收动作；没有外部动作的只是可演示状态 | DOC 本文件 §3 切片表校验（S1–S5 五行齐全且验收人/动作非空） | 切片表 `验收人` 列留空，`验收动作` 只写 `自测通过` |
| STD-R04 | MUST | 中间件不算交付物：S2 双版式合并进 S1 的一行验收，不单独发包 | DOC 本文件 §3 S2 行必须标注"不是交付物" | `cp out/deck.pdf release/S2-已交付.pdf`（把中间件发包） |
| STD-R05 | MUST | 延期不得归零：任何一环延期，前面已交付的切片必须仍在手（不回滚、不回收） | REVIEW | `rm -f release/S1-讲义.pdf  # 表格延期，S1 一并撤下` |
| STD-R06 | MUST | S1 的阻塞项（字体子集嵌入 + PDF 文本层）优先于任何新功能：47 页 31.7MB 且 `pdftotext` 为空 = 不可交付 | G4 test_render_font_embed_required | 先做 `.mdeck` 播放器，PDF 仍是 296KB/页且无文本层 |
| STD-R07 | MUST | 切片验收判据必须可机器判定（页数、逐格差异、行宽误差），不接受"看起来好了" | G4 test_e2e_pdf_page_count_matches_layout | `assert!(pdf.len() > 0, "版面观感良好");  // 实为 1 页，S1 要求 3 页` |
| STD-R08 | MUST | 交付件必须断网可用（`.mdeck`/HTML 资源全内联，不请求外部 CDN） | G4 test_e2e_html_is_self_contained | `HTML: <link href="https://cdn.example.com/katex.css">`（断网即掉版式） |
| STD-R09 | MUST | 演示版一块一屏；只有块高超过版心时才允许拆到多屏并告警 | G4 test_slide_one_block_per_page | `for line in block.lines { new_slide(); place(line); }`（一句一行一屏） |
| STD-R10 | MUST | 五个幻灯片预设尺寸必须与 `docs/dev/dual-layout.md` §2 表一致（16:9 = 338.7×190.5mm） | G4 test_slide_preset_sizes | `let w = Length::from_mm(340);`（用 340 近似 338.7，与文档表不符） |
| STD-R11 | MUST | PR 描述必须用模板回答"五个必答"并逐项勾 8 道门（§13.3 / §33 C） | DOC `.github/pull_request_template.md` 必答与门禁段校验 | `## 改了什么（一句话）` 下只写 `fix bug`，`## 改了哪个不变量` 段留空 |

## 3. 交付切片与真实验收人（§21，唯一权威表）

**判据**：一个切片如果没有"外部人做一次动作"，它只是可演示状态，**不是交付物**。

| 切片 | 交付物 | 真实验收人 | 验收动作（外部人做一次） | 现状 |
|---|---|---|---|---|
| S1 讲义页 | 3 页 A4 PDF（可打印） | 教研组老师 + 打印店 | 实打 A4 双面；`pdffonts` 全嵌入；`pdftotext` 非空；页数=3 | ❌ 1 页 / 文本层空 / 无嵌入 |
| S2 双版式 | S1 + 16:9 演示 PDF | 没有人（S2 是 S3 的中间件，不是交付物） | 合并进 S1 作为一行验收，不单独发包 | ⚠️ 能出 6 屏，每屏右侧空白 |
| S3 演示包 | S2 + `.mdeck`（离线播放 + 翻页 + 讲稿） | 讲课老师 | 拔网线双击 → 投屏全屏 → 讲稿 → 连翻 10 页 <50ms | ❌ 0 行代码 |
| S4 表格 | S3 + PDF 表格 + `.xlsx`/`.csv` | 教研员 | 开 `.xlsx` 改一格，与 PDF 逐格比对 | ❌ 表格 0 行 |
| S5 中文细节 | S4 + 标点挤压/首行缩进/两端对齐 | 排版审校 | 200 段行宽误差 ≤0.5%、禁则违规 0 | ❌ 一致率 12.5% |

**真实验收人定义**：不在本仓库写代码的人，且他能独立执行"验收动作"这一列的命令/操作。
自查、自测、AI 评审**都不算**验收人。

**关键路径（决定最早能发现问题的时点）**：字体子集 + 文本层（S1）→ shaping（S5 行宽）→ 表格两 pass（S4）。
shaping 未完成时 S5 无法达标；表格布局未落地时 S4 0 行——两者都在关键路径上，插队做别的等于把风险推到交付前。

**§25 范围冻结（M2 前）**：现有输出形态 10 种（PDF/SVG/tex/HTML/docx/pptx/EPUB/`.mdeck`/`.xlsx`/`.csv`），
文档节点类型 40 种；新增必须先砍一个，并在 PRD §4 标明替换关系。

## 4. 反例与正例（代码）

### R02 范围冻结

```rust
// ❌ 反例：冻结条款外新增第 41 种节点，布局/渲染/校验三处都要跟着改
pub enum NodeKind { Paragraph, Heading, /* … 40 种 … */, MathBlock }

// ✅ 正例：先砍（图注并入 Figure.caption），再在 PRD §4 写替换关系，同 PR 里改 1 处转换表
pub enum NodeKind { Paragraph, Heading, Figure, /* … 保持 40 种 … */ }
```

### R09 一块一屏

```rust
// ❌ 反例：按行分屏 → 一句一屏，讲师要按 8 次下一页才讲完一段
for line in block.lines { slides.push(Slide::new(line)); }

// ✅ 正例：一块一屏；仅当块高超过版心时拆屏并给出警告
if block.height <= setup.content_height {
    slides.push(Slide::from_block(block));
} else {
    warn!(block_id = block.id, "块超高，已按行拆分到多屏");   // 唯一例外，且必须告警
    split_block_to_slides(block, &mut slides);
}
```

### R10 预设尺寸

```rust
// ❌ 反例：手写近似值，与 dual-layout.md §2 的表不一致（16:9 是 338.7mm 不是 340mm）
let slide_width = Length::from_mm(340);

// ✅ 正例：预设表是唯一来源，测试逐项比对文档表
const SLIDE_16X9: PageSetup = PageSetup::slide(Length::from_milli(338_700), Length::from_milli(190_500));
```

## 5. 检查方式落地

| 标记 | 实际执行 | 失败长什么样 |
|---|---|---|
| DOC | `tools/check-standards.py`：§3 切片表必须含 S1–S5 五行、验收人与验收动作非空、S2 标注"不是交付物"；PR 模板必答段必须在 | `❌ 06-delivery.md 切片表缺 S4 行` / `❌ PR 模板缺少"改了哪个不变量"` |
| G4 | `cargo test --workspace`：`test_render_font_embed_required`、`test_e2e_pdf_page_count_matches_layout`、`test_e2e_html_is_self_contained`、`test_slide_one_block_per_page`、`test_slide_preset_sizes` | 预设尺寸与表不符 → `test_slide_preset_sizes` 红 |
| REVIEW | PR 勾选项（§6） | 勾选项未勾 → G2c 报错 |

## 6. PR 模板勾选文案（与 `.github/pull_request_template.md` 逐字一致，G2c 比对）

- [ ] STD-R01 本次改动 ≤ 3 天，属于某个可交付切片
- [ ] STD-R02 没有新增输出形态或文档节点类型（M2 前冻结）
- [ ] STD-R05 没有回收已交付的切片（延期不归零）
