# B1 压力书 · 编写 checklist

> 目标：100 页 A4，**每一类边界至少出现 2 次**。它是 M1 的验收物，不是示例文档。
> 写完后用 `matia verify` 六项检查逐项打勾（见开发文档 §27.1）。
>
> **当前状态（任务 A-08 完成）**：以下 36 类边界全部落地，每类在正文中出现 ≥ 2 次，
> 实测数据见文末「验收结果」。一键复核：
>
> ```bash
> export CARGO_TARGET_DIR=target/w5
> bash bench/b1-stress-book/verify.sh; echo "exit=$?"
> ```
>
> 说明：`matia verify --check all` 目前只实现 4 项检查（根节点 / id 唯一 / 版本可读 / 有标题），
> 尚未实现「悬空引用」等项，因此本表的「0 悬空引用」由 `verify.sh` 第 10 项
> （`check_claims.py` 的 A 组）逐条解析引用后证明，而不是由 `matia verify` 证明。

## 必须有（逐项打勾）

### 页面与分页
- [x] 三级目录（章/节/小节），页码自动生成，改章序后仍正确 — 标记 `B1:toc-3level`（×4），条目 `TocEntry{level, target, page:auto}`
- [x] 奇偶页页眉不同（奇数页=章名，偶数页=书名） — `B1:header-odd-even`（×2），节属性 `header_odd` / `header_even`
- [x] 章节从奇数页开始（含插入空白页） — `B1:chapter-odd-start`（×7），节属性 `start_parity=odd` + `blank_page=true`
- [x] 至少 3 处"段落跨页"：孤行/寡行阈值各出现一次 — `B1:widow-orphan`（×2），阈值 2 行
- [x] 至少 1 处"标题在页底"被强制推下页 — `B1:heading-page-bottom`（×3）

### 表格
- [x] 跨页表格 × 3（3 行、10 行、30 行各一），表头自动重复 — `B1:table-span-3`（×7）/`-10`（×10）/`-30`（×3），`repeat_header=true`
- [x] `rowspan` 跨越分页断点 × 1（验证续格重建） — `B1:table-rowspan-break`（×3），表 2-2 / 4-3 / 6-1
- [x] 空单元格、超长单元格（含换行）各 1 — `B1:table-empty-cell`（×2，真空 2 格）/ `B1:table-long-cell`（×2，含换行 31 格）
- [x] 表注（"注：……"）在表下方 — `B1:table-note`（×23），`note_position=below` + 独立 `Text` 节点

### 图与题注
- [x] 图在页底、题注不能分离 × 2 — `B1:figure-page-bottom`（×5），`placement=bottom`
- [x] 图目录（FigureList）条目完整 — `B1:figure-list`（×3），12 条与正文题注同源（`catalog.py`）
- [x] 多子图 a/b/c 各带子题注 × 1 — `B1:figure-subfig`（×11），`FigureSub{label}` ×28

### 公式
- [x] 行内公式 20 处（含分式、上下标、希腊字母） — `B1:math-inline`（段落 713 个，含分式/上下标/希腊字母 408 个）
- [x] 块级公式 10 处（含矩阵、cases、积分） — `B1:math-block`（×36；矩阵 6、cases 2、积分 1、求和 8）
- [x] 行内含公式的行高不被撑大（depth 参与行高） — `B1:math-lineheight`（×5）
- [x] 公式编号 + 交叉引用（"见式 (3-2)"） — `B1:math-eqref`（×18）/ `B1:xref-eq`（×5），共 36 个编号

### 中英混排与标点
- [x] 中文段落含 30 处以上标点（验证挤压与避头尾） — `B1:punct-dense`（×5，实测最少 37 个标点）
- [x] 中英混排段落（数字、英文缩写、单位）10 段 — `B1:cjk-latin-mix`（×14，剔除公式后仍含英文单词）
- [x] 超长英文单词 / URL × 2（验证预切） — `B1:long-word-url`（×3，含 1 条长 URL 与 2 个 ≥40 字符标识符）
- [x] 连续标点（`。」`、`（注）`）× 5 — `B1:punct-consecutive`（×6）

### 交叉引用与编号
- [x] 图、表、式、章、节编号各出现，且改序后全部更新 — `B1:xref-figure`（×10）/`xref-table`（×18）/`xref-eq`（×5）/`xref-chapter`（×12）/`xref-section`（×49）
- [x] 故意留 0 悬空引用（`matia verify` 检查项 5） — `B1:xref-clean`（×3）；`check_claims.py` A 组实测 261 处引用、0 处悬空

### 结构边界
- [x] 空章节 × 1（只有标题没有正文） — `B1:struct-empty-section`（×2：§2.6、§6.6）
- [x] 单页只有一行 × 1 — `B1:struct-single-line-page`（×2，两处扉页，所在节可排版节点确为 1）
- [x] 页脚 + 页码 + 脚注 三者同页 × 1 — `B1:struct-footer-folio-footnote`（×2）
- [x] 脚注 10 条同页（验证脚注区溢出策略） — `B1:struct-footnote-10`（×2：§2.5.2、§5.4.2 各挂 10 条）

### 双栏（M2 前可先留占位）
- [x] 单栏切双栏、双栏切单栏各 1 处 — `B1:col-switch-2`（×2：§6.1、§7.5）/ `B1:col-switch-1`（×2：§6.4、第 7 章小结）
- [x] 双栏下的跨栏图 × 1 — `B1:col-span-figure`（×2：图 6-1、图 7-3，`span=page`）

## 交付形态
- [x] `book.mta`（zip：`manifest.json` + `content.canonical`；另附 `content.json`（spec §3 最终形态，带 props）与 `meta/checksums.txt`）
- [x] 每类边界在文中用注释标出，便于 `grep` 定位：`<!-- B1:table-span-30 -->`

## 验收结果（`bash bench/b1-stress-book/verify.sh` 实测）

| 项 | 值 |
|---|---|
| 节点数 | 2363（要求 ≥ 100） |
| zip 条目 | manifest.json / content.canonical / content.json / meta/checksums.txt，全部 STORE |
| 正文总字符 | 130005（可排版 107682 字符） |
| 正文字数页（`matia typeset` 实测） | 74 页 |
| 表格/图/目录/索引/公式/换章折算 | +30 页 |
| **合计（估算）** | **约 104 页** |
| 边界类数 | 36 类，每类 ≥ 2 次（合计 674 处标记，最少的一类 2 次） |
| 交叉引用 | 261 处，0 处悬空 |
| `matia verify --check all` | 4/4 通过 |
| 生成物可复现 | 重新生成与提交版本 sha256 相同 |

## 生成与校验

```bash
# 重新生成（内容模块 → book.mta）
python3 bench/b1-stress-book/build_book.py

# 只打印统计，不写盘
python3 bench/b1-stress-book/build_book.py --stdout

# 全量验收（10 项，必须 exit 0）
CARGO_TARGET_DIR=target/w5 bash bench/b1-stress-book/verify.sh
```

- 内容源：`content_front.py`（前置/目录）、`content_ch1..7.py`（七章）、`content_back.py`（附录 A/B）、
  `content_sol1..5.py`（附录 C–H）、`content_index.py`（索引）
- 共享数据：`outline.py`（章/节/小节大纲，目录与标题的唯一来源）、`catalog.py`（图/表清单）
- 校验器：`check_structure.py`（结构）、`check_claims.py`（实质断言）、`measure_pages.py`（抽正文喂给 typeset）
- 打包只用 `python3` 标准库 `zipfile`，无第三方依赖
