# 任务分派文档（Work Split）

> 用途：把仓库里**已写成文字**的待办（19 条技术债 + 切片 S1–S5 剩余 + 四类输出 + 三端壳 + i18n）
> 拆成**能同时派给不同 worker、互不覆盖文件**的任务单元。
>
> 判据来源（只引用已有东西，不新造仪式）：
> `docs/tech-debt.md`（19 条债）· `docs/dev/architecture-review-2026-12.md` §二/§六（S1–S5、缺口数字）·
> `Matia-产品开发文档-v1.1.md` §21–§26 · `docs/dev/output-matrix.md` · `docs/verify/*.verify.md` ·
> `docs/dev/standards/06-delivery.md`（STD-R）· `tools/`、`Makefile`、`scripts/`。
>
> **本文件不新增验收手段。**「验收命令」列全部是仓库里已经存在的东西：
> `cargo test` / `make gates` / `bash tools/*.sh` / `python3 tools/*.py` / `matia` 子命令 / `pdftotext`·`pdfinfo`·`pdffonts`·`zipinfo`。
> 唯一允许新增的是**测试函数**（ADR-0013 的全部方法就是「一条不变量配一个测试」），
> 因此「新增测试」在表里写成 `<新增测试名>`，改名/搬位置时**保持测试名不变**，避免触碰清单锁。

## 0. 派活前先看的实测基线（2026-12-12 14:30–15:05 当场跑的；期间仓库被别人推进了两次）

| 项 | 命令 | 实测 | 结论 |
|---|---|---|---|
| 测试总数 | `cargo test --workspace -- --list \| grep -c ': test$'` | **133** | 文档写 128，已漂移 |
| 清单 | `bash tools/check-verify-list.sh` | 清单 **120** 条 / 测试 130 / 缺失 0（14:33 时是 115：`7f76712` 加了 5 条） | 派活前以当场输出为准 |
| G1 fmt | `cargo fmt --all --check` | 绿（14:40 时曾红：`undo.rs` 未格式化，已被 commit `7f76712` 收口） | 见 §0.1 |
| G2d | `python3 tools/check-dead-code.py` | 绿（14:40 时曾红：`from_diff` 无生产调用者） | 见 §0.1 |
| 其余 7 道 | 见 §3 | 绿（含 G6 PASS：`/Font=5`、`/ToUnicode=1`、PDF 1,555,032 B） | |
| 死代码 allowlist | `grep -vcE '^\s*#\|^\s*$' tools/dead-code-allowlist.txt` | **32** 行（TD-01:5 / 02:2 / 03:3 / 04:4 / 05:4 / 06:5 / 07:1 / 09:1 / 10:7） | 见 R-08 |
| `make gates` | `make gates` | **退出码 0（12 道全绿）** | 本文件写完后当场跑过 |
| 样张 | `bash scripts/sample.sh` | 1 页 / 6 块 / 283 字形 / **322,265 B**；`pdftotext` 中文可读；`pdffonts`=`Type 3, emb=yes, sub=no` | S1 缺 3 页 + 子集 |
| 演示版 | `matia typeset … --deck` | 6 页 / 960×540 pt | S2 已可出 |
| 主路径 | `matia build <book.mta> -o x.pdf` | PDF 正文就是 `skeleton build：真实排版在 M1 实现` | **`.mta`→PDF 主路径 0 行**（§1 A-10） |
| i18n | `crates/matia-i18n/src/lib.rs` | `ENTRIES` **8** 条；命令表 **230** 条（230 `id` + 230 `title_key`）；错误码 **13** 个 | 「460」= 命令表的 460 个字符串（稳健性审查 R-01），不是 460 个缺键 |
| 壳 | `ls shells` | 不存在 | 三端壳是纯绿地方 |
| 基线 | `bash tools/check-baseline.sh` | `SKIP: 尚无基线清单` | G7 在空跑 |
| 字体 | `ls assets/fonts` | 宋/黑 2 套（霞鹜文楷缺，`FONTS.md` 记 2/3） | |

### 0.1 已经闭环、不要再派的事（避免重复劳动）

| 项 | 状态 | 证据 |
|---|---|---|
| **TD-09 撤销栈 9.22MB/步** | **已修复并验证** | commit `7f76712`（`undo.rs` 362 行改动 + `docs/verify/verify.verify.md` +6 条 + 清单 115→120、测试 128→133）；`cargo fmt --check` 与 `python3 tools/check-dead-code.py` 均绿；`cargo test -p matia-presenter undo` 6 条绿 |
| 4 条契约测试（§24 M2） | 已存在 | `test_contract_page_setup_fields` / `test_contract_format_version_range` / `test_contract_break_semantics` / `test_contract_page_point` 均在 `cargo test --list` 里 |
| PDF 文本层 | 已存在 | `pdftotext out/sample/lesson.pdf -` 能读出中文章节（10 行命中 CJK）；G6 度量 `/ToUnicode=1` |
| 两端对齐 | 已存在 | `test_layout_justify_fills_measure` 绿；G6「行宽误差最大值=0‰」 |
| 单写者/并发边界的细化 | 另有专文 | `docs/dev/module-ownership.md`（14 个单写者文件 + 11 个只读共享文件 + `CARGO_TARGET_DIR` 规则）；本文件 §1 规则 3 与 §2 的并发结论与它一致，冲突时以它为准 |

**工作树在写本文件期间被别人推进过**（`git log`: `7f76712` 14:34）。`docs/dev/api-narrowing-plan.md` §1.5 已记录
「四个 agent 同时在改同一棵工作树」。**每批开工前必须由 integrator 执行 `git status --short` 并在下方任务表里划掉已被改走的文件。**

---

## 1. 任务单元表

**读表规则**

1. 「触碰的文件（独占）」= 该任务**唯一**可以写的路径。不在表里的文件，任务一律不许碰。
2. 文件被两个任务列到 → 表里已标 **串行**，并写明先后。没有标的才是真并行。
3. **单一写者文件（全局串行资源）**，任何任务碰它都要排队：
   `crates/matia-cli/src/main.rs`（每个子命令都落这里）· `crates/matia-cli/src/cmd/mod.rs`（每加一个子命令文件都要登记 1 行，**由 integrator 加**）· `crates/matia-core/src/layout.rs`（排版主循环）·
   `docs/verify/*.verify.md` + `tools/verify-manifest.lock`（清单锁）· `docs/tech-debt.md` · `Cargo.lock`。
4. 「估时」按交付评审的系数折算（算法 1.1× / 非算法 2.5× / 40% 返工），单位**人日**。
5. 每条验收命令末尾 `<新增测试名>` 指出必须新加的测试；`—删行` 表示同步从 `tools/dead-code-allowlist.txt` 删掉对应行。

### A 组：能立刻开工（11 个，批次 1）

| 编号 | 任务 | 交付物（可验收） | 依赖 | 触碰的文件（**独占**） | 估时 | 验收命令 | 可并行? |
|---|---|---|---|---|---|---|---|
| **A-01** | TD-03：删掉与 `Registry::Capabilities` 重复的能力检查（3 条债） | `PdfPlan`/`plan_pdf`/`validate_plan`/`count_glyphs` 从生产代码消失；`render/mod.rs` 的 4 条 `test_render_*` **同名**搬进 `registry.rs`（名字不变→不动清单锁） | 无 | `crates/matia-core/src/render/mod.rs` · `render/svg.rs` · `render/registry.rs` · `tools/dead-code-allowlist.txt`（删 3 行） | 0.5 | `cargo test -p matia-core \| tail -3; ! grep -rn 'plan_pdf\|validate_plan\|PdfPlan\|count_glyphs' crates/ --include=*.rs; python3 tools/check-dead-code.py; bash tools/check-verify-list.sh` | ✅ |
| **A-02** | TD-02：`verify` 规则库接进 `matia verify`（2 条债） | 新增 `--check rules`：`rule_heading_style` / `rule_ref_order` 被真实调用；违规 exit 1 | 无 | `crates/matia-core/src/verify/mod.rs` · `crates/matia-cli/src/main.rs`（**只加 2 行 dispatch**）· `tools/dead-code-allowlist.txt`（删 2 行） | 2 | `cargo run -q -p matia-cli -- verify out/b1.canonical --check rules; printf 'format_version\t3\nd-1\tDocument\t-\t0\t\n' > /tmp/nohd.canonical; ! cargo run -q -p matia-cli -- verify /tmp/nohd.canonical --check rules` | ⚠️ 与 A-10 串行，**A-02 先** |
| **A-03** | i18n 缺键：230 命令标题 + 13 错误码 × 5 语言 | `crates/matia-i18n/i18n/{zh-Hans,en,ja,ko,ar}.toml` + `ENTRIES` 生成；**`test_i18n_covers_all_command_title_keys`**（命令表 230 个 `title_key` ⊆ 键集，且 13 个 `error.MT-*` ⊆ 键集） | 无 | `crates/matia-i18n/src/lib.rs` · `crates/matia-i18n/i18n/`（新） · `crates/matia-i18n/Cargo.toml` | 6 | `cargo test -p matia-i18n; cargo test -p matia-i18n test_i18n_covers_all_command_title_keys; cargo test -p matia-presenter` | ✅ |
| **A-04** | TD-04：连续标点挤压接线（`compress_consecutive`） | `break_paragraph` 路径真的调用它；`。」` 等连续标点总宽 ≤ 1em（现有测试从「函数正确」升级为「排版里生效」） | 无 | `crates/matia-core/src/line/mod.rs` · `tools/dead-code-allowlist.txt`（删 1 行） | 3 | `cargo test -p matia-core line::; cargo test -p matia-core <新增 test_line_punct_compress_in_paragraph>; python3 tools/check-dead-code.py` | ✅ |
| **A-05** | tools：新增 R7「新增 `pub fn` 必须登记公开面」门 + 负控制 | `tools/check-code-rules.py` 加 R7；`tools/fixtures/` 放负控制用例；故意加一个未登记 `pub fn` 时脚本 exit 1 | 无 | `tools/check-code-rules.py` · `tools/fixtures/`（新） · `Makefile`（`gates:` 加一行） | 1.5 | `bash tools/check-code-rules.sh; bash tools/fixtures/r7-*.sh; echo "负控制 exit=$?"`（负控制脚本由本任务新建，必须 exit≠0） | ✅ |
| **A-06** | ABI 冻结 + TD-05/TD-06 接线（`undo_*`/`redo_*`/`peek_*`/`apply_txn`/`is_rtl` 共 10 个函数） | C ABI 补 `matia_undo` / `matia_redo` / `matia_save` / `matia_load`；`test_ffi_undo_roundtrip` 钉住「撤销后文档与 patch 前逐字段相等」 | 无（`undo.rs` 在途改动只需 rebase） | `crates/matia-ffi/src/lib.rs` · `tools/dead-code-allowlist.txt`（删 8 行：`undo_human/redo_human/peek_human` + TD-06 的 5 行；`is_rtl` 由 B-18..B-20 删、`within_ratio` 由 A-09 删） | 4 | `cargo test -p matia-ffi; cargo test -p matia-ffi <新增 test_ffi_undo_roundtrip>; python3 tools/check-dead-code.py` | ✅ |
| **A-07** | S1 机器侧：3 页讲义样张 + `sample.sh` 断言页数 | `docs/sample/lesson-3p.txt`（3 页份量）；`sample.sh` 末尾断言页数/文本层，页数不对 exit 1 | 无 | `docs/sample/` · `scripts/sample.sh` | 1 | `bash scripts/sample.sh docs/sample/lesson-3p.txt; pdfinfo out/sample/lesson-3p.pdf \| grep -q 'Pages: *3'; pdftotext out/sample/lesson-3p.pdf - \| grep -c '[一-龥]'` | ✅ |
| **A-08** | B1 压力书填满 100 页（`book.mta` 现 24 行） | `bench/b1-stress-book/book.mta` 覆盖 `CHECKLIST.md` 每一类边界 ≥2 次；节点数 ≥100 | 无 | `bench/b1-stress-book/` | 5 | `cargo run -q -p matia-cli -- dump-doc bench/b1-stress-book/book.mta -o /tmp/b1.canonical; [ "$(grep -c . /tmp/b1.canonical)" -ge 100 ]; cargo run -q -p matia-cli -- verify /tmp/b1.canonical --check all` | ✅ |
| **A-09** | G6 升级：200 段语料 + 首行缩进 + 行宽误差统计（M5「方向」信号） | `gate_g6_typeset.rs` 用 200 段量行宽误差并打印百分位；首行缩进 2em 断言 | 无（合成语料，A-08 后可换真实语料） | `crates/matia-core/tests/gate_g6_typeset.rs` | 3 | `bash tools/gate-g6-typeset.sh; cargo test -p matia-core --test gate_g6_typeset -- --nocapture \| grep -E '^G6 '` | ✅ |
| **A-10** | `.mta` → PDF 主路径接真实排版（`cmd_build` 去占位） | `matia build book.mta -o x.pdf` 走 `Tree→layout_blocks→Registry::export(Pdf)`；输出不再是 `skeleton build` | 无 | `crates/matia-cli/src/main.rs`（`cmd_build` 段）· `crates/matia-cli/src/pdfwrite.rs` | 3 | `cargo run -q -p matia-cli -- build bench/b1-stress-book/book.mta -o /tmp/b1.pdf; pdfinfo /tmp/b1.pdf \| grep -q 'Pages:'; ! pdftotext /tmp/b1.pdf - \| grep -q 'skeleton build'; pdftotext /tmp/b1.pdf - \| grep -c '[一-龥]'` | ⚠️ 与 A-02 串行，**A-02 先** |
| **A-13** | M4 第一步：`Block.height` + `Page.notes/columns` 三字段 + 契约测试先行 | 三个字段存在且被 `layout` 填真值；`test_contract_block_height_and_page_fields` 先绿；**行为零变化**（PDF 字节相同） | 无 | `crates/matia-core/src/layout.rs` · `crates/matia-core/src/page/mod.rs` · `crates/matia-core/tests/contracts.rs` | 5 | `shasum -a 256 out/sample/lesson.pdf > /tmp/before.sha` →改→ `bash scripts/sample.sh; shasum -a 256 -c /tmp/before.sha; cargo test -p matia-core contract` | ✅（layout.rs 队列头，独占至批次 2） |
| **A-15** | 门禁断裂实验：R1 禁 f32/f64、R2 禁 unwrap/expect/panic!/println!、G5b 清单锁 | 三个负控制（双向 + 第 0 步自证）挂进 `make gates`；**顺带修 R1 的半瞎**：`\bf32\b` 匹配不到 `1.0f32`（`0` 与 `f` 之间无词边界），补 `\d(?:f32|f64)\b` | 无 | `tools/check-code-rules.py` · `tools/fixtures/r1-float/` · `tools/fixtures/r2-unwrap/` · `tools/fixtures/manifest-negative.sh` · `Makefile` | 1 | 三个夹具「改前红 / 改后绿」+ 全仓复跑不变 | ✅ |
| **TD-01a** | 孤寡行接线：`layout` 的分页点调 `page::para_split_allowed`，不许断时把断点前移（撤到一行不剩 = 整块推下页） | 跨页块不留空片段/孤行/寡行 | 无 | `crates/matia-core/src/layout.rs` · `crates/matia-core/src/page/mod.rs`（只读） · `crates/matia-core/tests/widow_orphan.rs`（新） · `tools/dead-code-allowlist.txt`（删 1 行） | 2 | `cargo test -p matia-core --test widow_orphan`：改前红（3 类缺陷）、改后绿；`bash scripts/sample.sh` 字形数 4848 不变（无内容丢失） | ✅ |
| **TD-01b/c/d** | 表格跨页 / 浮动体 / 栏平衡的接线 | 各自的不变量 | TD-01a | `page/mod.rs` 已备好 `table_split_allowed` / `float_area_ok` / `balance_columns` | 各 1–2 | 各自夹具「改前红 / 改后绿」 | ⏳ 分别等表格、浮动体、分栏落地 |
| **A-14** | R3 的字面量剥离不认「反斜杠续行」→ 假阳性 | `check-code-rules.py` 剥字符串用 `"(?:\\.|[^"\\])*"`，遇到 Rust 的 `\` 续行会把后面的**字符串内容**漏成代码（实测：`print_help()` 里一句「禁 unsafe」被判违规）。正则补 `\\\n` 一支，并配负控制夹具 | 无 | `tools/check-code-rules.py` · `tools/fixtures/r3-continuation/` · `Makefile`（gates 加一行） | 1 | `bash tools/fixtures/r3-continuation/run.sh`：夹具自证（老正则漏剥、新正则不漏）+ 基线绿 + 续行夹具不误报 + 真 unsafe 必红 + 移除后恢复绿 | ✅（A-10 之后落地）

### B 组：需要前置（21 个，批次 2–5；首行 A-11 是 A 组漏下来的基线任务）

| 编号 | 任务 | 交付物（可验收） | 依赖 | 触碰的文件（**独占**） | 估时 | 验收命令 | 可并行? |
|---|---|---|---|---|---|---|---|
| **A-11** | 视觉基线管线首次跑通（G7 从 SKIP 变 PASS） | `baselines/desktop/b1/` + `baselines/MANIFEST.sha256`；`check-baseline.sh` 出「G7 通过」 | A-10（要真实 PDF，不要占位） | `baselines/`（bless 由人执行，见 `tools/bless-baseline.sh`） | 1+人工 | `bash scripts/sample.sh; mkdir -p out/b1 && pdftoppm -png -r 100 out/sample/lesson.pdf out/b1/page; bash tools/bless-baseline.sh b1; bash tools/check-baseline.sh` | ✅ |
| **B-01** | M4-2：pass1「组盒」抽到 `layout/build.rs` | `layout_blocks_at` 的「取段落→shaping→建 KP 项→断行」搬进 `build.rs`；`layout.rs` 只剩编排 | A-13 | `crates/matia-core/src/layout/build.rs`（新） · `crates/matia-core/src/layout.rs` · `crates/matia-core/src/lib.rs` | 8 | `shasum -a 256 out/sample/lesson.pdf > /tmp/before.sha; cargo test -p matia-core; bash scripts/sample.sh; shasum -a 256 -c /tmp/before.sha` | ⚠️ layout.rs 串行（B-02 前） |
| **B-02** | M4-3：pass2「分页」抽到 `layout/stack.rs` | 分页/孤行/浮动体放置有独立入口 `stack_pages(Vec<Block>, &PageSetup) -> Vec<Page>` | B-01 | `crates/matia-core/src/layout/stack.rs`（新） · `crates/matia-core/src/layout.rs` · `crates/matia-core/src/lib.rs` | 10 | 同 B-01（字节相同 + `cargo test -p matia-core layout::`） | ⚠️ layout.rs 串行 |
| **B-03** | TD-01：接线 `page::paginate`（装箱回 `page/`） | `stack.rs` 调 `paginate(heights, page_height)`；allowlist 删 `paginate` 行 | B-02 | `crates/matia-core/src/page/mod.rs` · `layout/stack.rs` | 3 | `cargo test -p matia-core page::; python3 tools/check-dead-code.py; bash tools/gate-g6-typeset.sh` | ⚠️ 与 B-04/B-05/B-06 串行于 `page/mod.rs` |
| **B-04** | TD-01：接线孤行寡行 `para_split_allowed` | 断页判断走该函数；新增 e2e「10 行段落断在第 9 行后必须拒绝」 | B-02 | `crates/matia-core/src/page/mod.rs` · `layout/stack.rs` | 3 | `cargo test -p matia-core page::tests::test_widow_levels; cargo test -p matia-core <新增 test_e2e_widow_respected_at_page_break>` | ⚠️ 串行（B-03 后） |
| **B-05** | TD-01：接线分栏 `balance_columns` | `Page.columns` 真填值；两栏等高误差 ≤1 行 | B-02 | `crates/matia-core/src/page/mod.rs` · `layout/stack.rs` | 4 | `cargo test -p matia-core page::tests::test_multicolumn_balance; cargo test -p matia-core <新增 test_layout_two_columns_balanced>` | ⚠️ 串行 |
| **B-06** | TD-01：接线浮动体 `float_area_ok` | 浮动体占页比超 70% 时拒放（MT-2003） | B-02 | `crates/matia-core/src/page/mod.rs` · `layout/stack.rs` | 5 | `cargo test -p matia-core page::tests::test_float_area_limit; cargo test -p matia-core <新增 test_layout_float_area_limit_enforced>` | ⚠️ 串行 |
| **B-07** | S4 核心：表格布局 + TD-01 `table_split_allowed`（跨页表） | `layout/table.rs`：`Table` 节点 → 行盒；跨页表表头重复；`test_table_*` ≥6 条 | B-02 | `crates/matia-core/src/layout/table.rs`（新） · `crates/matia-core/src/page/mod.rs` · `layout/stack.rs` | 27 | `cargo test -p matia-core table::; cargo test -p matia-core <新增 test_table_header_repeats_across_pages>; bash tools/gate-g6-typeset.sh` | ⚠️ 与 B-04..B-06 串行于 page/mod.rs |
| **B-08** | TD-08 / S1 阻塞项：字体子集嵌入 | PDF 内嵌 TrueType/CFF 子集：`pdffonts` 三列全 `yes`；单页 ≤120 KB（现 322 KB） | 无 | `crates/matia-core/src/font/mod.rs` · `crates/matia-core/src/outline.rs` · `crates/matia-core/src/render/pdf.rs` | 25 | `bash scripts/sample.sh; pdffonts out/sample/lesson.pdf \| tail -n +3 \| awk '{print $4,$5,$6}'; [ "$(stat -f%z out/sample/lesson.pdf)" -le 120000 ]; cargo test -p matia-core <新增 test_render_pdf_font_is_subset>` | ✅（`pdf.rs` 与 B-09 串行） |
| **B-09** | PDF 印刷级：TrimBox/BleedBox + 大纲书签 + 元数据 | 页面对象含 `/TrimBox`、文档含 `/Outlines`；标题取自 `.mta` | B-08 | `crates/matia-core/src/render/pdf.rs` | 5 | `bash scripts/sample.sh; grep -c '/TrimBox' out/sample/lesson.pdf; grep -c '/Outlines' out/sample/lesson.pdf; cargo test -p matia-core <新增 test_render_pdf_has_trimbox_and_outline>` | ⚠️ 串行（B-08 后） |
| **B-10** | S3：`.mdeck` 打包器（ADR-0016 六条目） | `matia deck book.mta -o x.mdeck` → zip 含 `source.json`/`layout.bin`/`timeline.json`/`interactions.json`/`fonts/`/`player.html` | A-10 · A-13 | `crates/matia-core/src/render/mdeck.rs`（新） · `render/registry.rs`（+1 行） · `crates/matia-cli/src/cmd/deck.rs`（新；`cmd/mod.rs` 与 `main.rs` 的登记行由 integrator 加） | 12 | `cargo run -q -p matia-cli -- deck bench/b1-stress-book/book.mta -o /tmp/x.mdeck; zipinfo -1 /tmp/x.mdeck \| sort \| tr '\n' ' '; unzip -p /tmp/x.mdeck source.json \| grep -c sha256` | ✅（registry.rs 单点 +1 行） |
| **B-11** | S3：`.mdeck` 播放器 `player.html`（离线/翻页/全屏） | 单文件、零外链；`test_e2e_mdeck_player_is_offline` 断言无 `http://`/`https://` | B-10 | `crates/matia-core/src/render/player.rs`（新） | 10 | `cargo test -p matia-core <新增 test_e2e_mdeck_player_is_offline>; unzip -p /tmp/x.mdeck player.html \| grep -c 'https\?://'`（必须 0） | ⚠️ 与 B-12/B-13 串行于 player.rs |
| **B-12** | S3：演讲者视图（讲稿/计时/下页预览/激光笔） | 讲稿字段从 `.mta` 批注取；演讲者窗口与投屏 `BroadcastChannel` 同步 | B-11 | `crates/matia-core/src/render/player.rs` | 12 | `cargo test -p matia-core <新增 test_e2e_mdeck_speaker_view_present>`；人工：拔网线双击 → 投屏全屏 → 讲稿可见 | ⚠️ 串行（翻页延迟判据缺规格，见 U-02） |
| **B-13** | 交互层 K5：折叠答案 / 单选 / 进度 / 答案文件 | `interactions.json` 定义 + 播放器侧状态存 `localStorage`；`matia answers` 导出 `<stem>.answers.json`（含文档指纹） | B-11 | `crates/matia-core/src/render/player.rs` · `crates/matia-cli/src/cmd/answers.rs`（新；登记行由 integrator 加） | 12 | `cargo test -p matia-core <新增 test_e2e_interaction_state_is_local_only>; cargo run -q -p matia-cli -- answers /tmp/x.mdeck -o /tmp/a.json; python3 -c "import json;d=json.load(open('/tmp/a.json'));assert 'fingerprint' in d"` | ⚠️ 串行（player.rs） |
| **B-14** | 表格数据 K3①：`.xlsx` 导出（一表一 sheet，保留合并） | `XlsxExporter` 走 registry；sheet 名 = 表题或 `Table1..n`；数字原样文本 | B-07 | `crates/matia-core/src/render/xlsx.rs`（新） · `render/registry.rs`（+1 行） · `Cargo.lock` | 10 | `cargo test -p matia-core <新增 test_xlsx_sheet_per_table>; cargo run -q -p matia-cli -- typeset… (见附录 A)` 后用 `python3 -c` 打开 zip 断言 `xl/worksheets/sheetN.xml` 数量 = 表数 | ✅（registry.rs 单点） |
| **B-15** | 表格数据 K3②：`.csv` 导出（一表一文件，合并单元格平铺） | `<stem>.table-<n>.csv`；CSV 内 `rowspan` 重复填值 | B-07 | `crates/matia-core/src/render/csv.rs`（新） · `render/registry.rs`（+1 行） | 3 | `cargo test -p matia-core <新增 test_csv_flattens_merged_cells>; cargo test -p matia-core <新增 test_csv_digit_format_preserved>` | ✅（与 B-14 串行于 registry.rs 同一行区） |
| **B-16** | `matia verify-xplat`：块序列 / 字形序列 / 表格数据三重一致 | 新子命令比对两份 `LayoutResult`；不一致 exit 1 | B-10 · B-15 | `crates/matia-cli/src/cmd/xplat.rs`（新；登记行由 integrator 加） | 5 | `cargo run -q -p matia-cli -- verify-xplat out/handout/lesson.pdf out/deck/lesson.pdf; echo "exit=$?"` | ✅ |
| **B-17** | STD-R10：补齐 5 个幻灯片预设（现在只测了 16:9 一个） | `slide_4x3`/`slide_a4l`/`slide_ipad`/`custom`（50–2000 mm 校验）+ `test_slide_preset_sizes` 扩到 5 个 | A-13 | `crates/matia-core/src/layout.rs` | 3 | `cargo test -p matia-core layout::tests::test_slide_preset_sizes; cargo test -p matia-core <新增 test_slide_custom_size_bounds>` | ⚠️ layout.rs 串行 |
| **B-18** | 三端壳①：桌面（egui） | `shells/desktop-egui/` 能开窗、打开 `.mta`、调 `matia_open/layout`、显示 `FrameView`；`cargo build -p shell-desktop-egui` | A-06 | `shells/desktop-egui/`（新目录） | 20 | `cargo build --workspace; cargo test -p shell-desktop-egui` | ✅ |
| **B-19** | 三端壳②：鸿蒙 ArkTS | `shells/ohos/`（NAPI 帧协议，ADR-0010/§18.3）；`bash tools/fetch-ohos-sdk.sh` 后可构建 | A-06 | `shells/ohos/`（新） | 25 | `bash tools/fetch-ohos-sdk.sh; cargo build -p matia-ffi --target aarch64-unknown-linux-ohos`（SDK 就绪时）；否则 `cargo build -p matia-ffi` | ✅ |
| **B-20** | 三端壳③：移动（Android/iOS 共用 C ABI） | `shells/mobile/`：`cdylib`+头文件+最小 JNI/Swift shim；`matia_*` 全用 | A-06 | `shells/mobile/`（新） | 20 | `cargo build -p matia-ffi; cargo test -p matia-ffi; nm -gU target/debug/libmatia_ffi.dylib \| grep -c matia_` | ✅ |

**合计 32 个可派任务**（A 组表 11 个 + B 组表 21 个；其中 `A-11` 因依赖 A-10 的产物被排进 B 组表首行）。
另有 **2 项已闭环**（TD-09、`within_ratio`）与 **5 项不可分派**（U-01..U-05），单列不计入。

### 1.1 「不可分派，需先补规格」清单（5 条，不许派活）

| 编号 | 想做的事 | 缺什么规格 | 卡住谁 |
|---|---|---|---|
| **U-01** | 表格节点进 `.mta`（Table/Row/Cell、`rowspan`/`colspan` 存哪） | `docs/mta-spec.md` §3 只写了节点五字段，**没有节点类型清单**；§25 说「现有 40 种」但仓内无权威列表；`Page.notes/columns` 之外没有表格数据落点 | B-07 / B-14 / B-15 |
| **U-02** | 「翻页延迟 < 50ms」 | 运行时未定（浏览器？egui？），无测量装置；`output-matrix` §1.3 只写了要求，没写测法 | B-12 |
| **U-03** | 「PDF 与 `.xlsx` 逐格比对 0 差异」 | PDF 没有 tagged structure，`pdftotext -layout` 不是表格提取；「逐格」的坐标/边界口径未定义 | S4 验收、B-14 |
| **U-04** | `.tex` / `.docx` / EPUB 三种输出 | M7 冻结窗口内（§25），且不属四类交付；要派必须先砍一个并在 PRD §4 写替换关系 | 无（主动不派） |
| **U-05** | K4 可再编辑（WASM 内嵌编辑器） | 已定 M5（2029 后，output-matrix §4.3）；且需 layout+shaping 编 WASM，前置是 B-08 与 shaping | 无（主动不派） |

### 1.2 覆盖矩阵（证明没有漏项）

**19 条技术债 → 任务**（`docs/tech-debt.md` 的 19 行 `pub fn`，逐行点名）

| TD | 函数 | 任务 | 还清方式 |
|---|---|---|---|
| TD-01 | `paginate` | B-03 | 接进 `stack.rs`，删 allowlist 行 |
| TD-01 | `para_split_allowed` | B-04 | 同上 |
| TD-01 | `table_split_allowed` | B-07 | 同上 |
| TD-01 | `float_area_ok` | B-06 | 同上 |
| TD-01 | `balance_columns` | B-05 | 同上 |
| TD-02 | `rule_heading_style` | A-02 | `matia verify --check rules` |
| TD-02 | `rule_ref_order` | A-02 | 同上 |
| TD-03 | `plan_pdf` | A-01 | 删（能力检查已在 registry） |
| TD-03 | `validate_plan` | A-01 | 删 |
| TD-03 | `count_glyphs` | A-01 | 删 |
| TD-04 | `compress_consecutive` | A-04 | 断行路径真调用 |
| TD-04 | `split_runs` | B-01 | pass1 组盒里按 run 切 |
| TD-04 | `shape` | B-01 | pass1 用 `font::shape` 取代内联 cmap+advance |
| TD-04 | `used_chars` | B-08 | 子集化的输入 |
| TD-05 | `undo_human` / `redo_human` / `peek_human` | A-06 | FFI 暴露给壳（逐行删 allowlist） |
| TD-05 | `is_rtl` | B-18/B-19/B-20 | 壳的镜像布局查询 |
| TD-05 | `within_ratio` | —（**已闭环**） | allowlist 里已无该行；`test_prop_line_width_within_half_percent` 已在调它 |
| TD-09 | 撤销栈 9.22MB/步 | —（**已闭环**） | commit `7f76712`，见 §0.1 |

> 另外 `tools/dead-code-allowlist.txt` 里还有 **TD-06（5 行）/ TD-07（1 行）没进 `docs/tech-debt.md`** ——
> 这是文档漂移（STD-D10 要求编号连续）。由 §3 的台账守卫在批次 1 检查点补上或直接删行（见 R-08）。

**S1–S5 剩余 → 任务**：S1 = A-07 + B-08（子集）+ A-10（主路径）＋人工（打印店）；
S2 = 已可出（`--deck` 6 页），剩 STD-R10 五预设 = B-17；S3 = B-10/B-11/B-12；S4 = B-07/B-14/B-15；S5 = A-04/A-09 + 人工审校。

**四类输出 → 任务**：文档（PDF 印刷级 = B-08/B-09）· 演示（B-10/B-11/B-12）· 表格数据（B-14/B-15）· 交互（B-13）。
**三端壳 → 任务**：B-18/B-19/B-20（前置 A-06 ABI 冻结）。**i18n 460 → 任务**：A-03。

---

## 2. 并行批次表

**并行度的真实上限不是任务数，是三件事**（都在本机实测/可复现）：
① `cargo` 对 `target/` 加排他锁，两个 worker 同时 `cargo test` 会互相等；② 每个独立 `CARGO_TARGET_DIR` 要再吃一份 GB 级磁盘；
③ 单写者文件（`main.rs`、`layout.rs`、清单锁）**一次只能一个人**。

**规定**：每个 worker 必须 `CARGO_TARGET_DIR=target/w<编号>`（或 `sccache`），否则并行度按 1 算。

| 批次 | 可同时跑几个 worker | 任务编号 | 说明 |
|---|---|---|---|
| **1** | **5**（其中 ≤3 个同时跑 cargo） | A-01 · A-02→A-10（串行对）· A-03 · A-04 · A-05 · A-06 · A-07 · A-08 · A-09 · A-13 = **11 个任务**，5 个 worker 位按此顺序吞：W1=A-13（独占 `layout.rs` 整批）· W2=A-01→A-06 · W3=A-02→A-10 · W4=A-03→A-04 · W5=A-05→A-07→A-08→A-09 | **零依赖**。W1 提前吃掉 `layout.rs`，批次 2 才不用抢。W3 只有 2 行 dispatch（A-02）+ 重写 `cmd_build`（A-10）。 |
| **2** | **4**（≤2 个 cargo） | A-11 · B-01 · B-02（与 B-01 串行）· B-08 · B-10 · B-17（layout.rs 队列，B-02 之后）· B-18 | B-01/B-02 都改 `layout.rs` → **W1 一人连做**。B-08 独占 `pdf.rs`/`font`/`outline`。B-10 走新文件。A-11 等 A-10 的产物。 |
| **3** | **4** | B-03 · B-04（串行）· B-05 · B-06（同串行链）· B-09 · B-11 · B-19 | `page/mod.rs` 一条链（B-03→B-04→B-05→B-06，一人）；B-11 独占 `player.rs`；B-19 是纯新目录，可与 B-08/B-09 并行。 |
| **4** | **4** | B-07 · B-12 · B-13（串行于 player.rs）· B-14 · B-15 · B-20 | B-07 是**最重的一格**（27 人日），整批只给它一个人 + 一个协作者写 `table.rs` 纯函数。B-14/B-15 各改 registry.rs 一行，**必须一前一后**。 |
| **5** | **2** | B-16 · 台账收口 | B-16 要等 B-10/B-15 产物齐；收口=清单锁 bless + `make gates` 全绿 + 基线复核。 |

> 说明：批次数按「4–5 批」要求放 5 批；批 1 的 **11 个任务全部零依赖**，这是本表的核心结论——
> 真正的瓶颈不是任务数，而是 `layout.rs`（一人 2 批）与 `main.rs`（每批只能一条队）。

---

## 3. 每批的集成检查点

**所有批次共用**：`make gates` —— 它在 `Makefile` 里是 **10 条命令**（fmt / clippy / 代码规则 / test / verify-list / standards / dead-code / assert-strength / verify-manifest / g6），对应文档说的 12 道门里的 10 道；**G7 基线（`bash tools/check-baseline.sh`）与 G8 预算（`matia bench-check`）不在 `make gates` 里**，各自单跑。
**写本文件期间 `make gates` 由红转绿**（`7f76712` 收口了 G1 fmt 与 G2d）；批次 1 的检查点因此多了「确认那两处没被回退」。

### 批次 1 检查点
```bash
git status --short                      # 只应有本批文件；出现 undo.rs/tech-debt.md 说明有人抢了
cargo fmt --all --check                 # 绿：确认 7f76712 的收口没被回退
python3 tools/check-dead-code.py        # 绿：A-01/A-04/A-06 删行后仍有 0 条死代码（删行必须掉数字，不许靠留行）
cargo test --workspace -- --list | grep -c ': test$'   # 133 → 应 ≥150
bash tools/check-verify-list.sh         # 缺失 0
bash scripts/sample.sh docs/sample/lesson-3p.txt && pdfinfo out/sample/lesson-3p.pdf | grep Pages   # = 3（A-07）
cargo run -q -p matia-cli -- build bench/b1-stress-book/book.mta -o /tmp/b1.pdf && pdftotext /tmp/b1.pdf - | grep -c 'skeleton build'   # = 0（A-10）
cargo test -p matia-i18n test_i18n_covers_all_command_title_keys        # 绿（A-03）
grep -vcE '^\s*#|^\s*$' tools/dead-code-allowlist.txt                  # 32 → 20（A-01 删 3 + A-04 删 1 + A-06 删 8）
make gates                              # 必须整条绿
```
**看三个数字**：测试数（133→≥150）、`check-dead-code` 报的「死代码 0 个」、`make gates` 末尾无 ❌。

### 批次 2 检查点
```bash
cargo test -p matia-core                # 全绿
shasum -a 256 -c /tmp/before.sha        # M4 拆分前后 PDF 字节相同（B-01/B-02）
bash tools/check-baseline.sh            # 从 SKIP → 「G7 通过」（A-11）
pdffonts out/sample/lesson.pdf | tail -n +3 | awk '{print $4,$5,$6}'   # 必须 yes yes yes（B-08）
stat -f%z out/sample/lesson.pdf         # ≤120000（现在 322265）
bash tools/gate-g6-typeset.sh           # PASS
cargo build -p shell-desktop-egui       # 退出 0（B-18）
```
**看三个数字**：单页 PDF 字节数（322,265 → ≤120,000）、`pdffonts` 三列、`G7 通过` 那一行。

### 批次 3 检查点
```bash
python3 tools/check-dead-code.py        # TD-01 已销 4 行（paginate/widow/columns/float）
grep -c '/TrimBox' out/sample/lesson.pdf; grep -c '/Outlines' out/sample/lesson.pdf   # 各 ≥1（B-09）
unzip -p /tmp/x.mdeck player.html | grep -c 'https\?://'   # 0（B-11）
cargo test --workspace
make gates
```
**看两个数字**：allowlist 行数（20 → 16，B-03/B-04/B-05/B-06 各删 1 行）、`/Outlines` 计数。

### 批次 4 检查点
```bash
cargo test -p matia-core table::        # 表格测试全绿（B-07）
zipinfo -1 /tmp/x.mdeck | sort | tr '\n' ' '        # 六条目齐（B-10 复核）
cargo run -q -p matia-cli -- answers /tmp/x.mdeck -o /tmp/a.json   # 答案文件可导出（B-13）
grep -c 'sheet[0-9]*\.xml' -r /tmp 2>/dev/null || true             # 见 B-14 附录
cargo build --workspace                 # 三端壳 + core 一起编过
make gates
```
**看三个数字**：表格相关测试条数（新 ≥6）、`.mdeck` 条目数（6）、`make gates` 的 12/12。

### 批次 5 检查点（收口）
```bash
cargo run -q -p matia-cli -- verify-xplat out/handout/lesson.pdf out/deck/lesson.pdf; echo "exit=$?"
bash tools/check-verify-manifest.sh --bless     # 台账守卫一次性 bless 全批新增条目
bash tools/check-verify-manifest.sh             # 绿
python3 tools/check-assert-strength.py          # 新增条目 0 条不达标
bash tools/check-verify-list.sh                 # 清单条目 ≥140，缺失 0
make gates
```
**看三个数字**：`verify-xplat` 退出码、清单条目数、`make gates` 结束行。

**每批都要贴进 PR 的「五个必答」**（AGENTS.md）：改了哪个不变量 / 哪个测试证明 / 基线是否变 / 性能是否劣化 / 是否要 ADR。
**判红的规则**：`make gates` 里任何一道红 → 该批不许进下一批；把红的那道门的报错原文贴进 `docs/weekly/`。

---

## 4. 风险登记

| # | 风险 | 证据（今天实测） | 处置 |
|---|---|---|---|
| **R-01** | **「两 pass 1 天 → 54 天」会再发生**：M4 拆 pass 看似「移代码」，真钱在**盒高模型不存在**。`Block` 只有 `id/kind/lines/top`，`Page` 只有 `blocks` | `layout.rs:166`、`layout.rs:221`；`page/` 6 个函数零非测试调用者（`check-dead-code.py` 实测） | A-13 先落三字段（5 人日）再 B-01/B-02（8+10 人日）；**任何「半天能拆完」的说法都不许进排期表** |
| **R-02** | **S4 表格会被自己的验收拖垮**：表格布局只占 27%，剩余是跨页表/表头重复/三渲染器各画一遍/逐格验收 | 交付评审表：1.5 月 + 2 周 → 5.6 人月（190 天） | B-07 单格 27 人日，只给一个人；B-14/B-15 各 3–10 人日**不含**逐格比对（U-03 未定） |
| **R-03** | **S5 的「一致率 12.5%」是跨语料假指标**，谁去「把它做绿」都会做出假工作 | 我跑了 `bash tools/diff-xelatex.sh bench/oracle/plain-latin.tex out/b1.pdf` → `oracle 行数=8 matia 行数=6 相同行=1 一致率=12.50%`；oracle 是英文短文，`out/b1.pdf` 是中文样张（且正文是 `skeleton build` 占位） | S5 只认 `test_prop_line_width_within_half_percent`（现在**已绿**）+ `bash tools/gate-g6-typeset.sh` 的禁则计数；`bench/oracle/README.md` 自己写的 `typography-probe.tex` 待补 ≠ 可派任务 |
| **R-04** | **「460 个 i18n 缺键」是被别处数字串了**：460 = 命令表 230 `id` + 230 `title_key`（R-01 内存泄漏），不是 460 个缺键 | `crates/matia-presenter/src/commands.rs:230`（`COMMAND_COUNT = 230`）、`matia-i18n/src/lib.rs` 只有 8 条 `ENTRIES` | A-03 的真实范围 = **243 键 × 5 语言**；翻译质量**没有**机器判据，只有「键集合齐备」可验收（`test_i18n_key_sets_equal`）——别在排期里假装能验收译文 |
| **R-05** | **`main.rs` 会退化成串行**：`build/dump-doc/verify/bench-check/lines/typeset/bench/gates` 已 8 个子命令，B-10/B-13/B-16 都还要加 | `main.rs:14-25` 是 `match args.first()` 单分发 | 每个新子命令**只许** `crates/matia-cli/src/cmd/<name>.rs` + 2 行 dispatch；2 行窗口由 integrator 串行合（实测冲突面 ≤3 行） |
| **R-06** | **`undo.rs` 是本轮最热文件**：`7f76712` 一次改了 362 行，且 `Patch`/`NodeEdit` 语义刚变 | `git show --stat 7f76712` = `undo.rs \| 362 ++++` | 收口已完成（§0.1）。**A-06 只许读 `undo.rs`、不许写**；任何后续任务要动它，必须单独占租约（见 `docs/dev/module-ownership.md` §3.2） |
| **R-07** | **清单锁一个文件锁死所有「加不变量」的任务**：`docs/verify/*.verify.md` + `tools/verify-manifest.lock` 加条目要 `--bless`，删条目要 ADR | `tools/check-verify-manifest.sh`（删/加都 RC=1，直到 bless） | worker **不许**碰 `docs/verify/`；每批检查点由台账守卫（本表「批次 5 收口」）一次性 bless。A-01 因此要求「测试名不变、只搬位置」 |
| **R-08** | **`docs/tech-debt.md` 跟不上 allowlist**：allowlist 有 **32 行**，其中 TD-06（5）/ TD-07（1）/ TD-10（7）**在 tech-debt.md 里没有章节**；反过来 TD-05 章节写着 5 个函数（含 `within_ratio`），allowlist 只剩 4 行 | `grep '^## TD-' docs/tech-debt.md` = TD-01..05 + TD-09；`awk '!/^#/&&NF{print $2}' tools/dead-code-allowlist.txt \| sort \| uniq -c` = 32 行 | 批次 1 检查点补 TD-06/TD-07/TD-10 三节并修正 TD-05 的 `within_ratio`（STD-D10 要求编号连续、不许只在 allowlist 里活着）；这不是可派任务，是台账守卫的活 |
| **R-09** | **字体子集（B-08）会打翻所有基线**：字形度量不变但 PDF 体积/字体对象全变 → G7 基线、`/tmp/before.sha` 字节比对全失效 | `pdffonts` = `Type 3, emb=yes, sub=no`，单页 322,265 B | B-08 单独成批，**不与其它改 PDF 的任务同批**；B-09 排在其后；A-11 的基线必须在 B-08 之后 bless 一次（否则白 bless 两次） |
| **R-10** | **「接线就能销债」的 8 个函数（TD-05/TD-06）看起来 0.5 天，实际要 4 条壳的调用路径 + ABI** | allowlist 现存 TD-05 **4 行**（`within_ratio` 已销）+ TD-06 **5 行** = 9 行，全在 `presenter`/`ffi`；A-06 一次删其中 8 行 | A-06 估 4 人日（不是 0.5）；真正的验收是 `test_ffi_undo_roundtrip`，不是删 allowlist 行 |
| **R-11** | **三端壳「看起来能三路并行」，实际共享 ABI 与文案**：`matia_*` 签名一变三端全破；i18n 键一变壳里全红 | `crates/matia-ffi/src/lib.rs` 7 个 `extern "C"`；A-03 与 B-18/19/20 都读 `title_key` | A-06（ABI 冻结）先于一切壳；A-03 与壳错批：批次 1 出键表、批次 2 起才许壳接键 |
| **R-12** | **`--deck` 的「每屏右侧 78% 空白」不是 bug**：6 页 960×540 是正确产物，短段落自然留白；派「优化版面占比」会做出假工作 | `matia typeset … --deck` → `6 页 / 6 块`，`pdfinfo` = `960 x 540 pts` | 不设「版面占比」任务；S2 的机器判据只认 `test_slide_one_block_per_page` 与 STD-R10 五预设（B-17） |
| **R-13** | **并发构建互相踩**：`cargo` 独占 `target/`，同一 checkout 多 worker = 排队 + 反复重编 | `make gates` 单次约 10 s，但全量 build 数分钟 | 强制 `CARGO_TARGET_DIR=target/w<编号>`；批次 1 的 5 个 worker 里 ≤3 个同时跑 cargo |

---

## 附录 A：多行验收命令（整段粘贴）

### A-01（TD-03 删重复能力检查）
```bash
cd "$(git rev-parse --show-toplevel)"
cargo test -p matia-core 2>&1 | tail -3
if grep -rn 'plan_pdf\|validate_plan\|PdfPlan\|count_glyphs' crates/ --include=*.rs; then
  echo "❌ 还有残留引用"; exit 1
fi
python3 tools/check-dead-code.py
bash tools/check-verify-list.sh
```

### A-02（TD-02 verify 规则库）
```bash
cargo run -q -p matia-cli -- verify out/b1.canonical --check rules
printf 'format_version\t3\nd-1\tDocument\t-\t0\t\n' > /tmp/nohd.canonical
if cargo run -q -p matia-cli -- verify /tmp/nohd.canonical --check rules; then
  echo "❌ 无 Heading 的文档竟然通过"; exit 1
fi
python3 tools/check-dead-code.py
```

### A-03（i18n 243 键 × 5 语言）
```bash
cargo test -p matia-i18n
cargo test -p matia-i18n test_i18n_covers_all_command_title_keys
cargo test -p matia-i18n test_i18n_key_sets_equal
# 反控制：删掉 en 的一个键，必须红
python3 - <<'PY'
import re,pathlib
p = pathlib.Path("crates/matia-i18n/i18n/en.toml")
t = p.read_text(encoding="utf-8")
p.write_text(re.sub(r'(?m)^\s*"?file\.new"?\s*=.*\n', '', t, count=1), encoding="utf-8")
PY
cargo test -p matia-i18n test_i18n_key_sets_equal && { echo "❌ 缺键竟然通过"; exit 1; }
git checkout -- crates/matia-i18n/i18n/en.toml
```

### A-04（TD-04 标点挤压接线）
```bash
cargo test -p matia-core line::
cargo test -p matia-core test_line_punct_compress_in_paragraph
python3 tools/check-dead-code.py
# 手工看断行有没有变：
cargo run -q -p matia-cli -- lines docs/sample/lesson.txt --width 400 --em 10.5 | head -20
```

### A-05（tools R7 门 + 负控制）
```bash
bash tools/check-code-rules.sh                      # 应绿
bash tools/fixtures/r7-negative.sh; echo "负控制 exit=$?"   # 必须非 0
make gates 2>&1 | tail -5
```

### A-06（ABI 冻结 + TD-05/TD-06）
```bash
cargo test -p matia-ffi
cargo test -p matia-ffi test_ffi_undo_roundtrip
python3 tools/check-dead-code.py
grep -c 'pub unsafe extern "C" fn matia_' crates/matia-ffi/src/lib.rs   # 从 7 增至 ≥11
```

### A-07 / A-11（样张与基线）
```bash
bash scripts/sample.sh docs/sample/lesson-3p.txt
pdfinfo out/sample/lesson-3p.pdf | grep -E 'Pages|Page size'
pdftotext out/sample/lesson-3p.pdf - | head -5
mkdir -p out/b1 && pdftoppm -png -r 100 out/sample/lesson-3p.pdf out/b1/page
bash tools/bless-baseline.sh b1        # 需要人工输入 yes
bash tools/check-baseline.sh
```

### A-10（`.mta` → PDF 主路径）
```bash
cargo run -q -p matia-cli -- build bench/b1-stress-book/book.mta -o /tmp/b1.pdf
pdfinfo /tmp/b1.pdf | grep -E 'Pages|Page size'
if pdftotext /tmp/b1.pdf - | grep -q 'skeleton build'; then echo "❌ 仍是占位 PDF"; exit 1; fi
pdftotext /tmp/b1.pdf - | grep -c '[一-龥]'
```

### A-13 / B-01 / B-02（M4 拆分，零行为变化）
```bash
bash scripts/sample.sh
shasum -a 256 out/sample/lesson.pdf > /tmp/before.sha
# ---- 改代码 ----
cargo test -p matia-core
bash scripts/sample.sh
shasum -a 256 -c /tmp/before.sha || { echo "❌ PDF 字节变了，说明不是纯重构"; exit 1; }
```

### B-08 / B-09（字体子集 + 印刷级）
```bash
bash scripts/sample.sh
pdffonts out/sample/lesson.pdf
[ "$(stat -f%z out/sample/lesson.pdf)" -le 120000 ] || echo "❌ 单页仍 >120KB"
grep -c '/TrimBox' out/sample/lesson.pdf      # ≥1（B-09）
grep -c '/Outlines' out/sample/lesson.pdf     # ≥1（B-09）
cargo test -p matia-core test_render_pdf_font_is_subset
```

### B-10 / B-11 / B-13（`.mdeck`）
```bash
cargo run -q -p matia-cli -- deck bench/b1-stress-book/book.mta -o /tmp/x.mdeck
zipinfo -1 /tmp/x.mdeck | sort
unzip -p /tmp/x.mdeck source.json
unzip -p /tmp/x.mdeck player.html | grep -c 'https\?://'    # 必须 0（离线可用）
cargo run -q -p matia-cli -- answers /tmp/x.mdeck -o /tmp/a.json
python3 -c "import json;d=json.load(open('/tmp/a.json'));print(sorted(d));assert 'fingerprint' in d"
```

### B-14 / B-15 / B-16（表格数据 + 三重一致）
```bash
# xlsx：本质是 zip，直接数 sheet
unzip -l out/sample/lesson.xlsx | grep -c 'xl/worksheets/sheet'
python3 -c "import zipfile;z=zipfile.ZipFile('out/sample/lesson.xlsx');print([n for n in z.namelist() if 'sheet' in n])"
# csv：一表一文件
ls out/sample/*.table-*.csv
head -3 out/sample/lesson.table-1.csv
# 三重一致
cargo run -q -p matia-cli -- verify-xplat out/handout/lesson.pdf out/deck/lesson.pdf; echo "exit=$?"
```

### B-18 / B-19 / B-20（三端壳）
```bash
cargo build --workspace
cargo build -p matia-ffi
cargo test -p matia-ffi
nm -gU target/debug/libmatia_ffi.dylib | grep -c 'matia_' || nm -D target/debug/libmatia_ffi.so | grep -c 'matia_'
cargo build -p matia-ffi --target aarch64-unknown-linux-ohos   # 需 tools/fetch-ohos-sdk.sh 先跑
```

---

## 附录 B：worker 手上的三条硬规矩（贴进每个任务卡）

1. **只写「触碰的文件」列出的路径。** 需要改别的文件 → 停手，报给 integrator，由它改单写者文件。
2. **不许为了让门变绿而改断言/放宽阈值/删清单条目**（AGENTS.md；改阈值需 ADR-0012）。删行只许删 `tools/dead-code-allowlist.txt` 里本任务对应的行。
3. **交付物是「命令 + 数字」**，不是「完成 XX 模块」。PR 里必须贴：改了哪个不变量 / 哪个测试证明 / `make gates` 末 5 行 / 本任务的验收命令输出。


---

## 并行运行协议（2026-12-12 由 W5 实测补充）

**并行的单位是 commit，不是工作树。** 实测：5 worker 同树可出活，但三条摩擦会让人误判"我绿了"。

### worker 侧（每轮 1–3 分钟）
```bash
git status --short -- <你的独占路径>    # 开工前 5 秒确认没被别人动
CARGO_TARGET_DIR=target/<你的名字> cargo test -p <你的 crate>
cargo fmt --all --check                 # **只查不写**（fmt --all 会重排别人文件）
# 报绿必须绑 commit：
echo "$(git rev-parse --short HEAD) → $(你的子集命令 exit 码)"
```

### integrator 侧（每批一次，实测 32.5s）
```bash
git add <worker 独占路径>               # 只加该 worker 的路径，不 git add -A
git commit -m "<域>: <不变量变化>"
CARGO_TARGET_DIR=target/integ make gates  # 权威判定，绑 commit + 时间戳
cargo test --workspace -- --list | grep -c ': test$'
```

### 三个已知故障模式

| 模式 | 现象 | 处置 |
|---|---|---|
| F1 共享门被他人 WIP 染色 | 同一小时内 fmt 红→绿、死代码红→绿、R8 红→绿 | worker 只报"本地子集绿"；`make gates` 只由 integrator 在提交后跑并记 HEAD |
| F2 `cargo fmt --all` 静默改他人文件 | 编译器不报、测试不报 | 全员改 `--check`；`rustfmt <具体文件>` 只对自己；整合时单独出 `style:` commit |
| F3 提交粒度混装 | 一个 commit 混了 5 个 owner 的 23 个文件，bisect 失焦 | 每人一 commit、只含独占区 |

---

## 门禁夹具规范（2026-12-12 由 W5 在 A-14/A-15 总结）

**每条门禁都要有断裂实验**。没有负控制的门禁，没人能证明它现在不是"永远绿"。

写夹具时按这五条，缺一条夹具就可能自欺：

| # | 规则 | 反例（真实踩过） |
|---|---|---|
| 1 | **先喂饱别的门** | R3 夹具一开始写成 `pub fn`，结果 **R8（公开面登记）先跳出来**，负控制测的是错误的那道门。→ 夹具里不写 `pub fn`、不写 `unwrap`、不写 `f32`、不写 `unsafe`/`println!`，除非它就是目标 |
| 2 | **第 0 步自证（老/新对照）** | R3 的夹具喂给**老正则**必须仍见 `unsafe`（证明夹具真能触发 bug），喂给新正则必须不见（证明修好了）。没有这一步，"夹具太弱所以绿"与"修好了"不可区分 |
| 3 | **双向** | R1 用「类型位置 `f32`」**和**「字面量后缀 `1.0f32`」两种写法：后者证明 `\bf32\b` 有个洞（`0` 与 `f` 之间无词边界）。R2 用「非测试 `unwrap`（必须红）」+「只在 `#[cfg(test)]` 里的 `unwrap`（必须绿）」证明 `strip_cfg_test` 真的生效 |
| 4 | **动真实文件必须可复原** | `manifest-negative.sh` 要改真实清单与锁：备份 + `trap` + 结束时 **sha256 逐字节断言**。只靠 `trap` 不够，断言才叫证明 |
| 5 | **清理干净** | 注入文件必须删掉并 `[ ! -e ]` 断言；否则一次异常退出会把门禁永久染红 |

**判据只看 exit code**：`make gates` 跑完时日志里**有** `❌`（负控制故意打印工具原话），
`grep -c '❌'` 不再等于"是否失败"。CI 里不许写 `make gates | grep -v ❌` 这类。

现有夹具（5 个，全部挂进 `make gates`）：

| 夹具 | 管的门 | 双向？ | 自证 |
|---|---|---|---|
| `tools/fixtures/r1-float/run.sh` | R1（`line/`、`page/` 禁 f32/f64） | 基线绿 + 注入必红 + 移除复原 | 老/新正则各命中 1/2 行 |
| `tools/fixtures/r2-unwrap/run.sh` | R2（core 非测试禁 unwrap 等） | 非测试必红 + `cfg(test)` 必绿 | 剥离前后对照 |
| `tools/fixtures/r3-continuation/run.sh` | R3（禁 unsafe） | 续行字符串必绿 + 真 unsafe 必红 | 老/新正则对照 |
| `tools/fixtures/r7-negative.sh` | 死代码门 | 注入孤儿必红 + 复原必绿 | 两个孤儿都被抓到 |
| `tools/fixtures/r8-api-negative.sh` | R8（公开面登记） | 未登记必红 + 已登记必绿 | 诱饵函数不误报 |
| `tools/fixtures/manifest-negative.sh` | G5b（清单锁） | 删条目必红（**恰好 1 条**）+ bless 才绿 + 新增必红 | 条目数 > 100 防空集 |

### 两条建议的机械件（已落地/待落地）

- ✅ `verify.sh` 页数门改为**基线容差带**（`B1_BASE_PAGES=74`，±4/+8），排版逻辑变更不再让书"变薄"就翻红
- ⏳ 派工单租约（`module-ownership.md` C1 的三个 W-EX 汇点）目前是散文，无机械约束；要真正拦住"两人同时改 `lib.rs`"，需启用 `team_task` 板或 lease 文件

### 磁盘

每个 worker 独立 target 共 **~3.1 GB**（w1 809M / w2 875M / w4 237M / w5 809M / w6 353M）。
再开 3 个以上应改用 `sccache`，而不是继续堆目录。


---

## 判据修正（2026-12-12，A-14 之后）

**「`make gates` 末尾无 ❌」这条判据已失效。**

原因是负控制会**故意**打出工具的原话（如 `❌ R3 … 出现 unsafe`），
所以**成功跑完时 `grep -c '❌'` = 1**（实测 HEAD eb9869b）。

**唯一正确的判据是 `exit code`：**
```bash
make gates; echo "exit=$?"      # 必须是 0
```

同理，任何门禁脚本的判定都不许用"输出里有几行 ❌"，只能看退出码。
这条同样适用于 CI：`run: make gates` 而不是 `run: make gates | grep -v ❌`。

## 负控制覆盖率（W5 审计，HEAD eb9869b）

| 门 | 负控制 | 备注 |
|---|---|---|
| `r3-continuation/run.sh` | ✅ 5 步（含"老正则必须仍见 unsafe"的自证步） | A-14 |
| `r7-negative.sh` | ✅ | 死代码门 |
| `r8-api-negative.sh` | ✅ 6 步 | 公开面 |
| **R1 / R2 / R4 / R5 / R6 / R9** | ❌ **无** | R1/R2 是 AGENTS.md "三条硬禁令"里的**两条**——没有断裂实验 |
| `check-verify-list.sh` / `check-verify-manifest.sh` | ❌ 无 | 清单与锁 |
| `gate-g6-typeset.sh` | ❌ 无 | G6 |
| `check-standards.py` / `check-assert-strength.py` | 弱自检 | 自报，不是注入式 |

**A-15（待做，优先级高于 TD-01）**：
给 R1/R2 各配一个注入夹具（`let x = 1.0f32;` / `None::<u8>.unwrap()`），
给 `check-verify-manifest.sh` 配"注入清单外测试必须红、删条目必须 `--bless` 才绿"。
理由：**两条硬禁令没有断裂实验 = 它们可能已经失效而无人知道。**
