# 任务分派（Work Split）· T-xxx 重排

> **基线**：HEAD `cde169c`（2026-12-12）。本文件替换旧的 A-xx / B-xx 表。
> **用途**：任何工程师拿到一行就能开工——独占文件、依赖、验收命令、批次、可分工判据全部在行内。
>
> **判据来源（只引用已有东西，不新造仪式）**：
> `docs/dev/product-boundary.md`（12 承诺 / 18 不做 / 7 待定 / GUI+鸿蒙规格 / S-01..S-10）·
> `docs/dev/engine-capability-spec.md`（55 节点矩阵 / 五纠缠点 / §6 接口契约 / §7 十二个规格缺口）·
> `docs/tech-debt.md`（TD-01..23）· `docs/dev/module-ownership.md`（域与单写者）·
> `Makefile`（`gates:` 17 步）· `scripts/sample.sh` · `scripts/worker.sh` · `scripts/integrate.sh` ·
> `tools/*.sh` · `tools/*.py` · `tools/fixtures/*` · `bench/b1-stress-book/verify.sh`。
>
> **本文件不新增验收手段。**「验收命令」列全部是仓库里已有的东西：`make gates` / `cargo test` /
> `bash tools/*.sh` / `python3 tools/*.py` / `matia` 子命令 / `pdfinfo`·`pdftotext`·`pdffonts`·`pdftoppm`·`mutool`·`qpdf`。
> 唯一允许新增的是**测试函数**（ADR-0013）与**门禁负控制**（A-15 的既有做法），
> 因此表里写 `<新增测试名>`；改名/搬位置时**保持测试名不变**，否则要动清单锁。

---

## 0. 本文件怎么用

### 0.1 今天的实测基线（本会话在 HEAD `cde169c` 当场跑的；数字变了就以当场输出为准）

| # | 项 | 命令 | 实测 |
|---|---|---|---|
| B-1 | HEAD | `git rev-parse --short HEAD` | `cde169c` |
| B-2 | 清单/测试 | `bash tools/check-verify-list.sh` | **清单 149 条 / 已实现测试 189 个 / 缺失 0**（另 12 条在 known-missing 台账） |
| B-3 | 死代码 | `python3 tools/check-dead-code.py` | `死代码检查：0 个 pub fn 无生产调用者` ✅ |
| B-4 | 门禁步数 | `grep -c '^	' Makefile`（`gates:` recipe） | **17 步**（旧文档写的"12 道"已过期） |
| B-5 | 单页 PDF 体积 | `stat -f%z out/sample/lesson-3p.pdf` ÷ `pdfinfo\|Pages` | **426,520 B / 3 页 = 142,173 B/页**（TD-21 后） |
| B-6 | 字体 | `pdffonts out/sample/lesson-3p.pdf` | `Type 3` × **4**（F0..F3），`emb=yes sub=no uni=yes` |
| B-7 | 文本层保真 | `bash scripts/sample.sh` 的「保真」行 + 自己跑 `difflib.SequenceMatcher`（见 §6.2） | sample.sh 自报 **99.96%（4846/4848）**；本会话独立复算 **4846/4849**，丢 `#` / `-` / `-` 三个 ASCII 字符（TD-11 复现；两个数字差 1 是空白归一化口径差） |
| B-8 | 三形态导出 | `matia typeset docs/sample/lesson-3p.txt`（release, 本会话构建） | **0.41–0.57 s / 3 页 = 137–190 ms/页** |
| B-9 | 仅 PDF 导出 | `matia build bench/a10-minimal/book.mta` | **0.08–0.10 s / 2 页 = 40–50 ms/页** |
| B-10 | 仅排版 | `matia bench --size 200 --rounds 5` | **中位 9 ms / 14 页 = 1 ms/页**（预算 30 ms/页） |
| B-11 | GUI | `ls shells; grep -rn 'egui\|eframe' --include=Cargo.toml .` | **0 行**（无 `shells/`、无 egui 依赖） |
| B-12 | 光栅器 | `wc -l crates/matia-core/src/raster.rs` | **867 行，已在树里**（TD-22 产物；含 `(gid,字号)` 位图缓存 + `ink_pixels`） |
| B-13 | FFI 面 | `grep -c 'pub unsafe extern "C" fn matia_' crates/matia-ffi/src/lib.rs` | **13**（含 `matia_layout`/`acquire_frame`/`present`；**无** `undo/redo/save/load`） |
| B-14 | 死代码豁免 | `awk '!/^#/&&NF{print $2}' tools/dead-code-allowlist.txt \| sort \| uniq -c` | **34 行** = TD-01:4 / TD-04:4 / TD-05:4 / TD-06:5 / TD-07:1 / TD-09:1 / TD-10:7 / TD-11:3 / TD-21:5（**TD-03 已清零**） |
| B-15 | 已知未实现台账 | `cat tools/known-missing.txt` | **12 条**（TD-16×3 / TD-17×3 / TD-18×3 / TD-19×3） |

> **口径纪律**：B-8（含三形态导出）与 B-10（只排版）差 **137–190 倍**。任何"快了/慢了"必须写清是哪一口径。

### 0.2 与旧表的关系（旧编号作废，不复用）

| 旧编号 | 去向 |
|---|---|
| A-01 / A-02 / A-03 / A-05 / A-07 / A-08 / A-09 / A-10 / A-14 / A-15 / TD-01a / TD-03 / TD-09 / TD-15 / TD-21 / TD-22 / TD-23 | **已完成**，见 §1（绑 commit） |
| **A-04**（标点挤压接线） | 未做 → **T-044** |
| **A-06**（ABI 冻结） | 帧协议部分已被 TD-22 取代 → 余量 **T-026** |
| **A-11**（视觉基线） | 未做 → **T-033** |
| **A-13**（`Block.height` + `Page.notes/columns`） | **待决策**（见 §1.1）→ 通道部分 **T-008**，`columns` → **T-021**，注区 → **T-016** |
| B-01 / B-02（M4 两 pass） | 已由 `f369d0e` 落地（`layout/build.rs` + `layout/stack.rs` 在树里） |
| B-03 / B-04 / B-05 / B-06（TD-01 接线） | 拆入 **T-008/T-009/T-015/T-017/T-021**（`paginate` 保留，见 §4.3） |
| B-07（表格） | **T-015** |
| B-08 / B-09（子集 / 印刷级） | **T-003 / T-005** |
| B-10..B-17（`.mdeck` / 表格数据 / 五预设） | **T-034..T-040**（可砍，见 §5.2） |
| B-18 / B-19 / B-20（三端壳） | **T-024 / T-029 / T-030**（+ `T-025/T-027/T-028/T-031` 为规格阻塞项） |
| U-01..U-05（不可分派） | 并入 **T-050..T-062**（§2.8，规格未定） |
| **ADR-0019 的 T-30…T-34**（插件引擎，**两位数**编号） | → **T-063…T-067**（§2.9）。**不复用 `T-030`…`T-034`**：那 5 个号已被"鸿蒙 IME / 跨端比对 / 测量口径 / 视觉基线 / `.mdeck` 打包器"占用；ADR-0021 §6 新增的 `matia.compute`、对拍矩阵、Tier B 预算测试 → **T-068/T-069/T-070** |

### 0.3 写本文件时工作树里的**在途租约**（不许抢）

`git status --short` 在 HEAD `cde169c` 上不是空的——有一个 worker 正在做 **T-006（导出字形缓存）**，改动未提交：

| 文件 | 状态 | 含义 |
|---|---|---|
| `crates/matia-core/src/render/mod.rs` | 修改（+93 行） | 新增 `GlyphPathCache`（`(gid,字号毫点)` 键、`calls`/`hits`/`lookups` 计数、SVG `d` 二级备忘） |
| `crates/matia-core/src/render/svg.rs` | 修改 | 接 `page_to_svg_with(..., &mut cache)` |
| `crates/matia-core/src/render/html.rs` | 修改 | 接 `to_single_html_with(..., &mut cache)` |
| `crates/matia-core/tests/export_cache.rs` | **新增未跟踪** | 7 条断言（V7 计数 + 字节不变 + "渲染器不许直调 `glyph_path`"守卫） |
| `tools/api-surface.txt` · `CHANGELOG.md` | 修改 | R8 公开面登记（`to_single_html_with` 等）+ 变更日志 |
| `crates/matia-core/src/render/pdf.rs` | **未改** | **这就是 T-006 的剩余量**（PDF 侧还没共用缓存） |

**纪律**：这 6 个路径在本批属于该 worker；别人要碰先等它 `autocommit`，或由 integrator 换手租约。`docs/dev/work-split.md`（本文件）由我写，不与上述冲突。

### 0.4 任务计数（本文件一行可核）

| 类别 | 数量 | 编号 |
|---|---|---|
| **总行数** | **70** | T-001..T-049（49）+ T-050..T-062（13，规格未定）+ **T-063..T-070（8，插件引擎，§2.9）** |
| **可派** | **46** | 批 1：T-001 · T-003 · T-007 · T-008 · T-024 · T-026；批 2：T-002 · T-004 · T-006 · T-009 · T-010 · T-011 · T-012 · T-032 · T-033 · T-042 · T-044 · T-045 · T-046 · T-047 · T-048；批 3：T-005 · T-013 · T-014 · T-019 · T-029 · T-034 · T-035 · T-036；批 4：T-015 · T-017 · T-018 · T-021 · T-037 · T-038 · T-039 · T-040；**批 6：T-063 · T-064 · T-065 · T-066 · T-067 · T-068 · T-069 · T-070** |
| 其中：条件可派 | **2** | T-043（等 integrator 裁定 S-10）；**T-070**（wasmi 侧的真机 tick 等 `plugin-harmony-plan.md` 的 T-35/T-40，桌面 wasmtime 侧今天可写） |
| 其中：外部阻塞 | 1 | T-029（等 `SDK_URL` + 设备） |
| **阻塞（规格未定）** | **9** | T-016 · T-020 · T-023 · T-025 · T-027 · T-028 · T-030 · T-031 · T-041 |
| **不做** | **1** | T-022（TrackedChange，PRD §5.2 排 M5） |
| **规格未定（不可派）** | **13** | T-050..T-059（product-boundary §6.4 的 S-01..S-10）+ T-060..T-062（本文件新发现：注区参数 / 字体资产 / IME 装置） |
| **批 5 协调** | **1** | T-049（阻塞项重评估 + 状态回写） |

> 数一遍：46 + 9 + 1 + 13 + 1 = 70 ✔（旧表 62 + 插件 8）

---

## 1. 已经闭环、不要再派（status=done，绑 commit）

| 旧编号 | 内容 | 状态 | 证据（commit） | 当场复核命令 → 断言 |
|---|---|---|---|---|
| A-01 | TD-03：删掉与 `Registry::Capabilities` 重复的能力检查 | 已修复并验证 | `0e7e824` | `! grep -rn 'plan_pdf\|validate_plan\|PdfPlan\|count_glyphs' crates/ --include=*.rs` → 0 命中；`python3 tools/check-dead-code.py` → 0 |
| A-02 | TD-02：`verify` 规则库接进 `matia verify --check rules` | 已修复并验证 | `f03cf6b` + `bc665a2` + `36bf692` | `cargo run -q -p matia-cli -- verify out/b1.canonical --check rules` → exit 0；无 Heading 的文档 → exit 1 |
| A-03 | i18n 256 键 × 5 语言（230 命令标题 + 13 错误码 + 5 分类 + 8 壳文案） | 已修复并验证 | `0e7e824` | `ls crates/matia-i18n/i18n/` → 5 个 toml；`cargo test -p matia-i18n` → 4 条绿（含 `test_i18n_key_sets_equal`） |
| A-05 | R8「新增 `pub fn` 必须登记公开面」门 + 负控制 | 已修复并验证 | `0e7e824` | `bash tools/check-code-rules.sh` → 绿；`bash tools/fixtures/r8-api-negative.sh` → 负控制 exit≠0；`wc -l tools/api-surface.txt` → 157 |
| A-07 | S1 机器侧：3 页讲义样张 + `sample.sh` 三项硬断言（页数/字形/文本层，全部从成品 PDF 复算） | 已修复并验证 | `0e7e824` + `24ee5c6` | `bash scripts/sample.sh` → 3 页 / ≥3000 字形 / 文本层 ≥1000 B，exit 0 |
| A-08 | B1 压力书（2363 节点 / ≈104 页 / 校验项） | 已修复并验证 | `c3d5631` | `MATIA_BIN=target/release/matia-cli bash bench/b1-stress-book/verify.sh` → **检查项 14 项，通过 14 项**（脚本头注释仍写「十一项」，已漂移），exit 0 |
| A-09 | G6 升级：200 段语料 + 行宽误差统计 + 首行缩进 | 已修复并验证 | `0e7e824` | `bash tools/gate-g6-typeset.sh` → `✅ G6 通过` |
| A-10 | `.mta` → PDF 主路径接真实排版（去 `skeleton build` 占位） | 已修复并验证 | `eef68d6` + `3b5449a` | `matia build bench/a10-minimal/book.mta -o /tmp/a10.pdf` → 2 页；`! pdftotext /tmp/a10.pdf - \| grep -q 'skeleton build'` |
| A-14 | R3 字面量剥离支持反斜杠续行（含双向负控制） | 已修复并验证 | `32f2077` + `eb9869b` | `bash tools/fixtures/r3-continuation/run.sh` → exit 0 |
| A-15 | 负控制三件：R1 半瞎修复 + R2 `cfg(test)` 豁免 + G5b 清单锁注入 | 已修复并验证 | `ea88202` | `bash tools/fixtures/r1-float/run.sh` / `r2-unwrap/run.sh` / `manifest-negative.sh` → 各自"改前红/改后绿" |
| TD-01a | 孤寡行接线（`layout` 分页点调 `para_split_allowed`） | 已修复并验证 | `55d2f9b` + `b36f3e4` | `cargo test -p matia-core --test widow_orphan` → 绿 |
| TD-03 | 重复能力检查（随 A-01） | 已修复并验证 | `0e7e824` | 同 A-01 |
| TD-09 | 撤销栈 9.22 MB/步 → 节点级 diff（<1 MB/步，64 MiB 预算） | 已修复并验证 | `7f76712` | `cargo test -p matia-presenter` → 6 条 undo 绿 |
| TD-12 | `features_required` 特性门（`MT-1005`，拒绝静默降级） | 已修复并验证 | `a6f9248` + `36bf692` | `bash bench/b1-stress-book/verify.sh` 第 [11] 组「matia build 必须拒绝」；`cargo test -p matia-core test_doc_features_unsupported_is_refused` |
| TD-15 | 孤寡行规则"真参与分页决策"的验证缺口 | 已修复并验证 | `c19b36c` | `cargo test -p matia-core --test widow_orphan_trigger` → 3 条绿（几何反解 + 实测） |
| TD-21 | PDF 内容流零压缩 → Flate + 字形按 `(gid,字号)` 去重 | 已修复并验证 | `fd45885` + `4fa8420` + `622c339` + `a534298` + `cde169c` | `cargo test -p matia-core --test pdf_size` → 6 条绿；B-5 = 142,173 B/页 |
| TD-22 | FFI 空壳 → 真解析 / 真排版 / 真光栅化（`raster.rs` 867 行） | 已修复并验证 | `50d192c` + `85063c1` | `cargo test -p matia-ffi` → 3 条绿（含 `test_ffi_a10_layout_rasterizes_real_glyphs`） |
| TD-23 | 大字死循环 → 0.016 s 返回 `MT-2002` | 已修复并验证 | `b83f181` | `cargo test -p matia-core --test page_overflow` → 4 条绿；`matia-cli typeset --size 200` < 1 s 且 exit 1 |
| M4 两 pass | `layout/build.rs`（pass1）+ `layout/stack.rs`（pass2） | 已修复并验证 | `f369d0e` | `ls crates/matia-core/src/layout/` → `build.rs` + `stack.rs`；`cargo test -p matia-core --test break_index_invariant` → 4 条绿 |

### 1.1 A-13 的实情：**待决策**，不要当已完成

旧表 A-13 要求落三个字段（`Block.height`、`Page.notes`、`Page.columns`）+ 契约测试 `test_contract_block_height_and_page_fields`。**今天树里一个都没有**：

```bash
sed -n '/pub struct Block/,/^}/p' crates/matia-core/src/layout.rs | grep -c 'height'   # → 0
sed -n '/pub struct Page/,/^}/p'  crates/matia-core/src/layout.rs | grep -cE 'notes|columns'  # → 0
grep -rn 'test_contract_block_height_and_page_fields' crates/        # → 0 命中
```

实际落地的是 `Block.fragment` 与 `Block.top`（`24ee5c6` / `f369d0e` 的语义收口），这是**另一件事**。

| 选项 | 后果 | 本文件的选择 |
|---|---|---|
| A 仍补 `Block.height` 字段 | 要动 `Block`（9 文件 + 9 测试），且盒高对定高盒/表盒根本不通用 | ✗ |
| B 按 `engine-capability-spec.md` §6.2 用 `Footprint::height()` 派生盒高，`Page` 只加 `items: Vec<PageItem>` | 纯增量、`Page.items` 为空时产物逐字节不变（engine-capability-spec §6.4 的 I2 黄金判据） | **✓ 采用**：落在 **T-008**（`columns` 另见 T-021，注区另见 T-016） |

> 决策点交 integrator：**批准 B**（默认），或明确要求 A（则 T-008 的估时 +5 人日、且要重跑 9 个读 `Block` 的测试）。

---

## 2. 任务表

### 2.0 读表规则

1. **「独占文件」= 该任务唯一可写的路径。** 不在表里的文件一律不许碰。
2. **写模式**（与 `docs/dev/module-ownership.md` §2.2 一致）：
   `W-EX` 单写者（全局租约，一次一人）· `W-DM` 域内独占（域内不撞车即可）· `RO` 只读。
3. **单写者文件**（碰它就要排队，且由 integrator 合）：`crates/matia-core/src/lib.rs` · `geom.rs` · `error.rs` · `budget.rs` ·
   `doc/mod.rs` · `layout.rs` · `layout/build.rs` · `layout/stack.rs` · `line/mod.rs` · `line/kp.rs` · `outline.rs` ·
   `render/mod.rs` · `render/registry.rs` · `tests/contracts.rs` · `crates/matia-ffi/src/lib.rs` · `crates/matia-cli/src/main.rs`。
4. **串行对**（必须同一个人，见 `engine-capability-spec.md` §5.4）：S1 `line/mod.rs`↔`line/kp.rs` ·
   S1' `layout/build.rs`↔`line/mod.rs` · S2 `render/pdf.rs`↔`render/pdf_text.rs` ·
   S3' `layout/stack.rs`↔`page/mod.rs` · S3'' `layout/build.rs`↔`outline.rs` · S4 `render/registry.rs`↔`cli/main.rs`。
5. **估时**单位人日；括号里是评审口径（是否含验收/回归/基线重 bless）。**排期取大值**，别拿小数去做承诺。
6. **`<新增测试名>`** = 必须新加的测试（ADR-0013：一条不变量配一条测试）；**新不变量同时要在 `docs/verify/*.verify.md` 加条目并在批次末 `--bless`**。
7. **状态**：`可派` = 依赖已满足且文件无主；`阻塞` = 规格未定，行内写清缺什么；`不做` = 明确排除（给依据）。

### 2.1 G-A 守护：台账与门禁（先做，否则所有"验收"引用的是假编号）

| 编号 | 任务 | 交付物（可运行命令 + 可断言结果） | 独占文件 | 依赖 | 估时 | 验收命令 | 批次 | 状态 |
|---|---|---|---|---|---|---|---|---|
| **T-001** | 收口技术债台账：让 allowlist 里每个 TD 编号都有章节，且编号连续性检查真的能红 | ① `docs/tech-debt.md` 补 TD-06/07/08/10 四节（被 allowlist 引用但无条目）；② **TD-14 / TD-20 全仓 0 命中**：要么分配并写节，要么从派工/文档里删掉（不许留悬空编号）；③ `tools/check-standards.py` 的台账连续性正则从 `^## TD-(\d+)$` 改为容忍标题后缀（今天 `## TD-09（✅…）` 之类**全部逃过检查**，实际只校验了 TD-01..05）；④ 负控制 `tools/fixtures/td-ledger-negative.sh`（注入一个悬空 TD → 脚本必须 exit≠0） | `docs/tech-debt.md`（W-EX/D-A）· `tools/check-standards.py`（W-EX/D-A）· `tools/fixtures/td-ledger-negative.sh`（新） · `Makefile`（**integrator 加 1 行**） | — | 3 | `python3 tools/check-standards.py` → exit 0；`bash tools/fixtures/td-ledger-negative.sh` → 注入后 exit≠0、复原后 exit 0；`for td in $(grep -o 'TD-[0-9]*' tools/dead-code-allowlist.txt \| sort -u); do grep -qE "^## $td(（\|$)" docs/tech-debt.md \|\| echo "悬空 $td"; done` → **无输出**；`make gates; echo exit=$?` → 0 | 1 | 可派 |
| **T-002** | 给还没有断裂实验的四道门各配一条负控制（"永远绿的门"就是没有门） | ① `tools/fixtures/g6-negative.sh`：把 G6 语料的禁则注入 1 处 → `bash tools/gate-g6-typeset.sh` 必须 exit≠0；② `tools/fixtures/g5-negative.sh`：往 `docs/verify/` 塞一个不存在的测试名 → `bash tools/check-verify-list.sh` 必须 exit≠0（备份+`trap`+sha256 复原断言）；③ `tools/fixtures/r9-var-negative.sh`：写一行 `$VAR` 紧跟中文 → `bash tools/check-code-rules.sh` 必须 exit≠0；④ `tools/fixtures/known-missing-negative.sh`：把一条**已实现**的测试塞进 `tools/known-missing.txt` → `bash tools/check-known-missing.sh` 必须 exit≠0（TD 里写的"M4 落地后补测"，M4 已落地） | `tools/fixtures/g6-negative.sh` · `g5-negative.sh` · `r9-var-negative.sh` · `known-missing-negative.sh`（四个新文件）· `Makefile`（**integrator 加 4 行**） | — | 4 | 四个夹具各自"注入必红 / 复原必绿"；`make gates; echo exit=$?` → 0（**注意：判据只看退出码，不看日志里有没有 ❌**） | 2 | 可派 |

### 2.2 G-B PDF：体积 / 保真 / 印刷级 / 导出性能（一条 `pdf.rs` 串行链 L-3）

| 编号 | 任务 | 交付物（可运行命令 + 可断言结果） | 独占文件 | 依赖 | 估时 | 验收命令 | 批次 | 状态 |
|---|---|---|---|---|---|---|---|---|
| **T-003** | 让字形真正走字体：自研 CFF 子集（保留 gid 编号）+ `/Type0`/`CIDFontType2` + `Identity-H`，把 `/Subtype /Type3` 归零（C-08a / TD-08 / P-2） | ① `font/cff.rs`（新）读 `read-fonts` 的 CFF 表、只重建 `CharStrings INDEX`（未用 gid 换 `endchar`，charset/FDSelect/FDArray/Private DICT 不动）；② `render/pdf.rs` 写 `/FontFile3` + `/W` + `/CIDToGIDMap /Identity` + 单 `/ToUnicode`；③ `render/pdf_text.rs` 的 255 码位分仓（`CODES_PER_BANK`/多 `/F0../F2`）整段删除；④ `tests/pdf_size.rs` 的单页断言从 **300 KB 收紧到 120,000 B**（收紧不是放宽，依据 `product-boundary.md` §4.3）；⑤ 新增 `test_render_pdf_font_is_subset` 并入 `docs/verify/render.verify.md` | `crates/matia-core/src/render/pdf.rs`（W-DM）· `render/pdf_text.rs`（W-DM，与 pdf.rs **同一人**）· `font/mod.rs`（W-DM）· `font/cff.rs`（新） · `crates/matia-core/tests/pdf_size.rs`（W-DM）· `docs/verify/render.verify.md` | — | **25**（评审口径 111） | `bash scripts/sample.sh`；`pdffonts out/sample/lesson-3p.pdf \| tail -n +3 \| awk '{print $4,$5,$6}'` → **yes yes yes**；`grep -ac '/Subtype /Type3' out/sample/lesson-3p.pdf` → **0**；`python3 -c "import os;n=int(os.popen('pdfinfo out/sample/lesson-3p.pdf\|awk \"/^Pages/{print \\$2}\"').read());b=os.path.getsize('out/sample/lesson-3p.pdf');print(b//n);assert b//n<=120000"`；`cargo test -p matia-core --test pdf_size`；`pdftotext out/sample/lesson-3p.pdf - \| grep -c '[一-龥]'` > 0 | 1 | 可派 |
| **T-004** | 文本层 100% 保真：定位并修掉丢字符（C-07 / TD-11） | 今天实测 B-7：`sample.sh` 自报 4846/4848（99.96%），独立复算 4846/4849，`difflib` 只丢 `#`、`-`、`-`（ASCII 标点）。修法方向：`pdf_text.rs` 的码位映射/转义把 ASCII 标点漏掉（`(`/`)`/`#` 在 PDF 字面串里要转义、`-` 可能被当成连字符分支），加**序列比对**测试（不是位置比对——TD-11 的教训） | `render/pdf_text.rs` · `render/pdf.rs`（S2 同一人）· 新 `crates/matia-cli/tests/pdf_text_fidelity.rs` | T-003 | 3 | 新测试 `test_pdf_text_sequence_matches_source`（从 PDF 字节解压内容流 + `/ToUnicode` 重建文本序列，`SequenceMatcher` 式对齐，断言 **ratio == 1.0**）；`cargo test -p matia-cli --test pdf_text_fidelity`；`bash scripts/sample.sh` 仍绿 | 2 | 可派 |
| **T-005** | 印刷级：`/TrimBox` `/BleedBox` + `/Outlines` 书签树 + 元数据（C-08b / TD-19 / P-3） | ① 页面对象写 `/TrimBox`（+ 启用时 3mm `/BleedBox`）；② `/Outlines` 按 `Heading.props.level` 建树（TD-19 的四条判据：条目数==Heading 数、深度==level、`/Dest` 指对页、非 ASCII `/Title` 用 UTF-16BE + BOM）；③ 删 `tools/known-missing.txt` 的 3 条 TD-19 行（**strict 会强制**） | `render/pdf.rs`（W-DM）· 新 `crates/matia-core/tests/render_outlines.rs` · `render.verify.md` · `tools/known-missing.txt` | T-003、**T-013**（level 来自 props） | 5 | `grep -c '/TrimBox' out/sample/lesson-3p.pdf` ≥1；`grep -c '/Outlines' out/sample/lesson-3p.pdf` ≥1；`cargo test -p matia-core --test render_outlines`（3 条，名字沿用 `test_pdf_outlines_count_matches_headings` / `..._nesting_matches_heading_levels` / `..._dest_and_title_match_heading`）；`bash tools/check-known-missing.sh` → exit 0 **且** 台账里已无这 3 行 | 3 | **已完成（`7c5fac2`，经 `5f306f9` 进 main）**；`/BleedBox` 待 `ExportOpts` 出血开关（R-07） |
| **T-006** | 导出性能：三渲染器共享 `(gid, 字号)` 轮廓缓存（F2 报告指出的 `cargo test` 79–100 ms/页 的根因） | **已在途（见 §0.3）**：`render/mod.rs` 的 `GlyphPathCache` 已实现（`(gid, 字号毫点)` 键 + `calls`/`hits` 计数 + SVG `d` 二级备忘），`svg.rs`/`html.rs` 已接 `page_to_svg_with` / `to_single_html_with`，`tests/export_cache.rs` 已给出 7 条断言。**本任务剩余**：① `render/pdf.rs` 走同一缓存（今天 PDF 仍自建 `/CharProcs` 去重，两个去重实现并存）；② 在 `Registry::export` 里做到"一次 layout 一个 cache"，让三形态真正共享；③ 删掉任何第二个 `outline::glyph_path` 调用点（`test_renderers_do_not_call_glyph_path_directly` 已守 svg/html，pdf 侧要同样纳入） | `crates/matia-core/src/render/mod.rs`（W-EX，**在途持有者**）· `render/svg.rs` · `render/html.rs` · `render/pdf.rs` · `crates/matia-core/tests/export_cache.rs` · `tools/api-surface.txt` · `CHANGELOG.md` | T-003、T-004（`pdf.rs` 同一文件链） | 5 | `cargo test -p matia-core --release --test export_cache -- --nocapture`（`test_svg_glyph_path_calls_equal_unique_pairs` / `test_html_...` / `test_cache_key_must_include_font_size` / `test_svg_bytes_unchanged_by_cache` / `test_html_bytes_unchanged_by_cache` / `test_renderers_do_not_call_glyph_path_directly`）；`cargo test -p matia-core --test pdf_size` 仍绿；`bash scripts/sample.sh` 三份产物字形序列不变（`cargo test -p matia-cli --test e2e_typeset`） | 2 | **租约已占（在途未提交）**：接手前先 `git status --short` 确认还是同一个人的改动，**不要重写 `GlyphPathCache`** |

> **T-003..T-006 是同一队列**（`render/pdf.rs` 是 W-DM，一次只能一个人）。顺序固定 **T-003 → T-004 → T-006 → T-005**（体积先落地才有稳定的基线对象，书签最后加）。
> **T-006 的耗时只做记录不做门禁**：`budget.rs` 里没有"单形态导出 ms/页"这一项，新增阈值属 §7-⑨（规格未定，见 **T-056**）。判绿只认计数器测试。

### 2.3 G-C 引擎：通道前置 + 五个纠缠点 + 39 类聚合 + 12 类 B 组

| 编号 | 任务 | 交付物（可运行命令 + 可断言结果） | 独占文件 | 依赖 | 估时 | 验收命令 | 批次 | 状态 |
|---|---|---|---|---|---|---|---|---|
| **T-007** | 让第三方按公开规范写的 `.mta` 能打开：`content.json` 解析 + ZIP DEFLATE 解压（P2 / E-11 / E-12） | ① `doc/json.rs`（新）解析 `content.json` → `Tree`（`Node{id,kind,parent,unknown,text}`）；② `cli/zipread.rs` 支持 `ZIP_DEFLATED`（今天只认 STORE，E-12）；③ 新测试 `test_build_from_content_json_is_supported` / `test_zip_reads_deflate_entry` | `crates/matia-core/src/doc/json.rs`（新）· `doc/mod.rs`（W-EX/D-D，**本批独占**）· `crates/matia-cli/src/zipread.rs`（W-DM）· `crates/matia-core/tests/doc_json.rs`（新） | — | 8 | 造一个**只含 `content.json`** 的 spec 合规 `.mta`：`matia build /tmp/spec.mta -o /tmp/s.pdf` → **exit 0**（今天 `MT-1001 找不到条目`，E-11）；同文档改 `ZIP_DEFLATED` → exit 0（今天 `MT-1001 条目为压缩存储`，E-12）；`cargo test -p matia-core --test doc_json`；`bash tools/check-verify-list.sh` 缺失 0 | 1 | 可派 |
| **T-008** | 盒的和类型：`BuiltItem`/`FixedBox`/`TableBox` + `Footprint` trait + `Page.items` + `PageCursor`（P3 通道 / §2.3 / §6.1–6.3） | 按 `engine-capability-spec.md` §6 的签名级契约落地：`build_blocks` 内部改走 `build_flows`（旧签名保留）；`stack_blocks` 内部转调 `stack_items`；`PageCursor{used,has_content,frag_lines,fragment}` 取代 `stack.rs` 的三处内联观察（`page_empty`/`page_has_block`/`frag_lines`）；`Page` 加 `items: Vec<PageItem>`（**空 vec 时产物逐字节不变**） | `crates/matia-core/src/layout.rs`（W-EX/D-P）· `layout/build.rs`（W-EX）· `layout/stack.rs`（W-EX）· 新 `crates/matia-core/tests/two_pass_identity.rs` · 新 `tests/page_fill.rs` | — | 15 | `bash scripts/sample.sh && shasum -a 256 out/sample/lesson-3p.pdf > /tmp/before.sha` → 改造 → `bash scripts/sample.sh && shasum -a 256 -c /tmp/before.sha`（**I2 黄金判据：`Page.items` 为空 ⇒ 字节相同**）；`cargo test -p matia-core --test two_pass_identity`（1 条）；`cargo test -p matia-core --test page_fill`（2 条：无空页 / 占高 ≤ 版心，唯一例外记 `MT-2003`）；`cargo test -p matia-core` 全绿；`bash tools/gate-g6-typeset.sh` | 1 | **已完成（`918a1a2`，经 `1b70425` 进 main；I2 三形态 byte-identical）** |
| **T-009** | 分页回滚事务化：`PageMark` 快照 + 撤回额度 + 硬切兜底（§2.5，把 TD-23 从"补丁"变成"结构保证"） | 回滚**五项全还**（`plan.truncate` / `cursor_y` / `pc` / `frag_start` / `bi`）；`open_page()` 清空 `RetreatBudget`；额度用尽改"按能放下的行数硬切 + `MT-2003`"；`cursor_y += grid.pitch * space_rows`（与 T-011 同批） | `layout/stack.rs` · `layout.rs`（`PageMark` 定义）· 扩展 `crates/matia-core/tests/page_overflow.rs` · 新 `tests/rollback_termination.rs` | T-008 | 8 | 新测试 `test_three_line_block_over_two_page_capacity_terminates`（`thread` + `recv_timeout(5s)` 兜底，断言：返回、`pages.len()==2`、无 1 行片段）；`cargo test -p matia-core --test rollback_termination`；`cargo test -p matia-core --test page_overflow`（原 4 条仍绿）；`matia-cli typeset --size 200` → `MT-2002` 且 < 1 s | 2 | **已完成（`99500e7`，经 `b2f838a` 进 main）**。**验收按实际结构调整**：原「`pages.len()==2` 且无 1 行片段」数学不可兼得（3 行/2 行容量只能 2+1/1+2），实际落地为「终止性 + P0 保持 MT-2002 + 额度耗尽硬切测试」，零行为变化（三形态 sha 相同） |
| **T-010** | 修"同一段文字排两遍"（E-10）并把节点白名单收成唯一转换表（B 组① / §1.6） | ① `paragraphs()` 不再无条件把 4 类都提升为块：`Text` 判为**行内**（父节点是行盒类时不独立成盒）；② `NODE_TABLE`（`rule_for(node_type) -> Option<&NodeRule>`），删掉 4 类白名单 + `_ => continue` | `layout.rs` · `layout/build.rs` · 新 `crates/matia-core/tests/node_table.rs` | T-008 | 5 | 新测试 `test_layout_text_node_not_duplicated`（同一段文本在 PDF 文本层出现**恰好 1 次**，内容等式不是计数）；`cargo test -p matia-core --test node_table`；`grep -c '"Heading"\|"Paragraph"\|"Exercise"\|"Table"' crates/matia-core/src/layout.rs crates/matia-core/src/layout/*.rs` → **≤ 1 行**（今天 `layout.rs` 有 **2 行**：`:297` 的 `"Heading"` 与 `:298` 的 `"Paragraph"` / `"Exercise"` / `"Text"`（同一行三个分支），共 4 个节点名）；**产物会变** ⇒ PR 里必须写"基线与样张需要重 bless" | 2 | 可派 |
| **T-011** | 段后距改成整数个网格行（§2.4；修"1.4 倍行距下段间距抖动"） | `KindMetrics` 加 `space_rows: u32`；`build.rs` 唯一量化点 `space_rows_ceil(nominal_gap, grid)`；`stack.rs` 的 `cursor_y += setup.line_height(m.size)` 换成 `grid.pitch * m.space_rows` | `layout/build.rs` · `layout/stack.rs` · 新 `crates/matia-core/tests/grid_gap.rs` | T-008 | 3 | 新测试 `test_block_gap_is_integer_grid_rows`（全称命题遍历所有相邻块对：`(next_first_baseline − prev_last_baseline) % grid.pitch == 0` 且商 ≥1）；`test_gap_stable_across_line_height`（1500 vs 1400 两组的 `gap/pitch` 均为整数）；A4 默认 `cmp` 字节不变 | 2 | 可派 |
| **T-012** | `props` 通道：`Node.props` 读/写 + canonical 列扩展 + 版本门与迁移（P1-a） | `Node` 加 `props: BTreeMap<String,String>`（canonical 从 5 列扩到 6 列，`format_version` 3→4 + 迁移器）；未知 props 保留（`mta-spec §3` 要求）；`test_doc_props_roundtrip_preserves_unknown_fields`；同步 `bench/b1-stress-book/{build_book.py,verify.sh}` 的"字段数恒为 5"断言 | `crates/matia-core/src/doc/mod.rs`（W-EX/D-D）· `crates/matia-core/tests/contracts.rs`（W-EX，走 §3.5 契约协议）· 新 `tests/doc_props.rs` · `bench/b1-stress-book/build_book.py` · `bench/b1-stress-book/verify.sh` | T-007（`doc/mod.rs` 前一个持有者） | 12 | `cargo test -p matia-core --test doc_props`；`cargo test -p matia-core --test contracts`（4 条契约测试，含 `test_contract_format_version_range`）；`cargo test -p matia-core --test robustness`（版本门三档）；`bash bench/b1-stress-book/verify.sh`（7 项字段数断言随版本号同步）；`matia dump-doc` 往返字节一致 | 2 | 可派 |
| **T-013** | 用 `props` 解锁 P1 组 8 类节点（Heading level / Link / TableCell / TableCaption / TableNote / FigureCaption / BibEntry / ExerciseSet） | 每类给"pass1 盒 + pass2 分页"两列的实现（矩阵见 spec §1.3 对应行）；`Heading` 按 `level` 出 3 组 `BlockKind`/`KindMetrics`；`Link` 的 URI 进 `/Annots` | `layout/build.rs` · `layout/stack.rs` · `layout.rs`（`BlockKind` 加变体）· `render/pdf.rs`（`/Annots`）· 新 `crates/matia-core/tests/props_nodes.rs` | T-012、T-008 | 20 | `cargo test -p matia-core --test props_nodes`（逐类 1 条，含 `test_heading_levels_have_distinct_metrics`、`test_link_emits_pdf_annotation`）；`bash tools/gate-g6-typeset.sh`（三级标题不许破禁则/行宽）；`bash scripts/sample.sh` | 3 | 可派 |
| **T-014** | 定高盒族一次落地 **13 类**节点：B 组 11 类（Chapter / Rule / PageBreak / CrossRefTarget / ExerciseStem / ExerciseOption / ExerciseAnswer / ExerciseSolution / ExerciseTag / ExerciseScore / Comment）+ P3 组的 `List` / `Quote` | 全部是"一个行盒或一个零文本定高盒"（spec §1.4 B 组 + §1.3 块级行），靠 T-008 的 `FixedBox` 落地；`PageBreak` 需 `force_break: bool`；`List` 悬挂缩进 + 标记占固定宽；`Quote` 左右各缩 2em；`Comment` 显式忽略 + 序列化保留 | `layout/build.rs` · 新 `crates/matia-core/tests/fixed_boxes.rs` | T-008、T-010 | 12 | 新测试 `test_exercise_set_renders_all_parts`（题号/选项/答案/解析/分值全在文本层，内容等式）；`test_page_break_forces_new_page`；`test_rule_occupies_height_without_glyphs`；`test_list_hanging_indent_is_measured`；`cargo test -p matia-core --test fixed_boxes`；`python3 tools/check-dead-code.py` → 0 | 3 | 可派 |
| **T-015** | 表格布局 + 跨页表（S4 / P3-b / TD-01b / B-07） | ① 新 `layout/table.rs`：`Table` → `TableBox{rows, widths, header_rows, caption}`，列宽 = 先 max-内容再按比例压到版心；② `stack.rs` 用 `table_split_allowed(n, at, min_side)` 切片，续片重印表头，走 `PageItem::TableSlice`；③ 四条不变量 T1..T4（行覆盖完整 / 片不越界 / 合法切点 / 框线不重复）；④ **TD-12 的准入规则**：先有"单元格文本出现在 PDF 文本层"的测试，**才**允许往 `SUPPORTED_FEATURES` 加 `table` | 新 `crates/matia-core/src/layout/table.rs` · `layout/stack.rs`（W-EX，与 T-008 同一人）· `page/mod.rs`（W-DM，删 `table_split_allowed` 的 allowlist 行）· 新 `crates/matia-core/tests/table_split.rs` · `doc/mod.rs`（`SUPPORTED_FEATURES` +1，**先测后加**） | T-009、T-013、（验收动作另需 S-06） | **27**（评审口径 190） | `cargo test -p matia-core --test table_split`（T1..T4 各 1 条 + `test_table_header_repeats_across_pages` + `test_table_cell_text_in_pdf_text_layer`）；`cargo test -p matia-core page::tests::test_table_span_min_rows`；`python3 tools/check-dead-code.py` → 0（`table_split_allowed` 行已删）；`bash tools/gate-g6-typeset.sh`；`bash tools/check-verify-list.sh` 缺失 0 | 4 | **已完成（`caeb30d` + `677dade`，经 `c0756bb` 进 main）**：7 条 table_split 测试绿 + PDF 文本层准入后 `SUPPORTED_FEATURES=["table"]`；v1 行块策略、无 PageItem；colspan/rowspan/caption/单元格编辑未做；**三线表框线已完成（`0fab1d0`，T-020/R-17 第一部分：顶线/表头下线/底线 + Rule 渲染通道）**；表头加粗/行高 1.5 待字体资产（R-17） |
| **T-016** | 注区：`FootnoteRef` / `Footnote` / `Endnote`（P5） | 页底注区（独立字号/行距）+ **反向约束分页**（注放不下就退回正文末行）；依赖 T-009 的 `PageMark` | `layout/stack.rs` · `layout/build.rs` · `page/mod.rs` | T-009、**T-060** | 20 | `cargo test -p matia-core --test footnotes`（同页 / 回退 / 编号连续三条）；`cargo test -p matia-core --test page_fill` | — | **已完成 v1（`cd2c145`，经 `1b3fdfd` 进 main）**：8 条 footnotes 测试（同页/回退/每页重编号/区高≤1/3/无脚注零变化/60 条看门狗/缓存升级/夹具防空转）；分隔线（需 PageItem 渲染通道）与 Endnote 未做（R-23） |
| **T-017** | 资源管线 + 浮动体：`Figure` / `VectorGraphic` / `Image` + `float_area_ok` 接线（P6 / TD-01c） | `resources/**` 读取 + `PageItem::Image` + PDF `/XObject /Image`（DCT/Flate）+ SVG path → `PathCmd`；浮动体面积 >70% 拒放（`MT-2003`） | `crates/matia-core/src/doc/resources.rs`（新）· `render/pdf.rs` · `layout/stack.rs` · `page/mod.rs`（删 allowlist 行） | T-008、T-009 | 30 | `cargo test -p matia-core --test figures`（含 `test_float_area_limit_enforced`、`test_image_xobject_emitted`）；`python3 tools/check-dead-code.py` → 0；`pdftoppm` 出图肉眼 1 次 | 4 | **已完成布局侧 v1（`c989d07`，经 `075334a` 进 main）**：`layout_with_resources` + Figure→Image（96dpi/居中/70% 上限/题注同页 0.5 行/缺资源诊断）；CLI/desktop 资源接线与 FigureList 未做（R-35） |
| **T-018** | 公式管线：`Math(inline)` / `MathBlock`（P8） | `ratex-layout` → 定高盒 + ADR-0014 边界量化（`Length::from_milli(round(x*1000.0))`）；`PageItem::Math`；公式不可断，超页 `MT-2003` | 新 crate `crates/matia-math/` · `layout/build.rs` · `render/pdf.rs` | T-008 | 40 | `cargo test -p matia-math`；`cargo test -p matia-core --test math_boxes`（`test_inline_math_is_atomic` / `test_math_block_over_page_is_mt2003`）；`Cargo.lock` 变更由 integrator 合 | 4 | 可派 |
| **T-019** | 目录与页码两 pass 收敛：`TOC` / `FigureList` / `TableList` / `PageNumber`（P9） | 迭代到不动点（**上限 5 轮**，`docs/verify/page.verify.md:27` 已钉）；条目数==目标节点数、逐条同序同级、页码标签==实际印出的标签 | `layout/stack.rs` · `layout/build.rs` · 新 `crates/matia-core/tests/toc.rs` | T-009、T-013 | 20 | `cargo test -p matia-core --test toc`（名字沿用台账里的 `test_toc_entries_match_headings_in_order` / `test_toc_page_matches_heading_page`）；**删 `tools/known-missing.txt` 对应 2 行**；`bash tools/check-known-missing.sh` → 0 | 3 | **已完成（`41fef1e`，经 `e27a73a` 进 main）**：TOC 2 轮不动点（上限 5）、PageNumber、facade 等价、含 TOC 增量升级全量；known-missing 删 2 行（7 条 xfail）；无 TOC 文档 sha 不变；残留 R-20 |
| **T-071**<br>（新增，TD-18 收口） | **自动编号 + 交叉引用**：Heading 编号（1 / 1.2 / 1.2.3）、图/表按章编号（图 1-1 / 表 2-3）、`CrossRef` 解析（`node.text` = 目标节点 id → 行内标签文本）；编号是**派生量**不回写 Tree，重排自动重算 | 规格 `docs/dev/numbering-crossref-spec.md` | `crates/matia-core/src/layout.rs`（W-EX）· `layout/build.rs` · `layout/stack.rs` · 新 `crates/matia-core/tests/numbering.rs` · `tools/known-missing.txt`（删 3 行） | T-015、T-019 | 8 | `cargo test -p matia-core --test numbering`（台账 3 条测试名）；`bash tools/check-known-missing.sh` 绿；无编号对象文档三形态 sha 不变；不新增 PageItem | — | **已完成（`cafa3f7`，经 `cafa3f7`/`1a711ae` 进 main）**：numbering 入口（Heading/图/表按章编号 + CrossRef 解析 + 诊断）实现；`layout()` 默认路径未接编号（props_channel/TOC 既有断言不可动），编辑层接线见 R-27 |
| **T-072**（D-21） | 编号默认启用：`layout_numbered` 接为默认 layout 路径；同批更新 `props_channel` 判据与 TOC 期望、bless 样张基线 | `layout.rs`（W-EX）· `tests/props_channel.rs` · `tests/toc.rs` | T-071 | 5 | `cargo test -p matia-core --workspace` 全绿；样张新基线（含编号）落地并说明变更 | — | **已完成（`80e14a9`，经 `557a7c3` 进 main）**：默认 layout 编号生效；样张/A10/raster 基线明确变更并重采；O(n²) 修复 |
| **T-073**（D-21/S-19） | 文本层 100%：块文本/簇→文本映射进 `LayoutResult`（或等价通道），PDF 书签标题按块文本、文本层序列保真（空白/连字多码点） | `render/pdf.rs`（W-EX）· `layout.rs`（W-EX）· `render/pdf_text.rs` | T-071 | 8 | 书签标题按块文本的测试 / 文本层 100% 序列等式；新 ADR 记录 `LayoutResult` 变更 | — | **已完成（`80e14a9`）**：`Block.text` 通道 + 书签标题按块文本 + 文本层 100%（ADR-0024 Proposed）；**生成块收尾 R-33 已完成（`8efbf26`）**：表格/目录/页码/注区也走块文本 |
| **T-074**（D-21/S-20） | pyo3 spike：最小嵌入调用 + `deny(unsafe_code)` 例外评估 + deny 许可/体积结论 → ADR 草案 | `spike/pyo3/`（不进 workspace 生产面）· `docs/adr/` 草案 | — | 4 | spike 跑通或给出失败结论；`make gates` 不受影响 | — | **已完成（`311d6f8`）**：pyo3 0.29.3 嵌入 CPython 3.14.2 跑通；ADR-0023 Proposed（建议接 Tier A）；许可/体积/unsafe 数据见报告；分发与 GIL 未测（R-31） |
| **T-075**（D-21/S-21/T-017） | 图像管线 v1：引纯 Rust `png` 解码 + `PageItem::Image` + PDF XObject/SVG/HTML 渲染 + 资源加载 | `doc/resources.rs`（新）· `layout.rs`（W-EX）· `render/pdf.rs`（W-EX）· `render/svg.rs`/`html.rs`（W-EX）· `Cargo.toml` | T-008/T-009 | 12 | `test_image_xobject_emitted` / `test_png_decode_roundtrip` / 三格式图像内容等式；无图文档零变化 | — | **已完成（`99528fb`，经 `ea554a5` 进 main）**：渲染通道 + PNG 解码 + R-11 v2；排版侧图节点放置未接（R-30） |
| **T-076**（D-21） | 表格 span 拒绝（特性名/错误明确，不静默丢列）+ 界面纯文字按钮（活动栏/工具栏去掉 emoji 字形） | `doc/mod.rs`（W-EX，特性名）· `layout/table.rs` · `desktop/app.rs` | T-015/T-V1 | 3 | span 文档必须报 MT-1005；活动栏无 emoji、smoke PASS | — | **已完成（`b1c0ad1`，经 `cad3544` 进 main）**：纯文字按钮 + span 拒绝 3 条测试 |
| **T-077**（TD-16） | 页眉页脚 v1：`PageItem::Furniture` 通道 + `layout_with_furniture`（奇章名/偶书名、页脚外侧、目录页不印页码）+ 四端渲染 | `layout.rs`（W-EX）· `render/{pdf,svg,html}.rs`（W-EX）· `raster.rs` · 新 `tests/headers_footers.rs` | TD-16 | 6 | `cargo test -p matia-core --test headers_footers`；默认 layout 三形态 sha 不变 | — | **已完成引擎侧（`e77dacc`，经 `c8f48e3` 进 main）**；CLI/桌面接线待接（R-37） |
| **T-078**（V-1） | 图的生产接线：`.mta resources/**` → `decode_resources` → `layout_with_resources`（CLI/桌面/e2e） | `doc/resources.rs` · `cli/main.rs`（W-EX）· `desktop/engine.rs` · 新 `cli/tests/e2e_figure.rs` | T-075/T-017 | 4 | `cargo test -p matia-cli --test e2e_figure`；含图 PDF 有 `/Subtype /Image`、无图 sha 不变 | — | **已完成（`f1e38f3`，经 `f1e38f3` 进 main）** |
| **T-079**（TD-17） | 表题 TableCaption（表上方/0.5 行/9pt/按章编号/同页不拆）+ 图目录 FigureList（两 pass 条目/页码） | `layout.rs`（W-EX）· `layout/{table,stack,build}.rs` · 新 `tests/{table_caption,figure_list}.rs` | TD-17 | 6 | `cargo test -p matia-core --test table_caption --test figure_list`；known-missing 清零 | — | **已完成（`9d31f9a`，经 `baccbe6` 进 main）** |
| **T-080**（R-38） | 版本门一致（v0 拒）+ canonical 资源上限（节点/行/字段/总字节）+ `read_entries` 一次解析 | `doc/mod.rs`（W-EX）· `container.rs` · 新 `tests/canonical_limits.rs` | R-38 | 4 | `cargo test -p matia-core --test canonical_limits`；b1 仍可读 | — | **已完成（`ad5260a`，经 `ad5260a` 进 main）** |
| **T-081**（V-2） | 页眉页脚生产接线：CLI `--headers`、桌面 `headers=1`、GUI 诊断通道、R-38 lossy UTF-8 调用点 | `cli/main.rs`（W-EX）· `desktop/**` · `ffi/lib.rs` · 新 `cli/tests/e2e_header_footer.rs` | T-077 | 5 | `cargo test -p matia-cli -p matia-desktop`；无开关字节不变 | — | **已完成（`38d78eb`，经 `d71424d` 进 main）** |
| **T-082**（R-39） | 统一排版入口 `LayoutOptions`（resources+furniture 同时生效）+ CLI/桌面接线 | `layout.rs`（W-EX）· `cli/main.rs`（W-EX）· `desktop/engine.rs` · 新 `tests/layout_options.rs` | R-39 | 5 | `cargo test -p matia-core --test layout_options` + 组合 e2e；默认字节不变 | — | **已完成（`1a944f1`，经 `1a944f1` 进 main）** |
| **T-083**（T-067 部分） | 示例插件包 3 个（编号/GB-T 7714/Excel 映射）+ 加载校验测试；一个含 Tier B 规则级变体 | `plugins/`（新）· 新 `plugin_examples_validate.rs` | T-064/T-066 | 6 | `cargo test -p matia-plugin --test plugin_examples_validate`；三个包 load 成功 | — | **数据/校验部分已完成（`5139a7e`，经 `212dd22` 进 main）**；执行需 S-20 Tier A（待拍板） |
| **T-084** | 决策材料：页眉页脚默认开启 + Tier A 分发方案（供用户拍板） | `progress/待你拍板-*.md` · ADR-0023 附录 | — | 1 | `make gates` 22/22；文档过 standards | — | **已完成（`f3189f8`，经 `7e6af5f` 进 main），等待用户裁决** |
| **T-085**（R-23①） | 注区分隔线：`PageItem::RuleSegment`（30% 版心宽/0.5pt/注区顶上方 0.5 行）+ 四端渲染 | `layout.rs`（W-EX）· `render/*`（W-EX）· `raster.rs` · 新 `tests/note_separator.rs` | R-23 | 5 | `cargo test -p matia-core --test note_separator`；默认样张 sha 不变 | — | **已完成（`030198e`，经 `15dd02f` 进 main）** |
| **T-086**（R-41③） | 含图/页眉页脚文档增量缓存（资源指纹入键、正确性=全量） | `edit/layout_cache.rs`（W-EX）· `desktop/engine.rs` · `layout.rs`（2 个授权包装） | R-41 | 5 | 增量 == 全量；换资源失效；默认路径不变 | — | **已完成（`d898cdb`，经 `3840e19` 进 main）** |
| **T-087**（R-41④/R-42③） | 组合场景四端 e2e（Image+Furniture 同页）+ 插件错误分类五语言 + gen_tables 漂移修复 | 新 `tests/combo_export.rs` · `i18n/*.toml` · `i18n/gen_tables.py` | R-41/R-42 | 4 | 四端内容等式；五语言 key 集合相等；重生成零 diff | — | **已完成（`14409d5`，经 `5064619` 进 main）** |
| **T-088**（R-43②） | 含图文档落页增量（Figure 组页级增量、图目录安全阀、增量==全量） | `layout/stack.rs`（W-EX）· `edit/layout_cache.rs`（W-EX）· 新 `tests/figure_incremental.rs` | R-43 | 4 | 增量==全量；`rebuilt_pages<总数`；B1 不退化 | — | **已完成（`5685e4a`，经 `5685e4a` 进 main）** |
| **T-089**（R-41 后续） | 表题/图目录四端导出 e2e（只新增测试） | 新 `tests/caption_list_export.rs` | R-41 | 3 | 四端内容等式 + 负控制 | — | **已完成（`619a304`，经 `8cfaf3c` 进 main）** |
| **T-090**（R-38 残留） | `read_entries` 聚合解码上限 512MiB（解压前预检+解码后复核）+ 边界测试 | `container.rs` · 新 `tests/read_entries_limits.rs` | R-38 | 4 | 超限 None/边界 Ok/单条语义不变 | — | **已完成（`7f44beb`，经 `ae08a42` 进 main）** |
| **T-091**（V-5） | 保存闭环：`.mta` 写回（容器编码+原子写盘）+ CLI save + 桌面 file.save/脏状态 | `container.rs`（W-EX）· `mtafile.rs`（新）· `cli/main.rs`（W-EX）· `desktop/{app,engine,mtafile}.rs` · 新 `save_roundtrip.rs`/`e2e_save.rs` | V-5 | 10 | `cargo test -p matia-core --test save_roundtrip` + CLI e2e + 桌面 headless；原子失败原文件不变 | — | **已完成（`449e237`，经 `01c674a` 进 main）** |
| **T-092**（R-45①/V-6） | 空题注重复排图修复 + 不支持节点诊断（core 侧） | `layout.rs`（W-EX）· `layout/build.rs` · 新 `figure_caption_empty.rs`/`unsupported_nodes.rs` | R-45/R-48 | 6 | 最小复现 images==1；逐 kind 诊断内容等式；样张不变 | — | **已完成（`f404f6c`，经 `1c0ef05` 进 main）** |
| **T-093**（R-49） | CI 信任链：字体 preflight/LFS + G8 真实 bench + fuzz 真目标 | `tools/font-preflight.sh`（+负控制）· `.github/workflows/*` · `fuzz/` · `tools/fuzz-smoke.sh` | R-49 | 5 | preflight+负控制绿；G8 实测数字；fuzz 目标可编译 | — | **已完成（`a96ab1d` 等 5 提交，经 `4945a46` 进 main）**；真实 runner 首跑待验 |
| **T-094**（流程） | 门禁三档落地：`make fast`/`make land`、worker 默认 fast、AGENTS 必读三行、指南入库 | `Makefile` · `scripts/worker.sh` · `AGENTS.md` · `docs/dev/ai-velocity-guide.md` | — | 1 | `make fast` <60s；收据带 tier | — | **已完成（`4cb2fb1` 进 main）** |
| **T-095**（R-50 收尾） | 自动保存 30s + 崩溃恢复 journal + 命令面板 file.save + content.json 一致性 | `desktop/{app,engine}.rs` · `palette.rs`（批准例外）· `core/mtafile.rs` | R-50 | 4 | desktop 3 条 + core 1 条；29s/30s 注入时钟；journal canonical 逐字节 | — | **已完成（`8dd303f`，经 `e46a00a` 进 main）** |
| **T-096**（R-52①） | layout.rs → layout/ 目录模块（纯移动，零行为变化） | `layout.rs` → `layout/{mod,blocks,items,slides,coords}.rs` · `tools/api-surface.txt`（批准例外） | R-52 | 1 | 三形状 sha 不变；98.8% 逐行相同；pub 路径不变 | — | **第一步完成（`f37dabe`，经 `56d8beb` 进 main）**；mod.rs 余 3376 行待拆（R-53） |
| **T-097**（R-52②+流程） | G5 清单门缓存 + 六步负控制 + gates 23 步 + 独立 verifier 首次执行 | `tools/check-verify-list.sh` · 新 `g5-cache-negative.sh` · `Makefile` | R-52 | 2 | warm<5s；负控制六步；verifier 独立 PASS | — | **已完成（`fb09438` + `aeb6359` 进 main）** |
| **T-098**（R-48） | 桌面诊断展示：状态栏摘要 + 诊断详情窗口 + 缓存路径最近诊断 | `desktop/{app,engine}.rs` | R-48 | 6 | 4+2 条测试内容断言；正常文档不变；smoke PASS | — | **已完成（`d400ec1`，经 `e786c7b` 进 main）**；R-54 收尾 |
| **T-099**（R-53①） | layout 第二步拆分：paragraphs/furniture/flow（纯移动） | `layout/mod.rs` + 新 3 文件 · `tools/api-surface.txt`（批准例外） | R-53 | 2 | 1178 行 moved 对等；三 sha 不变；R8 新增 0 | — | **已完成（`2d18c00`，经 `0d74dce` 进 main）**；mod.rs 余 2204 行待第三步（R-53） |
| **T-100**（R-52③） | Cargo dev/test profile `line-tables-only`（体积/时间/调试可用性验证） | `Cargo.toml` · `docs/dev/ai-velocity-guide.md`（授权例外） | R-52 | 2 | target −22.9%；panic 栈 file:line；lib 186 passed | — | **已完成（`faf86e3`/`bccb493`，经 `67733cc` 进 main）** |
| **T-101**（R-53） | layout 第三步拆分：flows/toc/entries（纯移动） | `layout/mod.rs` + 新 3 文件 · api-surface 路径迁移（批准例外） | R-53 | 1 | 多重集 1295 行全出现；三 sha 不变；R8 新增 0 | — | **已完成（`59b7717`，经 `9c73ca3` 进 main）**；mod.rs 余 885 行 |
| **T-102**（R-54） | 诊断收尾：菜单占位隐藏 + recent_diagnostics 登记 API + 缓存标注断言 | `desktop/{app,engine}.rs` · api-surface 追加 2 行（批准例外） | R-54 | 3 | desktop 97 passed；smoke PASS | — | **已完成（`6897f8a`，经 `96979cd` 进 main）** |
| **T-103**（R-52 收尾） | integrate.sh batch 模式（每候选 land + 一次 gates）+ 持久 target/integ | `scripts/integrate.sh` | R-52 | 3 | selftest 4/4 + batch selftest 4/4（land×3/gates×1/红退回/哨兵保留） | — | **已完成（`5867230`，经 `d95a77e` 进 main）**；main 前进场景善后文案待修 |
| **T-104**（R-55） | integrate.sh batch 善后：main 前进 fail-closed+rescue ref+可执行提示、gates 红建议拆批、清理提示 | `scripts/integrate.sh` | R-55 | 2 | selftest 4/4 + batch 5/5（含真实 main 前进场景） | — | **已完成（`26aa9ac`，经 `ab4dcc0` 进 main）** |
| **T-105**（v1 验收材料） | 21 页验收文档 + 40 项产物断言（文本层 100%/页数/单页字节/D-20） | `bench/v1-acceptance/**`（新） | — | 10 | verify.sh 40/40 PASS；确定性 sha | — | **已完成（`326be4a`，经 `1a95985` 进 main；verifier 5 处口径已修 `8823521`）** |
| **T-106**（打包/手验） | macOS .app 打包脚本（--check-only/真构建/启动器）+ 10 条人工验收清单 | `scripts/build-macos-app.sh` · `docs/dev/manual-acceptance.md` | — | 2 | check-only+真构建 smoke/LaunchServices PASS | — | **已完成（`e1ef7b1`，经 `547b0e9` 进 main）** |
| **T-107**（R-57①） | 状态栏页码随翻页更新（app 当前页为唯一真值 + 夹取） | `desktop/{app,engine}.rs` | R-57① | 3 | 翻页只改页码段/边界/app 级；desktop 100 passed | — | **已完成（`5adcd1b`，经 `eff8280` 进 main）** |
| **T-108**（R-56①） | SUPPORTED_FEATURES 登记 8 项 + 负控制实例更新 | `core/doc/mod.rs` · `tests/table_split.rs`（有据） | R-56① | 2 | 白名单逐项相等/未登记逐项拒；验收书同步 8 项（40/40） | — | **已完成（`62716f2`/`def60af`，经 `62cde72` 进 main）** |
| **T-109**（R-56②） | CLI 多格式导出（--format pdf,svg,html + 错误/部分失败语义） | `cli/main.rs` · 新 `tests/e2e_formats.rs` | R-56② | 8 | 三格式产物 == 独立复算；实测 840284/22471571/22480605 B | — | **已完成（`2be9e10`，经 `e5d0c93` 进 main）** |
| **T-110**（最终验收） | v1 最终验收报告（9 条标准/验收材料/限制/未决决策/复现命令） | `docs/v1-final-acceptance.md`（新） | — | 1 | 报告数字自跑核对；verifier 抽查复现 | — | **已完成（`ac116d4`，经 `371cbad` 进 main；`e62daa6` 收口措辞/打包事实）** |
| **T-111**（R-57②③） | 打包收尾：.mta 关联 + 占位图标 + `--universal` | `scripts/build-macos-app.sh` · `docs/dev/manual-acceptance.md` | R-57 | 2 | universal 59MB 双架构 + 双 smoke；关联/图标字段齐 | — | **已完成（`63687c4`/`f3425b7`，经 `d5bfa5a` 进 main）** |
| **T-112**（R-52 收尾） | 开发工具链 onboarding 脚本 + 负控制 + 文档 | `tools/devtools-check.sh` · 负控制夹具 · `docs/dev/devtools.md` | R-52 | 3 | --check/--require/--apply-env + 六步负控制 | — | **已完成（`3bed805`，经 `d258ef1` 进 main）**；未接 CI/gates |













| **T-020** | 内容模型裁决组 8 类：`SubDocument` / `CrossRef` / `IndexMark` / `FigureGroup` / `Citation` / `Header` / `Footer` / `Watermark`（P7） | 每类都缺"产品裁决"而不是缺代码：`FigureSub`↔`FigureGroup` 映射（TD-17）、引用寻址（TD-18）、页眉字段（TD-16）、水印分层 | — | T-013、**S-08/S-09/T-059** | 25 | 规格落地后按 spec §1.3 逐行给判据 | — | **阻塞：规格未定**（P7 的 8 类全部命中 §7-②③ 与 TD-16/17/18） |
| **T-021** | 分栏：`MulticolumnBlock` / `ColumnBreak` + `balance_columns` 接线（P10 / TD-01d） | `PageSetup` 加 `columns`（走 §32 契约变更 + ADR 说明）→ 栏宽 = 版心/列数；栏内分页 + 栏平衡（各栏高差 ≤1 行）；`ColumnBreak` 换栏 | `layout.rs`（`PageSetup` 契约）· `layout/stack.rs` · `page/mod.rs`（删 allowlist 行）· 新 `crates/matia-core/tests/columns.rs` | T-008、T-009 | 20 | `cargo test -p matia-core --test columns`（`test_layout_two_columns_balanced` / `test_column_break_advances_column`）；`cargo test -p matia-core page::tests::test_multicolumn_balance`；`cargo test -p matia-core --test contracts`（`test_contract_page_setup_fields` 随字段集同步） | 4 | 可派 |
| **T-022** | 修订模型 `TrackedChange`（P11） | 插入/删除/替换 + 作者 + 时间；按"接受全部"渲染 | — | — | — | — | — | **不做**（PRD §5.2 排 M5；spec §1.3 标 XL） |
| **T-023** | 多字面：Bold / Italic / Mono（P4 → `Emphasis` / `Strong` / `Code` / `CodeBlock`） | 每个字面一个 `FontRef`；`build_blocks(font)` 的单字体假设要打破 | `font/mod.rs` · `layout/build.rs` · `outline.rs` | **T-061** | 15 | 规格落地后：`cargo test -p matia-core --test faces`（样式切换不改行数守恒） | — | **阻塞：T-061**（`assets/fonts/` 只有 Regular；换字体 = 6 条度量断言失效 + LFS 入库策略） |
| **T-042** | `matia verify --check rules` 直接从 `props` 取字号（TD-13） | `rule_heading_style` 的两个输入从 `content.json` props 读，去掉 `--heading-size` / `--template-heading-size` 两个 CLI 参数；模板表另见 T-060 类 | `crates/matia-core/src/verify/mod.rs`（W-DM/D-A）· `crates/matia-cli/src/main.rs`（W-EX，**只删两个 arg 解析**） | T-012 | 3 | `cargo test -p matia-core verify::`；`matia verify out/b1.canonical --check rules` → exit 0 且**不再接受** `--heading-size`（给该参数时 exit 2）；`cargo run -q -p matia-cli -- verify /tmp/nohd.canonical --check rules` → exit 1 | 2 | 可派 |
| **T-044** | 标点挤压接线（C-04 剩余 / TD-04 `compress_consecutive`） | token 层对连续标点替换胶宽（总宽 ≤1 em），让"函数正确"升级为"排版里生效" | `crates/matia-core/src/line/mod.rs`（W-EX/D-L）· 删 allowlist 1 行 | — | 3 | `cargo test -p matia-core line::`；新 `test_line_punct_compress_in_paragraph`（`。」` 在真实断行里总宽 ≤1 em）；`python3 tools/check-dead-code.py` → 0；**`bash scripts/sample.sh` 字形数不变（无内容丢失；实测 4843 字形）** | 2 | **已完成（`fb27162`，经 `b073a9f` 进 main）**；T-046（词内不断行）仍待做 |
| **T-045** | 缺字不静默 + `font::shape`/`split_runs` 接管 pass1 度量（E-8 / TD-04 剩余两行） | `build.rs` 的 `measure` 遇 `None` 累加计数 → 块末返回 `MT-3003`；`shape`/`split_runs` 真被调用；删 allowlist 2 行 | `layout/build.rs` · `font/mod.rs` · 删 allowlist 2 行 | T-008 | 5 | 新 `test_layout_missing_glyph_is_refused`（`中文😀测试` → `MT-3003`，今天 4 字形静默丢 1 个，E-8）；`cargo test -p matia-core font::`（`test_font_missing_is_error` 仍绿）；`python3 tools/check-dead-code.py` → 0 | 3 | 可派 |
| **T-046** | 词内不断行（E-9）：拉丁词被切成 `typesett/ing` | `tokenize_items` 只在 `between_gap > 0` 或 Han↔Latin 边界插 Glue（今天**每对相邻非空白字符**都插） | `line/mod.rs` · `line/kp.rs`（**S1：必须同一人**） | — | 3 | 新 `test_line_no_break_inside_latin_word`（216 字符词表，`pdftotext -layout` 里 0 处词内断行）；`cargo test -p matia-core line::tests::test_line_tokenize_items_boxes_match_tokens_and_kinsoku` 必须绿；**行为变更** ⇒ 加负控制：改前/改后 PDF `cmp` 必须不同（证明测试能红） | 2 | 可派 |
| **T-047** | 空格分类宽度（E-7）：U+3000 ≡ U+0020 ≡ TAB（三份 PDF 内容流 sha256 相同） | `between_gap` 扩成 `space_width(c, em)`（U+3000→1 em / U+0020→0.25 em / U+00A0 不可断 / U+2009→1/5 em） | `line/mod.rs`（与 T-046 同一人）· 新 `crates/matia-core/tests/space_width.rs` | — | 2 | 新 `test_line_fullwidth_space_is_one_em`（`中文　测试` 的行宽 == `中文测试` + 1 em，内容等式）；`bash tools/gate-g6-typeset.sh` | 2 | **已完成（`fb27162`，经 `b073a9f` 进 main；连同 T-044 同一人）** |
| **T-048** | CLI 格式选择：`matia typeset --format pdf\|svg\|html` + `--list-formats`（TD-10 的 `parse`/`ids` 接线） | `ExporterId::parse` 与 `Registry::ids` 真被 CLI 调用 | `crates/matia-cli/src/main.rs`（W-EX）· `render/registry.rs`（W-EX/D-R） | — | 2 | 新 `test_cli_typeset_single_format`（`--format pdf` 的 outdir 里只有 1 个文件）；`matia typeset … --list-formats` → 3 行（pdf/svg/html）；`python3 tools/check-dead-code.py` → 0（删 2 行） | 2 | 可派 |

### 2.4 G-D GUI 桌面（`product-boundary.md` §2）

> **规格修正（重要）**：`product-boundary.md` §2.3 写"今天没有任何光栅化器、方案 A 要 8–12 人周"——**已过期**。
> TD-22（`50d192c`）已落地 `crates/matia-core/src/raster.rs`（867 行，抗锯齿覆盖率 + `(gid,字号)` 位图缓存 + `ink_pixels`）。
> 因此桌面壳**两条路都通**：
> **A（推荐，零新依赖）** `LayoutResult` → `raster::Renderer::rasterize` → `egui::TextureHandle`（`FrameView` 同源，鸿蒙/桌面共用一份光栅器 → 像素一致自动成立）；
> **B（ADR-0003 原意）** `outline::glyph_path` → 三角化（引 `lyon`，需过 `deny.toml` + 1 个 ADR）→ `egui::Mesh`。
> 选 A 的唯一代价：缩放/滚动要重传整帧（A4@150dpi = 8.7 MB/帧），与 PRD §23.1「只渲染当前页±2」冲突 → **M1 用 A 交付，B 留在 M2 做滚动优化**。

| 编号 | 任务 | 交付物（可运行命令 + 可断言结果） | 独占文件 | 依赖 | 估时 | 验收命令 | 批次 | 状态 |
|---|---|---|---|---|---|---|---|---|
| **T-024** | 桌面壳 v0：打开 → 看 → 导出（§2.4 的 ①–⑧ + ⑫，只读） | ① `shells/desktop-egui/`（新 crate）：eframe 窗口 + 5 区域（R1 菜单/工具栏、R2 大纲、R3 画布、R5 状态栏；R4 属性面板留 T-027）；② 画布走 `raster.rs` → `egui` 纹理（方案 A）；③ 文件打开 + 特性门（`MT-1005` 弹错，不许少一半内容）；④ 导出 PDF 复用 `Registry::export`；⑤ 语言切换 + `is_rtl` 镜像接线（删 allowlist 1 行） | `shells/desktop-egui/**`（新目录，**与 core 零交集**）· `Cargo.toml`（**integrator 加 workspace member**）· `tools/dead-code-allowlist.txt`（删 `is_rtl` 1 行） | —（桌面直连 crate，不走 C ABI） | 15 | `cargo build -p shell-desktop-egui` → exit 0；`cargo test -p shell-desktop-egui`（`test_shell_open_reports_mt1005` / `test_shell_export_matches_cli_build`：导出的 PDF 与 `matia build` 产物 `shasum -a 256` **相同** / `test_shell_rtl_mirrors_panel_order`）；人工：打开 `bench/a10-minimal/book.mta` 看到 2 页；`python3 tools/check-dead-code.py` → 0 | 1 | 可派 |
| **T-025** | 桌面壳 v1：`hit_test` + 编辑闭环（§2.4 的 ⑨⑩⑪） | 点字定位 → `Patch::from_diff` → `UndoStack` → 全量重排；`presenter/src/doc.rs`（新）放命令处理器 | `shells/desktop-egui/**` · `crates/matia-presenter/src/doc.rs`（新） | T-024、**S-02** | 10 | `cargo test -p shell-desktop-egui --test edit_loop`（`test_hit_test_roundtrip`：点第 2 行第 3 字 → 同一 `(BlockId,line,glyph)`；`test_edit_keystroke_produces_patch`：插 1 字 → `human_len()+1`，undo 后 `Tree` 逐字段相等） | — | **已拆成 T-E1…T-E6**（`docs/dev/editing-layer-spec.md` §6；S-02 已由该规格关闭）。**T-E1…T-E7 + T-E9 全部落地（编辑层规格 §6 全部完成；T-E9 = edit/ 纳入 R1/R6 扫描，14f70e5） |
| **T-026** | ABI 冻结：`matia_undo`/`redo`/`save`/`load` + `apply_txn` 与撤销栈真接线（旧 A-06 / TD-05 / TD-06 / C-10 地基） | `ffi/lib.rs` 增 4 个符号（13→17）；`undo_human`/`redo_human`/`peek_human`/`apply_txn`/`human_len`/`ai_len` 真被调用；删 allowlist 8 行；`MATIA_ABI_VERSION` 递增 | `crates/matia-ffi/src/lib.rs`（W-EX/D-X）· `tools/dead-code-allowlist.txt`（删 8 行）· 新 `crates/matia-ffi/tests/undo_ffi.rs` | —（`undo.rs` 只读） | 6 | `cargo test -p matia-ffi test_ffi_undo_roundtrip`（撤销后文档与 patch 前逐字段相等）；`grep -c 'pub unsafe extern "C" fn matia_' crates/matia-ffi/src/lib.rs` → ≥17；`python3 tools/check-dead-code.py` → 0；`cargo test -p matia-ffi` 全绿 | 1 | 可派 |
| **T-027** | 属性面板 R4 + 大纲层级 R2（§2.2） | 面板直写 `PageSetup`（`validate_setup` 校验 → `MT-2002/5001`）；大纲按 `Heading.level` 分组 | `shells/desktop-egui/**` | T-024、T-013、**S-08** | 8 | `cargo test -p shell-desktop-egui --test inspector`（改页边距 → 重排 → 页数变化且 `validate_setup` 拒绝非法值） | — | **阻塞：S-08**（块级属性存储通道 + 模板值） |
| **T-028** | 三窗口同时编辑且互不干扰（C-12） | 每窗口一套 presenter 状态；三窗口内存 ≤ 单窗口 ×1.6（ADR-0010 验收） | `shells/desktop-egui/**` | T-024、**S-03** | 5 | `cargo test -p shell-desktop-egui --test multi_window`（隔离：三个 handle 的 `seq` 互不影响）；内存比 ≤1.6 **需 S-03 的测量装置** | — | **阻塞：S-03**（像素/内存测量装置：机器、DPI、`pdftoppm -gray` 参数、裁到版心的口径） |

### 2.5 G-E 鸿蒙（`product-boundary.md` §3）

| 编号 | 任务 | 交付物（可运行命令 + 可断言结果） | 独占文件 | 依赖 | 估时 | 验收命令 | 批次 | 状态 |
|---|---|---|---|---|---|---|---|---|
| **T-029** | 鸿蒙壳 v0：XComponent → NAPI → EGL → 第一帧（§3.1/§3.2） | `shells/ohos/`（新）：ArkTS 壳（`EntryAbility`/`Index.ets`/`NativeBridge.ets`/`Picker.ets`）+ `libmatia_ohos.so`（`aarch64-unknown-linux-ohos`）+ `eframe-ohos` 后端；**壳层不得出现文档/布局逻辑**（ADR-0006） | `shells/ohos/**`（新）· `crates/matia-ffi/src/lib.rs`（只读，用 T-026 的 ABI） | T-026、SDK 就绪 | 25 | `bash tools/fetch-ohos-sdk.sh SDK_URL` → exit 0（**`SDK_URL` 是真实下载地址，未提供时本任务停在"交叉编译未验证"**）；`cargo build -p matia-ffi --target aarch64-unknown-linux-ohos` → exit 0；`grep -rn 'LayoutResult\|matia_core::' shells/ohos/entry/src/main/ets` → **0 命中**；人工：真机/模拟器出第一帧 | 3 | 可派（**外部阻塞：SDK_URL + 设备**） |
| **T-030** | 鸿蒙 IME 代理 + 生命周期 + 文件选择器（§3.2 的"必须重写"四行） | 不可见 `TextInput` 代理（PRD F.4）、`EntryAbility` 前后台/低内存、`DocumentViewPicker`/`pasteboard`/`share`/`print` | `shells/ohos/**` | T-029、**T-062** | 15 | 判据存在但**装置不存在**（连续输入 100 汉字无丢键、候选窗偏移 ≤20 vp）→ 必须先有 T-062 | — | **阻塞：T-062**（IME 验收装置） |
| **T-031** | 跨端一致性三层比对（布局逐字节 / PDF 坐标 ≤0.01pt / 像素两条判据：几何 ≤1px + 视觉 ≤0.05%） | 装置 + 脚本：`pdftoppm -gray` → `tools/pixel-diff.py`；桌面与鸿蒙同一份 `.mta` 的 `LayoutResult` 逐字节比对 | `tools/`（新脚本）· `shells/ohos/**` | T-029、**S-03** | 8 | 阈值已有（PRD §27.2 B 表），装置见 S-03；落地后 `python3 tools/pixel-diff.py A B`（默认两条判据，ADR-0020）→ exit 0 | — | **阻塞：S-03** |

### 2.6 G-F 测量与基线

| 编号 | 任务 | 交付物（可运行命令 + 可断言结果） | 独占文件 | 依赖 | 估时 | 验收命令 | 批次 | 状态 |
|---|---|---|---|---|---|---|---|---|
| **T-032** | 固定测量口径 + 双门禁（P-5 / 旧 T-10） | ① 新 `crates/matia-cli/src/cmd/bench.rs`：`matia bench` 输出**两行**（`page-layout` 与 `export-pdf`）；② `tools/gate-g6-typeset.sh` 增加"单页字节数"度量行；③ 单页 >120,000 B → **红** | `crates/matia-cli/src/cmd/bench.rs`（新）· `crates/matia-cli/src/main.rs`（W-EX，**integrator 加 2 行 dispatch**）· `tools/gate-g6-typeset.sh`（W-EX，改门脚本必须配负控制 → 复用到 T-002 的 `g6-negative.sh`） | T-002 | 2 | `matia bench --size 100 --rounds 5` → 输出含 `page-layout` 与 `export-pdf` 两行；`bash tools/gate-g6-typeset.sh` 输出含 `单页字节数`；把它临时调成 120001 → 门必须红（负控制） | 2 | **已完成（`14f70e5` 门禁 + `97ee6ee` bench，经 `2d01370` 进 main）**：`matia bench` 输出 `page-layout`/`export-pdf` 两行；G6 增加单页字节数门（>120000 红，实测 7193 B/页）+ `tools/fixtures/g6-negative.sh` 五步负控制；已接入 `make gates`（19→20 步） |
| **T-033** | 视觉基线首跑：G7 从 `SKIP` 变 `通过`（旧 A-11） | `baselines/desktop/b1/` + `baselines/MANIFEST.sha256`（bless **只有人能跑**） | `baselines/**`（人工 `tools/bless-baseline.sh`） | T-003（PDF 稳定后才 bless，否则白 bless 两次） | 1 + 人工 | `bash scripts/sample.sh`；`mkdir -p out/b1 && pdftoppm -png -r 100 out/sample/lesson-3p.pdf out/b1/page`；`bash tools/bless-baseline.sh b1`（人工 yes）；`bash tools/check-baseline.sh` → `G7 通过` | 2 | 可派 |

### 2.7 G-G S3/S4 剩余（旧 B-10..B-17；可砍，见 §5.2）

| 编号 | 任务 | 交付物（可运行命令 + 可断言结果） | 独占文件 | 依赖 | 估时 | 验收命令 | 批次 | 状态 |
|---|---|---|---|---|---|---|---|---|
| **T-034** | `.mdeck` 打包器（旧 B-10 / ADR-0016 六条目） | `matia deck book.mta -o x.mdeck` → zip 六条目 | `render/mdeck.rs`（新）· `render/registry.rs`（+1 行，W-EX）· `cli/src/cmd/deck.rs`（新） | T-008 | 12 | `matia deck bench/a10-minimal/book.mta -o /tmp/x.mdeck`；`zipinfo -1 /tmp/x.mdeck \| sort \| tr '\n' ' '` → 六条目齐；`unzip -p /tmp/x.mdeck source.json \| grep -c sha256` ≥1 | 3 | 可派 |
| **T-035** | `.mdeck` 播放器 + 演讲者视图（旧 B-11/B-12） | 单文件 `player.html`、零外链、讲稿/计时/下页预览/激光笔 | `render/player.rs`（新） | T-034 | 16 | `unzip -p /tmp/x.mdeck player.html \| grep -c 'https\?://'` → **0**；新 `test_e2e_mdeck_player_is_offline`；`test_e2e_mdeck_speaker_view_present` | 3 | 可派（翻页延迟判据属 S-05） |
| **T-036** | 交互层 K5（旧 B-13） | `interactions.json` + `localStorage` 状态 + `matia answers` 导出（含文档指纹） | `render/player.rs` · `cli/src/cmd/answers.rs`（新） | T-035 | 12 | 新 `test_e2e_interaction_state_is_local_only`；`matia answers /tmp/x.mdeck -o /tmp/a.json` → `python3 -c "import json;d=json.load(open('/tmp/a.json'));assert 'fingerprint' in d"` | 3 | 可派 |
| **T-037** | `.xlsx` 导出（旧 B-14） | 一表一 sheet；合并单元格保留；数字原样文本 | `render/xlsx.rs`（新）· `render/registry.rs`（+1 行） | T-015 | 10 | `python3 -c "import zipfile;z=zipfile.ZipFile('out/sample/lesson.xlsx');print(len([n for n in z.namelist() if 'sheet' in n]))"` → == 表数；`cargo test -p matia-core test_xlsx_sheet_per_table` | 4 | 可派（逐格比对属 S-06） |
| **T-038** | `.csv` 导出（旧 B-15） | 一表一文件；`rowspan` 平铺填值 | `render/csv.rs`（新）· `render/registry.rs`（+1 行） | T-015 | 3 | `cargo test -p matia-core test_csv_flattens_merged_cells`；`head -3 out/sample/lesson.table-1.csv` | 4 | 可派 |
| **T-039** | `matia verify-xplat`：块序列 / 字形序列 / 表格数据三重一致（旧 B-16） | 新子命令比对两份 `LayoutResult`，不一致 exit 1 | `cli/src/cmd/xplat.rs`（新） | T-034、T-038 | 5 | `matia verify-xplat out/handout/lesson.pdf out/deck/lesson.pdf; echo exit=$?` → 0；构造 1 处差异 → exit 1 | 4 | 可派 |
| **T-040** | 幻灯片五预设（旧 B-17 / STD-R10） | `slide_4x3` / `slide_a4l` / `slide_ipad` / `custom`（50–2000 mm 校验） | `crates/matia-core/src/layout.rs`（W-EX/D-P） | T-008 释放 `layout.rs` 租约 | 3 | `cargo test -p matia-core layout::tests::test_slide_preset_sizes`（扩到 5 个）；新 `test_slide_custom_size_bounds` | 4 | 可派 |
| **T-041** | 增量重排（P-4 / V6：改一字 ≤16 ms） | `dirty` 块标记 + 只重排受影响页；`supports_incremental_relayout()` 改 true | `layout.rs` · 新 `layout/dirty.rs` | T-009、**S-04** | 8 | 新 `test_incremental_relayout_one_block`（未变页 `LayoutResult` 逐字节相同）；`budget::INCREMENTAL_RELAYOUT` 内 | — | **阻塞：S-04**（dirty 契约：哪些编辑标脏哪些块、跨块影响如何传播） |
| **T-043** | 跨格式坐标一致性（C-09） | 同一字形在 PDF 文本层 / SVG / HTML 的坐标换算一致（容差 0.01pt） | 新 `crates/matia-core/tests/xplat_point.rs` · `docs/verify/render.verify.md` | 裁定 S-10（或直接按 `coordinate-contract.md` §2 执行） | 3 | 新 `test_xplat_page_point_matches_pdf_svg`（`coordinate-contract.md` §3 已点名此测试，全仓今天 0 命中）；`bash tools/gate-g6-typeset.sh` | 3 | **条件可派**：阈值与公式已写在 `coordinate-contract.md` §2/§3 → integrator 一句话裁定即可提升为 `可派` |
| **T-049** | 阻塞项重评估 + 台账回写（批 5 协调） | 对 T-016/T-020/T-023/T-025/T-027/T-028/T-030/T-031/T-041 逐条检查其阻塞规格（T-050..T-062）是否落地：落地的移入下一批并写判据，未落地的保持阻塞并更新行内"缺什么"；同时把 §1/§2 的状态回写一遍 | `docs/dev/work-split.md`（本文件，integrator 独占） | 任一规格项落地 | 2 | `grep -c '阻塞' docs/dev/work-split.md` 与 §4 覆盖矩阵逐条对照后无遗漏；`bash tools/check-verify-list.sh` 缺失 0；`make gates; echo exit=$?` → 0 | 5 | 可派（批 5） |

### 2.8 G-H 规格未定 —— **不可派 / 不可派，需先补规格**（`product-boundary.md` §6.4 原文的 10 项 + 本表新发现的 3 项）

> 规则：本节任一项在规格落地前**不许派活**。理由与 TD-12 同源——"声明了但没有"比"不声明"更坏。

| 编号 | 规格项 | 缺什么 | 卡住谁 | 状态 |
|---|---|---|---|---|
| **T-050** = S-01 | 命令表 230 条真实 id 与标题 | PRD §12.3 只有分组与条数 + 例子，**没有逐条清单**；`Command` 只有 `id`+`title_key`，缺 `params`/`undo_group`/`can_execute` | T-027（R1 工具栏）、i18n 文案真实性 | **部分可派**：前 50 条候选表已产出（`docs/dev/command-catalog-50.md`，2026-12-13）；落地前需产品确认 7 个待确认点（分组/id 命名法/快捷键等） |
| **T-051** = S-02 | `hit_test` 契约 | 坐标口径（页面 vs 排版）、命中优先级（字形/行/块）、块内偏移定义、空白区返回值 | T-025 | 不可派，需先补规格：缺命中优先级与偏移定义 |
| **T-052** = S-03 | 编辑区像素一致 / 内存比的**装置** | 阈值有（0.1%），装置没有：哪台机器、DPI、`pdftoppm -gray` 参数、截图裁到版心的口径、`tools/pixel-diff.py` 的 PGM 谁产出 | T-028、T-031 | 不可派，需先补规格：缺测量装置（脚本 + 机器基线） |
| **T-053** = S-04 | 增量重排的 `dirty` 契约 | 哪些编辑标脏哪些块；跨块影响（目录页码/交叉引用/浮动体）如何传播；脏集合上下界 | T-041 | 不可派，需先补规格：缺 dirty 传播规则 |
| **T-054** = S-05 | 「翻页延迟 < 50 ms」 | 运行时未定（浏览器？egui？），无测量装置 | T-035（演讲者视图） | 不可派，需先补规格：缺运行时与测法 |
| **T-055** = S-06 | 「PDF 与 `.xlsx` 逐格比对 0 差异」 | PDF 无 tagged structure，`pdftotext -layout` 不是表格提取；"逐格"的坐标/边界口径未定义 | T-037、S4 的**验收动作**（T-015 的布局判据不依赖它） | 不可派，需先补规格：缺"格"的边界定义 |
| **T-056** = S-07 | 性能语料的**字形密度下限** + 新预算项 `page-export` 阈值 | `matia bench` 合成 100 块 → 637 字形/页（稀疏）；"页"的定义与密度下限未写 → 30 ms 预算可以永远绿。另：单形态导出 ms/页的阈值不存在（`budget.rs` 只有 `EXPORT_PDF` = 10 s/100 页，`engine-capability-spec.md` §7-⑨ 说"不自建阈值") | T-032 的密度断言、T-006 的耗时门禁化 | **规格已裁决（D-20）+ 装置已交付（`aae600f`）**：密度硬门 1500（实测 1584）、measure 脚本与负控制；剩余：纯口径编排（layout-only/export-only）与门禁接入 → T-032 |
| **T-057** = S-08 | 块级属性的**存储通道** | `Node` 无 props（T-012 会补通道），但"字号/行距/缩进/Heading level"的**语义与模板值**没有规格 | T-020、T-027 | 不可派，需先补规格：缺块级属性语义 |
| **T-058** = S-09 | 页码标签 / 页眉页脚契约 | `Section.header_odd/header_even` 在 `mta-spec §3` 无字段定义；章首页是否印页眉未裁决 | T-019 的**分段页码**分支、T-020 的 Header/Footer | 不可派，需先补规格：缺字段定义 + 一条产品裁决 |
| **T-059** = S-10 | 跨格式坐标一致性**测试** | `coordinate-contract.md` §2/§3 已给公式与 0.01pt 容差，缺的只是**测试本身**（`test_xplat_page_point_matches_pdf_svg` 全仓 0 命中） | T-043、C-09 | **可提升**：integrator 一句话裁定"按 §2 执行" → T-043 立即变 `可派` |
| **T-060** | （新）注区/图注/表注的**版式参数** | 区高上限、分隔线、字号、行距——没有产品值就写不出"占多高"的判据（`engine-capability-spec.md` §7-④） | T-016 | **已完成（规格）**：`docs/dev/content-format-rules.md` 把 D-20 的 12–17 条内容规则落成参数表（注 9pt/1.3×/30% 分隔线/区高 ≤1/3/每页重编号；图题在下/表题在上/9pt/0.5 行/按章编号；三线表/表头加粗/行高 1.5） |
| **T-061** | （新）多字面的**字体资产策略** | `assets/fonts/` 只有 Regular（LFS 52 MB）；新增 Bold/Italic/等宽 = 换字体 = 6 条度量断言失效 + `SHA256SUMS` 更新协议未定（`module-ownership.md` §3.8） | T-023 | 不可派，需先补规格：缺字体资产清单与指纹协议 |
| **T-062** | （新）鸿蒙 IME 与一致性的**验收装置** | PRD 附录 F.4 给了四条判据（100 汉字无丢键 / 候选窗偏移 ≤20 vp），但没有采集脚本、设备基线与判定阈值 | T-030、T-031 | 不可派，需先补规格：缺装置（采集 + 判定） |

### 2.9 G-I 插件引擎（ADR-0019 的 T-30…T-34 按 ADR-0021 §6 重估）

> **为什么编号不是 T-30…T-34**：`ADR-0019`/`plugin-spec.md` 用的是**两位数** T-30…T-34，而本表是**三位数** T-0NN，
> 其中 **`T-030`（鸿蒙 IME）…`T-034`（`.mdeck` 打包器）已被占用**。按 §0.2 的"编号只增不删、不复用"，
> 插件任务落成本表的 **T-063…T-067**（依次对应 T-30…T-34），新增能力落成 **T-068…T-070**。
>
> **重估的依据**：ADR-0021 **§6**（N1 实测回填）。三件事变了：① 运行时从"一个 CPython"变成
> **Tier A/B/C 三档**（多一套 wasm 后端）；② Tier B **禁止数据加工**，`numpy` 的替代物 `matia.compute`
> 成了必须先做的东西；③ 两套运行时必须有**对拍**与**预算**测试。原 46 人日（`engine-capability-spec.md` §9.7）
> **不是变多了而是漏了**：它按"只有 CPython"估的。
>
> **人日对账（一行可核）**：原 46 = 8+12+10+4+9+3（§9.7 六行）→ 新 **69** = 46 + 23，
> 新增 23 = 4（双后端 runtime 端口）+ 3（文档 API 的 Tier B 受限变体）+ 8（`matia.compute`）+ 5（对拍矩阵）+ 3（预算测试）。

| 编号 | 任务 | 交付物（可运行命令 + 可断言结果） | 独占文件 | 依赖 | 估时 | 验收命令 | 批次 | 状态 |
|---|---|---|---|---|---|---|---|---|
| **T-063**<br>← ADR-0019 **T-30** | `matia-plugin` 骨架：manifest 解析 + 权限模型 + 进程隔离骨架 + **双后端运行时端口** | 新 crate；`PluginManifest` 全字段（`plugin-spec.md` §9.2，`runtime` 只认 `python/wasm/dotnet/declarative`）；权限枚举 7 个 + 未授权必拒；worker 生命周期 `DISCOVERED→…→QUARANTINED`；**运行时端口 trait**：Tier A = pyo3 CPython，Tier B = wasmi（**`fuel` 指令预算 + wall-clock deadline 双闸**，ADR-0021 §6.1-2/§6.3）。<br>人日拆分：**8**（骨架/manifest/权限，§9.7 第 1 行）+ **12**（pyo3 嵌入，§9.7 第 2 行）+ **4**（Tier B 端口与双闸，本次新增） | `crates/matia-plugin/**`（新）· `Cargo.toml`（+1 行 workspace 成员） | 无 | **24** | 新 `test_plugin_manifest_rejects_unknown_runtime`（`runtime = "native"` 必须拒——同义词不许进 manifest）；新 `test_plugin_permission_denied_without_grant`；新 `test_plugin_skeleton_boots_under_both_backends`；`grep -c 'ExporterId' crates/matia-plugin/` → **0**；`cargo test -p matia-plugin` 全绿 | 6 | 可派 |
| **T-064**<br>← **T-31** | `presenter/plugin_cmds.rs` 动态命令表 | 插件命令独立表（不进 `registry()`）；id 形状 `^plugin\.[a-z][a-z0-9_]{1,31}\.[a-z][a-z0-9_.-]{0,47}$`；标题按 locale 回落；`when` 只允许声明式谓词 | `crates/matia-presenter/src/plugin_cmds.rs`（新）· `presenter/src/lib.rs`（+1 行 `pub mod`） | T-063 | **3** | 新 `test_plugin_command_id_prefixed`；新 `test_plugin_commands_never_enter_builtin_registry`；既有 `test_command_registry_is_platform_independent` 仍绿（230 条不变） | 6 | **已完成（`a97f12d`，经 `1b70425` 进 main；含 R-09 描述符下沉）** |
| **T-065**<br>← **T-32** | `undo.rs` 加 `PatchSource::Plugin` + 分桶 + **精确来源比较** | 加变体后 `mergeable` 改精确比较（现在用 `discriminant`，两个插件会被误合并）；每插件一桶；全局 `seq` 排序的跨桶撤销（`plugin-spec.md` §5.9 的 O2） | `crates/matia-presenter/src/undo.rs`（`D-P` 单写者） | T-063 | **3** | 新 `test_undo_does_not_merge_across_plugins`；新 `test_undo_global_order_across_sources`；既有 4 条 undo 测试仍绿 | 6 | **已完成（`3ba06ff`，经 `b2f838a` 进 main）**；新增 fn 暂 `pub(crate)`+`allow(dead_code)`，T-066 接线后删除（见 R-12） |
| **T-066**<br>← **T-33** | `presenter/plugin_api.rs`：`DocumentApi` 端口 + **27 个 `doc.*`** + `LayoutHooks` 注解层 | §3 的 27 个方法按 §3.12 的 **Tier B 三档**落地（`select`/`walk`/`text(deep=True)` 的 Tier B 变体直接拒绝并发 `MT-7034`；`children`/`siblings`/`insert_many` 卡 `TIER_B_NODE_LIMIT`）；`NodeView` 只读拷贝；`after_layout` 只回注解不改几何。<br>人日拆分：**4**（§9.7 第 3 行里 `plugin_api` 的部分）+ **4**（`LayoutHooks`+注解层，§9.7 第 4 行）+ **3**（Tier B 受限变体与宿主侧选择器转发，本次新增） | `crates/matia-presenter/src/plugin_api.rs`（新）· `presenter/src/lib.rs` | T-063、T-065 | **11** | 新 `test_plugin_api_tier_b_bulk_is_denied`（Tier B 下 `walk()` 全树 → `MT-7034`）；新 `test_plugin_api_never_exposes_tree`；新 `test_layout_hook_cannot_change_geometry`；`grep -nE '&(mut )?Tree\|&(mut )?Node\|\*mut' crates/matia-presenter/src/plugin_api.rs` 只允许出现在 `impl` 内部 | 6 | **已完成（`98dbca5`，经 `09c6955` 进 main；27/27 方法实现，11 条测试）** |
| **T-067**<br>← **T-34** | 3 个示例插件 + 错误码 + 五语言文案 + 文档 | 题目编号 / 参考文献 GB/T 7714 / Excel 导入；**其中一个必须出 Tier B 版**（只给规则、数据留宿主），用来证明 §3.15 的口径不是纸面规定。<br>人日拆分：**9**（§9.7 第 5 行）+ **3**（错误码+5 语言+文档，§9.7 第 6 行） | `plugins/`（新，3 个目录）· `crates/matia-i18n/i18n/*.toml`（5 份，加 `error.cat.plugin`） | T-064、T-066 | **12** | 3 个插件各自的 `tests/`；新 `test_plugin_example_numbering_is_deterministic`；Tier B 版示例在 wasm 上跑同一输入 → 与 Tier A 输出**逐字节相同**（对拍装置见 T-069）；`python3 tools/check-standards.py` 绿 | 6 | 可派 |
| **T-068**<br>（新增，ADR-0021 §2.3/§6.1-1） | **`matia.compute` 能力下沉**——鸿蒙没有 numpy 的**唯一**替代物 | 宿主侧 Rust 实现：`sum_by` / `group_by` / `sort` / `dedup` / `array_ops` / `matrix_basic`；四端一致；插件侧只拿结果不拿数据。**这是 `product-boundary.md` N-19 的正面对价** | `crates/matia-core/src/compute/**`（新）· `crates/matia-plugin/**`（RPC 注册） | T-063（RPC 面） | **8** | 新 `test_compute_sum_by_matches_reference`；新 `test_compute_never_copies_document_into_plugin`（宿主计数器断言"跨进 Python 的节点数 = 0"）；`cargo test -p matia-core compute::` | 6 | **已完成（`32ec241`，经 `d91559e` 进 main）**：8 条测试（聚合/分组/排序/去重/数组/矩阵 + 只读 + 插件只拿结果）；全整数零依赖；RPC 接线留 T-069（R-15） |
| **T-069**<br>（新增，ADR-0021 §4「代价」） | **两套运行时对拍测试矩阵**（Tier A vs Tier B 行为一致） | 同一插件、同一输入 → 同一 `Patch`/同一导出字节。矩阵：`{编号, 参考文献, Excel 映射, 边界：空文档 / 单节点 / 128 节点 / 129 节点}` × `{Tier A, wasmtime, wasmi}`。**129 节点那格必须报 `MT-7034`，这是负控制** | `crates/matia-plugin/tests/xruntime/**`（新）· `plugins/`（只读） | T-063、T-066（Tier B 侧的宿主端口在 `plugin-harmony-plan.md` 的 T-35） | **5** | 新 `test_xruntime_same_patch_across_tiers`；新 `test_xruntime_limit_boundary_is_128`（128 过、129 拒）；`cargo test -p matia-plugin --test xruntime` | 6 | 可派（Tier A 侧今天可写；双侧等 T-35） |
| **T-070**<br>（新增，**Tier B 性能预算测试**） | Tier B 的时间/规模预算门 | ① 桌面 wasmtime **200 ms** / 鸿蒙 wasmi **2000 ms** 两档预算断言；② `fuel` 预算让死循环插件 **trap**（不是杀进程）；③ `TIER_B_NODE_LIMIT = 128` 的边界（128 过 / 129 拒）。<br>人日：复用 T-069 的装置，只需加预算断言（本次新增，估） | `crates/matia-plugin/tests/budget.rs`（新） | T-069 | **3** | 新 `test_tier_b_hook_budget_is_2000ms_on_wasmi`；新 `test_tier_b_infinite_loop_is_trapped_by_fuel`（`while True: pass` → `wasm trap: all fuel consumed`）；新 `test_tier_b_node_limit_is_128` | 6 | **条件可派**：桌面 wasmtime 侧今天可写；wasmi 侧的真机 tick 要等 `plugin-harmony-plan.md` 的 T-35/T-40 |

> **本节的验收边界（别读成"插件已经能用了"）**：以上 8 行**全部是待做**，`ls crates/matia-plugin` 今天仍然不存在
> （`product-boundary.md` S0-29）。T-063…T-070 落地前，任何"插件系统已可用"的说法都违规（`AGENTS.md` 口径纪律）。

---

### 2.10 MIG 队列：egui → Flutter 单壳（ADR-0025，2026-12-14 新增）

> **规则**：MIG-0/1 由 1 个 integrator 串行做（先把 ABI 与帧通道跑通）；MIG-2 起可按屏拆 3–5 个 worker
> （写入 `flutter/lib/screens/<屏>`，一个屏一个独占目录）。**所有 MIG 任务都禁止改 `crates/matia-*` 的业务行为**；
> 内核侧只允许加 ABI 转调（`matia-abi`）与门禁脚本。**报绿必须带 `make land-flutter` 收据 + commit。**

| 编号 | 任务（交付物可运行 + 可断言） | 独占文件 | 依赖 | 验收命令 | 状态 |
|---|---|---|---|---|---|
| **MIG-0** | 工程基座：新 `crates/matia-abi`（v3 函数表 + C ABI 导出）+ `abi/v3/functions.txt` 单一真源 + 绑定生成脚本（MIG-0 新建，输出 `flutter/lib/ffi/matia_ffi.dart`）+ `flutter/` 工程（7 路由空壳、主题 token 从 `design/matia-ui/tokens.css` 平移）+ CI `make fast-flutter` / `make land-flutter` | `crates/matia-abi/**` `abi/v3/**` `flutter/**`（含新建的生成脚本）`Makefile` CI | 无（不依赖任何 K 任务） | `cargo test -p matia-abi`；绑定生成脚本 `--check` 通过（生成物与仓库一致）；`make fast-flutter`；`flutter analyze` 0 error；7 路由可导航 | **待做（下一步）** |
| **MIG-1** | 帧显示最小闭环：打开 `.mta`→`matia_layout`→取页帧→Flutter 显示（先 `ui.Image` 回退，再 macOS/Windows 零拷贝）；阅读模式 7 屏骨架；对照 v1 壳整页截图逐像素 | `flutter/lib/reader/**` `flutter/lib/ffi/frame.dart` | MIG-0 | `flutter test`；`make land-flutter`；`flutter run -d macos --integration-test` 打开样例书；**像素对照差异 ≤0.1%（1440×900，对齐 design/matia-ui/01-editor.html 的纸张区）** | 待做 |
| **MIG-2** | 七工作区 UI：按 `design/matia-ui/` 实现写作/图像/演示/交互/发布/设置/插件工作区（描述符渲染器 + 12 种面板 + 命令面板 248 条从 presenter 取）；IME/光标/选区/触控 | `flutter/lib/screens/<屏>/**` `flutter/lib/descriptor/**` `flutter/lib/palette/**` | MIG-1、K1/K2/K3（图像/图形/动画数据面） | 每屏 golden；`flutter test`；命令面板条数/ID 与 `presenter::registry()` JSON 快照一致（机器比对）；打字 p95 ≤16 ms（120 Hz ≤8.3 ms） | 待做 |
| **MIG-3** | 导出/发布：PDF/SVG/HTML 经 ABI 导出 + 发布屏三产物（`.mdeck` 在 MIG-4 后接）；桌面打包（macOS 签名/公证、Windows MSI）+ 首次启动引导 | `flutter/lib/screens/05-publish/**` `packaging/**` `.github/workflows/desktop-*.yml` | MIG-2 | 三产物与 CLI 逐字节相同；安装包在干净机器可启动；发布耗时 ≤30 ms/页（单形态） | 待做 |
| **MIG-4** | 内核五域接线（图像工作区图形/图像、演示时间轴、交互数据、插件三档）：依赖 K1–K4 落地；`.mdeck` 打包与播放器 `player.html` | `flutter/lib/screens/{02,03,04}**` `flutter/lib/plugin/**` | K1/K2/K3/K4 | 五域 e2e 示例（编号/参考文献/题库/图形/图像/动画各 1）；Tier A/B 对拍；`.mdeck` 哈希校验 | 待做 |
| **MIG-5** | 三端一致 + 移动/鸿蒙 + 性能收口：**先桌面收口 → 移动只读预览（MIG-5-A）→ 鸿蒙（MIG-5-B）**（D-23.8）；四条机检判据；性能门 | `flutter/lib/platform/**` `flutter/ohos/**` `docs/verify/flutter.verify.md` | MIG-2/3/4、OHOS spike | 四判据全绿（命令快照/命令面板 JSON/三产物字节/工作区语义树）；性能表（启动/打字/翻页/缩放/内存）达标；鸿蒙真机出帧 | 待做 |
| **MIG-5-A** | **移动只读预览**（D-23.2）：Android/iOS Flutter 构建；`CapabilityProfile::Preview` 命令集（阅读/翻页/缩放/演示播放/导出物预览）；无编辑入口、无插件安装、无发布按钮；折叠屏按可用宽度判定 | `flutter/lib/platform/mobile/**` `flutter/lib/screens/**`（preview 分支） | MIG-4 | CI 断言 Preview 命令集 ⊆ Full 且**无写命令**；手机真机阅读/翻页/演示播放 e2e；折叠屏展开后恢复全功能（≥600dp） | 待做（移动先于鸿蒙） |
| **MIG-5-B** | **鸿蒙**（D-23.8 最后做）：Flutter-OH 3.41 fork + DMA 零拷贝 + `aarch64-unknown-linux-ohos` 内核出帧；跑不通则降级"只读预览 + 预览发布" | `flutter/ohos/**` `ci/ohos.yml` | MIG-5-A | 真机出帧 + 只读预览可用；降级路径有开关与文档 | 待做 |

> **MIG-2 拆分建议**（一个 worker 一屏，互不抢文件）：W1 01 写作+命令面板；W2 02 图像+图形库；W3 03 演示+时间轴；
> W4 04 交互+05 发布；W5 06 设置+07 插件工作区+描述符渲染器。共享文件 `app.dart`/路由表/主题由 MIG-1 的 integrator 单写。

### 2.11 K 队列：内核服务化五域（ADR-0026，2026-12-14 新增）

> **规则**：K0 必须先做（行为零变化的门面化，防止后面五域各自为政）；K1–K4 可并行 2–3 路；
> 每域落地都必须扩 `docs/verify/` 条目 + 像素对照 + 性能数字。**禁止在 K 任务里顺手"优化排版算法"**——单独提 ADR。

| 编号 | 任务 | 独占文件 | 依赖 | 验收命令 | 状态 |
|---|---|---|---|---|---|
| **K0** | `matia-kernel` 组合门面：open/save/apply/layout/scene/frame/export 转调现有 core+presenter；`matia-ffi` 改薄层转调 kernel；CLI 改走 kernel。**行为零变化** | `crates/matia-kernel/**`（新）`crates/matia-ffi/src/lib.rs` `crates/matia-cli/src/main.rs` | 无 | `make gates` exit 0；三产物 sha 与迁移前相同；`grep -rn 'matia_core::' crates/matia-cli/src` → 0（只经 kernel） | **待做（MIG-0 同期）** |
| **K1** | graphics 域：`matia-graphics`（路径/12 类参数化图形/标注箭头/吸附）+ `PageItem::Vector` + PDF/SVG/TikZ 导出 + 图形编辑器所需测量 API | `crates/matia-graphics/**`（新）`core/src/page/mod.rs`（新变体）`render/{pdf,svg,html}.rs`（分支） | K0 | 图形→PDF/SVG 与参考图逐像素（≤0.1%）；12 类图库 snapshot；吸附单测；**图形合成 ≤8 ms/帧（1080p，200 图元）**；`check-code-rules` 扩 `graphics/` 禁 f32/f64 | 待做 |
| **K1-A** | **素材库与约束**（D-23.4）：`asset_library.json` 解析/校验 + 属性模型 + 约束算子（inside/not_overlap/capacity/coupled/limits）+ 校验时机（放置/排版/保存前）+ 诊断 `MT-86xx`；插件 API `asset_define/constraint_check` 的宿主侧 | `crates/matia-graphics/src/asset/**`（新）`crates/matia-graphics/src/constraint/**`（新） | K1 | 规范 `asset-library-spec.md` 验收清单全绿；烧杯装液体/不可穿模两个样例的确定性诊断；约束求解 ≤2 ms/页；插件不得绕过校验 | 待做 |
| **K2** | image 域：`matia-image`（PNG/JPEG/WebP、Lanczos、ICC→sRGB、裁剪、旋转/翻转、调整/滤镜基础算子、批处理/缩略图、矩形/圆/路径蒙版、alpha/SMask、LRU 缓存）+ PDF SMask；**默认 UI 只暴露插图处理**（D-23.3） | `crates/matia-image/**`（新）`core/src/render/pdf.rs`（SMask） | K0 | 解码失败报 `MT-4001` 不静默；ICC ΔE≤2；4K 解码 ≤50 ms；缓存命中 ≥95%；PDF alpha 图在三阅读器一致；调整/滤镜算子确定性快照；批处理 100 图 ≤2 s | 待做 |
| **K3** | anim 域：`matia-anim`（时间轴/关键帧/完整缓动含 cubic-bezier/运动路径/蒙版/符号嵌套/触发器/`sample(t)`）+ `.mdeck` 打包（anim.json/layout.bin/timeline.json/interactions.json/fonts/player.html + 哈希清单）+ 参考播放器 | `crates/matia-anim/**`（新）`web/player/**`（新）`core/src/mtafile/**`（包格式版本） | K0、K2、D-1（规范） | `sample(t)` 同 t 同输出；预览 ≥60 fps；`.mdeck` 往返哈希一致、只读校验拒绝编辑；player.html 断网播放样例；一致性测试集 ≥10 例通过 | 待做 |
| **K4** | plugin host：worker 进程管理 + RPC 帧 + 三档运行时（Tier A CPython / Tier B wasmi / Tier C 声明式）+ 五域能力 API + 工作区描述符注册 | `crates/matia-plugin/**` `plugins/**` | K0、K1–K3（能力面） | ADR-0027 §7 验收表全绿；Tier A/B 对拍；崩溃回滚；超时杀进程；描述符非法拒绝 | 待做 |
| **K5** | 收口：Scene 统一（layout 无损展开）、五层缓存、性能回归、像素对照基线、`docs/verify/` 与 work-split 回写 | `core/src/scene/**`（新）`docs/verify/*.verify.md` | K1–K4 | `make gates` exit 0；Scene 重建后像素差 0；性能预算表全达标；不变量清单缺失 0 | 待做 |

### 2.12 P 队列：插件能力与行业工作区（ADR-0027，2026-12-14 新增）

> **规则**：P 队列依赖 K4；每加一个能力面，必须同步加**权限说明 + 示例插件 + e2e 测试**，否则不算完成。
> 插件不许改内核：只准调 `matia-plugin` 暴露的端口；任何"插件直接调 `matia_core`"都违反 H4/H6（评审拦截）。

| 编号 | 任务 | 独占文件 | 依赖 | 验收命令 | 状态 |
|---|---|---|---|---|---|
| **P1** | 五域能力 API：doc 12 + layout 8 + graphics 10 + image 9 + anim 7 + export 3 + compute 9 + ui 7（**65 方法，全平台对等**）+ system 5 受平台策略；权限门控与预算 | `crates/matia-plugin/src/api/**`（新）`crates/matia-plugin/src/permission.rs` | K4 | 每域 1 个 e2e 插件；H4 grep 无 `Tree/Node` 指针；权限拒绝测试；Tier B 预算测试 | 待做 |
| **P1-A** | **全平台能力对等**（D-23.6）：Tier B（移动/鸿蒙 WASM）暴露全部 65 方法 + **重活宿主 RPC 代理**（批量解码/滤镜/布局计算交宿主）；`requires_tier_a` 删除；预算放宽开关 | `crates/matia-plugin/src/runtime/wasm/**` `crates/matia-plugin/src/rpc/**`（新） | P1、P4 | 同一插件三端跑同一脚本能力面一致（只差耗时）；RPC 代理逐字节对拍；128 节点/2000 ms 仅默认预算可放宽；迁移旧 `requires_tier_a` 清单后全绿 | 待做 |
| **P2** | 工作区描述符渲染器（Flutter 端）：`matia.workspace/1` schema + 12 种面板 + 未知字段容错 + 三端语义树 golden | `flutter/lib/descriptor/**` `crates/matia-plugin/src/workspace.rs` | MIG-2、P1 | 12 面板 golden；非法描述符拒绝 + 提示不崩；三端语义树快照一致；≤64 KiB/深度≤8 限制测试 | 待做 |
| **P3** | 行业示例插件 6 个：题库/GB 7714/物理图形库（**含素材库/约束**）/合同条款/企业月报/课件动效（**含动画元数据转换**），各带工作区描述符 | `plugins/<id>/**`（新 6 目录） | P1、P2、K1-A、K3 | 每个插件 e2e（输入→Patch→导出）；题库 200 题 ≤1 s（桌面）；工作区可切换/隐藏；卸载干净；素材库约束样例与动画转换各 1 个 | 待做 |
| **P4** | 真实运行时：Tier A CPython worker（S-20 收口，pyo3 + 进程隔离）、Tier B wasmi（鸿蒙）、Tier C 声明式执行器 | `crates/matia-plugin/src/runtime/**` `spike/pyo3/**`（转正） | K4、P1 | Tier A/B 对拍逐字节；死循环 trap；崩溃隔离；鸿蒙真机跑 Tier B 示例；`deny.toml` 例外有 ADR | 待做 |
| **P5** | 插件开发体验：`matia plugin run <dir>` 热加载 + `matia plugin check` 静态校验 + SDK 文档 + 打包工具 | `crates/matia-cli/src/plugin*.rs` `docs/dev/plugin-sdk.md` | P1–P4 | 新插件 10 分钟跑通（按文档 step 复现）；check 能抓权限/描述符/预算错误；日志可读 | 待做 |
| **D-1** | **动画/交互开放规范冻结 + 参考播放器**（D-23.5）：`docs/dev/mta-animation-spec.md` 定稿、JSON Schema、参考播放器 `web/player`、一致性测试集 `tests/anim-conformance/`、第三方实现指南 | `docs/dev/mta-animation-spec.md` `spec/mta-anim-1.schema.json`（新）`web/player/**`（新）`tests/anim-conformance/**`（新） | 可与 K3 并行（规范先行） | 规范冻结；10 个样例播放事件序列一致；100 个随机 t 的 `sample` 输出与播放器一致（容差 0）；第三方最小播放器（≤500 行）通过测试集 | 待做（K3 前开工） |

> **v1 历史批次（§3.1 的 1–6 批）已经全部交付并冻结**；从 2026-12-14 起，无人值守只从 **K0 + MIG-0** 开工，
> 按 K → MIG → P 的依赖顺序排；每次派活前读本文件 §2.10–§2.12 与三篇 ADR，不要按旧批次表派。

---

## 3. 批次表、集成检查点、可分工判据

### 3.1 批次表

**并行度的真实上限不是任务数，是三件事**：① `cargo` 对 `target/` 加排他锁 → 每 worker `CARGO_TARGET_DIR=target/<名字>`；
② 每个独立 target ≈ GB 级磁盘（实测 5 个 worker 共 3.1 GB）；③ 单写者文件一次一人（`layout.rs` / `layout/build.rs` / `layout/stack.rs` / `main.rs` / `doc/mod.rs` / 清单锁）。

**规定**：每 worker 一条 `bash scripts/worker.sh init <名字>` 的独立 worktree + 独立 target；报绿只认 `bash scripts/worker.sh gate <名字>` 打出的**带 commit 的收据**。

| 批 | worker 上限 | 任务（★ = 本批租约持有者） | 说明 |
|---|---|---|---|
| **1** | **5**（cargo 同时 ≤3） | ★T-003（`pdf.rs`+`pdf_text.rs`+`font/`）· ★T-008（`layout.rs`+`build.rs`+`stack.rs`）· ★T-007（`doc/mod.rs`）· T-024（`shells/` 新目录）· T-001→T-026（台账 → ABI） | 5 个零依赖起点。T-001 先做（后面的任务都引用 TD 编号）；T-026 出 ABI 才能起鸿蒙 |
| **2** | **5**（cargo 同时 ≤3） | ★T-004→T-006（pdf 链续）· ★T-009→T-010→T-011（layout 链续，同一人）· ★T-012→T-042（`doc/mod.rs` 换手）· T-044→T-046→T-047（`line/` 链，S1 同一人）· T-002→T-032→T-033（门禁/口径/基线） | pdf 链与 layout 链都是**同一文件接续**，不许换人；`line/` 三条小任务串给一个人（8 人日）。**T-006 的 svg/html 半边已在途（§0.3）**，接手者只补 `pdf.rs` 侧 + `Registry::export` 的统一入口 |
| **3** | **5** | T-045→T-005（build.rs 缺字 → pdf 书签）· T-013→T-014→T-019（props 消费 → 定高盒 → 目录）· T-029（鸿蒙 v0，等 T-026 + SDK）· T-034→T-035→T-036（`.mdeck` 链）· T-043（坐标一致，若 S-10 裁定） | T-005 依赖 T-013（`level` 来自 props）；T-029 是纯新目录，可与任何人并行 |
| **4** | **4** | ★T-015→T-021（表格 → 分栏，同一 `stack.rs` 租约）· T-017→T-018（图 → 公式，同一 `pdf.rs`）· T-037→T-038→T-039（表格数据链）· T-040（五预设） | 批 4 的 `stack.rs` 只给一个人：表格 27 人日 + 分栏 20 人日，整批都在他身上 |
| **5** | **2** | **T-049** 阻塞项重评估 + 收口：清单 `--bless` + 基线复核 + 全仓 `make gates` + 台账回写 | 由 integrator 做；`T-016/T-020/T-023/T-025/T-027/T-028/T-030/T-031/T-041` 在规格落地后按 §3.3 重新入队 |
| **6** | **3** | ★T-063（`crates/matia-plugin`，全库唯一的新 crate）· ★T-066（`presenter/plugin_api.rs`）· 其余 T-064 · T-065 · T-067 · T-068 · T-069 · T-070 | **插件链（§2.9）**：T-063 是所有人的前置。`plugin_cmds.rs`/`plugin_api.rs` 全是**新建文件**，不抢批 1/2 的 `presenter` 租约；**唯一的共享文件是 `undo.rs`（T-065）**——它是 `D-P` 单写者，**谁在改 `undo.rs` 就先让路**。`.mdeck` 链（T-034..T-036）在批 3 已占 `render/`，与此不重叠 |

### 3.2 每批的集成检查点（命令可整段粘贴）

**所有批次共用**：`make gates`（`Makefile` 的 `gates:` recipe = **17 步**）。
**判据只看退出码**：负控制会**故意**打印 `❌`（工具原话），所以"日志里有没有 ❌"不是判据。

#### 批 1 检查点
```bash
git status --short                      # 只应有本批文件
git rev-parse --short HEAD
make gates; echo "exit=$?"              # 必须 0
bash scripts/sample.sh                  # 3 页 / ≥3000 字形 / 文本层 ≥1000 B
bash bench/b1-stress-book/verify.sh     # 14 项（T-007/T-008 后仍须全过）
pdffonts out/sample/lesson-3p.pdf | tail -n +3 | awk '{print $4,$5,$6}'   # T-003：yes yes yes
grep -ac '/Subtype /Type3' out/sample/lesson-3p.pdf                       # T-003：0
python3 -c "import os;n=int(os.popen('pdfinfo out/sample/lesson-3p.pdf|awk \"/^Pages/{print \$2}\"').read());b=os.path.getsize('out/sample/lesson-3p.pdf');print('bytes/page',b//n,'target<=120000')"
shasum -a 256 -c /tmp/before.sha        # T-008：Page.items 为空 ⇒ 与改造前字节相同
bash tools/check-dead-code.py           # 0 个
bash tools/check-verify-list.sh         # 缺失 0
bash tools/check-verify-manifest.sh --bless && bash tools/check-verify-manifest.sh
cargo build -p shell-desktop-egui       # T-024（integrator 已加 workspace member）
```
**看三个数字**：单页字节数（142,173 → ≤120,000）、`pdffonts` 三列、`make gates` 的 exit。

#### 批 2 检查点
```bash
cargo test -p matia-core --test rollback_termination      # T-009：3 行块/2 行容量必须终止
cargo test -p matia-core --test node_table                # T-010
cargo test -p matia-core --test grid_gap                  # T-011
cargo test -p matia-core --test doc_props                 # T-012
cargo test -p matia-cli  --test pdf_text_fidelity         # T-004：ratio == 1.0
cargo test -p matia-core --release --test export_cache -- --nocapture        # T-006（在途：7 条断言）
bash tools/gate-g6-typeset.sh && bash tools/fixtures/g6-negative.sh          # T-032 + T-002 负控制
bash tools/check-baseline.sh                              # T-033 前应仍是 SKIP；bless 后变"G7 通过"
make gates; echo "exit=$?"
```
**看两个数字**：文本层保真度（99.96% → **100.0%**）、`glyph_path` 调用数（14,544 → 唯一 `(gid,字号)` 对数 **593**；只按 gid 数是 575，缓存键必须带字号）。

#### 批 3 检查点
```bash
cargo test -p matia-core --test props_nodes     # T-013
cargo test -p matia-core --test fixed_boxes     # T-014
cargo test -p matia-core --test toc             # T-019（并删 known-missing 2 行）
cargo test -p matia-core --test render_outlines # T-005（并删 known-missing 3 行）
bash tools/check-known-missing.sh               # strict：已实现必须删行
grep -c '/Outlines' out/sample/lesson-3p.pdf       # T-005：≥1
grep -c '/TrimBox'  out/sample/lesson-3p.pdf       # T-005：≥1
cargo build -p matia-ffi --target aarch64-unknown-linux-ohos   # T-029（SDK 就绪时）
grep -rn 'LayoutResult\|matia_core::' shells/ohos/entry/src/main/ets | wc -l   # T-029：0
make gates; echo "exit=$?"
```

#### 批 4 检查点
```bash
cargo test -p matia-core --test table_split     # T-015：T1..T4 + 表头重印
cargo test -p matia-core --test columns         # T-021：两栏高差 ≤1 行
python3 tools/check-dead-code.py                # table_split_allowed / float_area_ok / balance_columns 行已删
zipinfo -1 /tmp/x.mdeck | sort | tr '\n' ' '    # T-034：六条目
cargo test -p matia-core --test math_boxes      # T-018
make gates; echo "exit=$?"
```

#### 批 5 检查点（收口）
```bash
bash tools/check-verify-manifest.sh --bless     # 一次性 bless 全批新增条目
bash tools/check-verify-manifest.sh             # 绿
python3 tools/check-assert-strength.py          # 新增条目 0 条弱断言
bash tools/check-verify-list.sh                 # 清单 ≥149 条（只增），缺失 0
bash tools/check-baseline.sh                    # G7 通过（人工 bless 之后）
bash bench/b1-stress-book/verify.sh             # 14 项
make gates; echo "exit=$?"
bash scripts/integrate.sh land                  # 候选分支在临时树里全绿才进主干
```

### 3.3 每批的「可分工判据」（开工前逐条勾，勾不齐不开）

| 批 | 开这批之前必须满足 |
|---|---|
| **1** | ① HEAD 的 `make gates` **exit 0** 且收据带 commit（`bash scripts/worker.sh gate <名字>`）；② `git status --short` 为空（无别人的在途文件）；③ 每个任务在其派工单上写明**持锁文件**（§2.0 规则 3），同一文件只出现一次；④ 每人 `worker.sh init` 建了 worktree + 独立 target；⑤ integrator 已为 `shells/desktop-egui` 加 workspace member，并已批准 §1.1 的 A-13 选项 B |
| **2** | ① **批 1 全绿收口**（`make gates` exit 0 + 清单已 `--bless`）；② T-003 的**体积账**写进 PR（142,173 → ? B/页，`pdffonts` 三列）；③ `cargo test -p matia-core --test two_pass_identity` 绿（否则后续所有 layout 工作会踩语义地基）；④ `line/` 链（T-044/T-046/T-047）**已占租约**且声明"同一人"（S1 串行对） |
| **3** | ① 批 2 全绿；② **T-012 已合入**（T-013/T-005 都要 props）；③ PDF 链完成第 2 次人工 `bless`（T-005 会改 PDF 对象表，早 bless 白做）；④ 鸿蒙：`bash tools/fetch-ohos-sdk.sh SDK_URL` 已成功，否则 T-029 只做"壳层 + 交叉编译"两件，不报"第一帧" |
| **4** | ① 批 3 全绿；② `T-008/T-009/T-013` 三件在主干（表格的前置三件套）；③ `page/mod.rs` 与 `stack.rs` 的租约**已归一人**（T-015 与 T-021 同租约）；④ S-06 若已裁定则把"逐格比对"并入 T-037 验收，否则 T-037 只认 sheet 数 |
| **5** | ① 全任务绿或明确记"阻塞 + 缺哪份规格"；② 清单锁 `--bless` 完成、`check-verify-manifest.sh` 绿；③ 基线 `G7 通过`；④ `bash scripts/integrate.sh land` 落地成功（green main） |

---

## 4. 覆盖矩阵（证明没有漏项）

### 4.1 产品边界 12 项「承诺能做到」+ 转向解锁的 C-13…C-16（本表补 C-16）

| # | 承诺 | 现状 | 任务 |
|---|---|---|---|
| C-01 | 打开 `.mta`，不支持的特性明确报错 | ✅ 已通（`MT-1005`，TD-12） | — |
| C-02 | A4 讲义版式（标题/段落/分页） | ✅ 已通 | — |
| C-03 | 16:9 演示版式，一块一屏 | ✅ 已通（`test_slide_one_block_per_page`） | 五预设剩余 → **T-040** |
| C-04 | 中文排版四项（禁则/挤压/中西间距/基线网格） | ✅ 4/4（T-044 挤压已接线、T-047 空格宽度已接；字形数 4843 无丢失） | — |
| C-05 | 段落两端对齐，右边缘齐版心 | ✅ 已通 | — |
| C-06 | 段落跨页不留孤行/寡行 | ✅ 已通（TD-01a + TD-15） | — |
| C-07 | PDF 可 Ctrl+F 搜到中文、复制不乱码 | ⚠️ 99.96%（丢 `#`/`-`/`-`） | **T-004** |
| C-08 | PDF 直接付印：字体全嵌入/出血/书签/可检索 | ❌ 差实现：`sub=no`、无 `/TrimBox`、无 `/Outlines`、142,173 B/页 > 120,000 | **T-003**（子集）+ **T-005**（印刷级） |
| C-09 | PDF/SVG/HTML 位置一致 | ⚠️ 三份同源已通，**跨格式坐标比对测试不存在** | **T-043**（阈值与公式见 `coordinate-contract.md` §2/§3） |
| C-10 | 撤销/重做；只撤销 AI 的改动 | ⚠️ 引擎侧通，壳侧 0 行、ABI 无 `undo/redo` | **T-026**（ABI）+ **T-025**（壳编辑闭环） |
| C-11 | 界面五语言（含阿语 RTL） | ✅ 已通（256 键 ×5） | RTL 接线 → **T-024**（`is_rtl`） |
| C-12 | 三窗口同时编辑互不干扰 | ⚠️ 引擎侧通（`test_ffi_handles_are_isolated`），壳侧 0 行 | **T-028** |
| **C-16** | 插件让软件变成"你行业的专用工具"（原 N-14）——**已按平台分档**：桌面全量 / 鸿蒙规则级（`product-boundary.md` §1.1 的分档段 + ADR-0021 §6.1） | ❌ 0 行：`crates/matia-plugin` 不存在（S0-29） | **T-063…T-067**（ADR-0019 的 T-30…T-34）+ **T-068**（`matia.compute`，鸿蒙没有 numpy 的替代物）+ **T-069**（对拍矩阵）+ **T-070**（Tier B 预算测试） |

> **C-13/C-14/C-15（HarfBuzz 三项）不在本表**：它们的前置链在 §4.2 的 P1/P4/P7 与 `engine-capability-spec.md` §3.3，
> 由 T-20…T-25 承接（本表是"任务视图"，HarfBuzz 的任务号沿用 ADR-0018 的两位数，与插件同一条纪律：
> **不复用三位数编号**）。

### 4.2 引擎规格 39 项「需前置」→ 10 个聚合任务（不是 39 条碎任务）

| 前置 | 节点数 | 节点 | 通道任务 | 消费任务 |
|---|---|---|---|---|
| **P1** props 通道 | 8 | Heading / Link / TableCell / TableCaption / TableNote / FigureCaption / BibEntry / ExerciseSet | **T-012** | **T-013** |
| **P3** 定高盒 + `PageItem` | 4 | List / Quote / Table / TableRow | **T-008** | **T-015**（Table/TableRow 的跨页切片）、**T-014**（List/Quote 的行盒 + 缩进） |
| **P4** 多字面 | 4 | Emphasis / Strong / Code / CodeBlock | — | **T-023**（阻塞 T-061） |
| **P5** 注区 | 3 | FootnoteRef / Footnote / Endnote | — | **T-016**（阻塞 T-060） |
| **P6** 资源管线 | 3 | Figure / VectorGraphic / Image | — | **T-017** |
| **P7** 内容模型裁决 | 8 | SubDocument / CrossRef / IndexMark / FigureGroup / Citation / Header / Footer / Watermark | — | **T-020**（阻塞 S-08/S-09） |
| **P8** 公式管线 | 2 | Math(inline) / MathBlock | — | **T-018** |
| **P9** 目录页码收敛 | 4 | TOC / FigureList / TableList / PageNumber | — | **T-019** |
| **P10** 分栏模型 | 2 | MulticolumnBlock / ColumnBreak | — | **T-021** |
| **P11** 修订模型 | 1 | TrackedChange | — | **T-022**（不做，M5） |
| **合计** | **39** | | | |

**B 组 12 类「立刻可做」**（work 量 S 且前置为空）：`Text` → **T-010**（今天**是错的**，不是缺的）；其余 11 类 → **T-014**。

### 4.3 技术债 TD-01..TD-23 逐行去向

| TD | 函数/项 | 状态 | 任务 |
|---|---|---|---|
| TD-01 | `para_split_allowed` | 已闭环 | A-13→TD-01a（`55d2f9b`） |
| TD-01 | `paginate` | **保留**（唯一消费者是 `proptest_invariants.rs`，不是死代码） | T-008 里改台账记为"proptest 专用" |
| TD-01 | `table_split_allowed` | 待接线 | **T-015** |
| TD-01 | `float_area_ok` | 待接线（等浮动体） | **T-017** |
| TD-01 | `balance_columns` | 待接线（等分栏） | **T-021** |
| TD-02 | `rule_heading_style` / `rule_ref_order` | 已闭环 | A-02（`f03cf6b`） |
| TD-03 | `plan_pdf` / `validate_plan` / `count_glyphs` | 已闭环（删） | A-01（`0e7e824`） |
| TD-04 | `compress_consecutive` | 未接线 | **T-044** |
| TD-04 | `split_runs` / `shape` | 未接线 | **T-045** |
| TD-04 | `used_chars` | 未接线 | **T-003**（子集输入） |
| TD-05 | `undo_human` / `redo_human` / `peek_human` | 未接线 | **T-026** |
| TD-05 | `is_rtl` | 未接线 | **T-024** |
| TD-05 | `within_ratio` | **已闭环**（allowlist 已无此行；`test_prop_length_within_ratio_matches_definition` 在调它） | — |
| TD-06 | `undo_ai` / `peek_ai` / `human_len` / `ai_len` / `apply_txn` | 未接线 | **T-026**（+ T-024 按钮态） |
| TD-07 | `page_to_svg` | **保留**（单页 SVG 导出留给 M1 图表导出） | T-001 补节记账 |
| TD-08 | 字体子集 | 未实现 | **T-003** |
| TD-09 | 撤销栈 9.22 MB/步 | 已闭环 | `7f76712` |
| TD-10 | `layout`/`parse`/`ids`/`t`/`registry`/`human_bytes`/`ai_bytes` | 未接线（壳/CLI 侧） | **T-024**（`t`/`registry`/`human_bytes`）· **T-048**（`parse`/`ids`）· **T-025**（`layout`） |
| TD-11 | 文本层丢 2–3 字符 | 未修 | **T-004** |
| TD-12 | `features_required` 特性门 | 已闭环 | `a6f9248`（+ T-015 的"先测后白名单"准入规则） |
| TD-13 | verify 读不到 props | 未修 | **T-042** |
| **TD-14** | **全仓 0 命中**（只有台账外的引用） | 编号悬空 | **T-001**（分配或删除） |
| TD-15 | 孤寡行验证缺口 | 已闭环 | `c19b36c` |
| TD-16 | 目录/页码标签/页眉 | 部分可派 | **T-019**（目录，阿拉伯页码）+ **T-020**/**T-058**（页眉页脚） |
| TD-17 | 图/子图 | 未实现 | **T-017**（Figure）+ **T-020**（FigureGroup 映射） |
| TD-18 | 交叉引用寻址 | 未实现 | **T-020** |
| TD-19 | `/Outlines` 书签 | 已闭环（`7c5fac2`；余量见 R-07/S-19） | T-005 |
| **TD-20** | **全仓 0 命中**（引擎规格 E-15 已点名） | 编号悬空 | **T-001**（分配或删除） |
| TD-21 | PDF 零压缩 | 已闭环 | `fd45885` + `a534298` + `cde169c` |
| TD-22 | FFI 空壳 | 已闭环 | `50d192c` + `85063c1` |
| TD-23 | 大字死循环 | 已闭环 | `b83f181`（+ T-009 把补丁升级成结构保证） |

### 4.4 GUI（桌面 + 鸿蒙）逐条落点

| 规格条款 | 落点 |
|---|---|
| §2.1 框架（egui + eframe，不走 C ABI） | **T-024** |
| §2.2 R1 菜单/工具栏 | **T-024**（真实标题等 **T-050/S-01**） |
| §2.2 R2 大纲 | **T-024**（一级）+ **T-027**（层级，需 T-013 + S-08） |
| §2.2 R3 画布 | **T-024**（`raster.rs` 纹理；hit_test 见 T-025/S-02） |
| §2.2 R4 属性面板 | **T-027** |
| §2.2 R5 状态栏（页码/字数/耗时/字体） | **T-024**（`pages.len()`/`glyph_count`/`budget::check`/字体文件名） |
| §2.3 方案 A（像素缓冲）vs 方案 B（字形 mesh） | **T-024 走 A**（`raster.rs` 已在树里，零新依赖）；B 留 M2（需 `lyon` + 1 ADR） |
| §2.4 ①–⑧ + ⑫（只读+导出） | **T-024** |
| §2.4 ⑨⑩⑪（命中/编辑/重排） | **T-025**（阻塞 S-02） |
| §2.5 明确不做（协作/插件/AI 面板/多窗口级联/打印/题库模式/无障碍/批注 UI/主题） | 不派（§2.5 原文） |
| §3.1 鸿蒙路径（ArkTS → NAPI → EGL → eframe-ohos） | **T-029** |
| §3.2 复用/必须重写（窗口、生命周期、输入、IME、文件、构建） | **T-029**（窗口/输入/构建）+ **T-030**（IME/生命周期/文件） |
| §3.3 门槛（SDK/交叉编译/第一帧/IME/一致性） | **T-029**（前三项）+ **T-030**（IME）+ **T-031**（一致性） |

### 4.5 导出性能（F2 报告的 79–100 ms/页）

| 项 | 数值 | 任务 |
|---|---|---|
| 三形态导出 | 137–190 ms/页（B-8，release，本会话） | **T-006** |
| 仅 PDF 导出 | 40–50 ms/页（B-9，含进程启动） | **T-006** |
| 仅排版 | 1 ms/页（B-10） | — |
| 根因 | 三个导出器**各自**对每个字形实例调 `outline::glyph_path`；实例 4848 / 唯一 `(gid,字号)` 对 593 = **8.18×** 重复（只按 gid 是 575 个 = 8.43×） | **T-006**（缓存键 `(gid, 字号)`，`raster.rs` 已有同型缓存可照抄） |
| 机检判据 | `glyph_path` 调用数 == 唯一 `(gid,字号)` 对数（14,544 → **593**；在途实现 `tests/export_cache.rs` 已实测） | **T-006** |
| 无门禁的那一半 | "单形态导出 ms/页 ≤30" 的阈值**不存在**（`budget.rs` 只有 `EXPORT_PDF` = 10 s/100 页） | 新增阈值属 **T-056**（§7-⑨ 规格未定）；T-006 只报数不设门 |

---

## 5. 风险与退化点

### 5.1 三个最容易退化成串行的任务

| # | 任务 | 为什么 | 缓解 |
|---|---|---|---|
| **1** | **T-015 表格** | 27 人日（评审口径 **190 天**）单格吃掉整批；跨页切片/表头重印只能写在 `layout/stack.rs`，而它同时被 T-009/T-019/T-021 占着 | 表盒构造（`layout/table.rs` 新文件，纯函数）可以由**第二个人**并行做；跨页部分必须租约持有者串行。**排期按 190 天，不许按 27 天承诺** |
| **2** | **T-008 盒通道** | 它一卡，`T-009/T-010/T-011/T-013/T-014/T-015/T-019/T-021` **七个**任务全部排在后面（`layout/build.rs` + `stack.rs` 是 S1'/S3' 串行对）。两个人同时改 `layout` 会让 `BreakToLine` 与 `Grid` 的索引错位，**编译器不报错**，只是字形错位 | T-008 先落 `two_pass_identity`（字节不变）这条黄金判据，之后每个接续任务都先跑它；租约在批 2/3 全程不换手 |
| **3** | **T-003 字体子集** | `render/pdf.rs` 是 W-DM 单消费者，T-004/T-006/T-005 三个目标全排在它后面；且子集一落地必须**人工 bless 基线**（`tools/bless-baseline.sh` 只有人能跑），这段时间所有改 PDF 的任务都会被 baseline 冲突卡住 | T-003 单独成链首；bless 排在批 2 收口（T-033），期间 T-005 只准备代码不合入 |

> 第四个隐患（不是串行，是外部阻塞）：**T-029 鸿蒙**同时缺 `SDK_URL` 与设备，`T-030/T-031` 又缺验收装置（T-062/T-052）。这四个任务**现在开工只会产出无法验收的代码**——先把 T-024 桌面壳做出来，鸿蒙等 SDK 与装置。

### 5.2 范围账（要砍就从这里砍，数字都能直接加总）

| 砍 | 省（人日） | 后果 |
|---|---|---|
| T-034..T-036（`.mdeck` 演示包） | 40 | 讲课场景丢失（P3 教师是主要付费方之一） |
| T-037..T-039（表格数据 + 三重一致） | 18 | 教研员"打开 xlsx 改一格"的验收动作没了 |
| T-016/T-017/T-018（注区/图/公式） | 90 | M1 的"插图/公式/脚注"三项内容能力全丢 |
| T-020/T-023（内容模型裁决/多字面） | 40 | 交叉引用、页眉页脚、加粗斜体全无 |
| **T-063..T-070（插件引擎，§2.9）** | **69** | ADR-0019 的 C-16 整条落空——"插件是项目最核心的差异化能力"这句话只剩 PPT。**但这 69 人日里 8 人日是 `matia.compute`（T-068）**：砍掉它等于承认"鸿蒙上没有任何数据处理能力"（`product-boundary.md` N-19） |
| 全表合计 | **可派 46 项 ≈465 人日**（乐观）／**≈714 人日**（T-003 取 111、T-015 取 190 的规划口径）；**含阻塞/规格项 70 项 ≈579 / ≈828 人日** | 与 `product-boundary.md` §5 的"缺 13.4 个月"同源。**旧口径各有 +69**（ADR-0021 §6 之后的插件重估：396→465 / 645→714 / 510→579 / 759→828） |

### 5.3 五条不能再踩的坑

1. **不许用"日志里有几个 ❌"判门**：负控制故意打印 ❌；只认 `exit code`。
2. **不许改阈值把门变绿**：`budget.rs` 的 30 ms / 3 s / 16 ms / 10 s 来自 PRD §23.1（改需 ADR-0012）。
3. **不许先加 `SUPPORTED_FEATURES` 再补测试**（TD-12 的成因就是"声明支持零成本"）。T-015 必须"先测后白名单"。
4. **不许在仓库树里做实验**（E2）：临时改动进 `mktemp` 快照或独立 worktree。
5. **报绿必须绑 commit**：`bash scripts/worker.sh gate <名字>` 的收据；贴不出 `commit=` 的"绿"不作数。

---

## 6. 附录 A：多行验收命令（整段粘贴）

> **本节的命令是「任务完成后」的验收，今天跑会有 3 条红**：§6.1 单页体积（142,173 > 120,000）、§6.2 文本层保真（ratio 0.9997）、§6.3 起的依赖尚未实现。
> 这三条红**正是它们能证明任务完成的理由**——如果今天已经是绿的，说明判据抓不到问题。

### 6.1 T-003 字体子集（C-08a）
```bash
cd "$(git rev-parse --show-toplevel)"
bash scripts/sample.sh
pdffonts out/sample/lesson-3p.pdf | tail -n +3 | awk '{print $4,$5,$6}'      # 期望：yes yes yes
grep -ac '/Subtype /Type3' out/sample/lesson-3p.pdf                          # 期望：0
python3 - <<'PY'
import os, subprocess
p = 'out/sample/lesson-3p.pdf'
n = int(subprocess.run(['pdfinfo', p], capture_output=True, text=True).stdout
        .split('Pages:')[1].split()[0])
b = os.path.getsize(p)
print('pages', n, 'bytes', b, 'per_page', b // n, 'target<=120000')
assert b // n <= 120_000, '单页仍 > 120 KB'
PY
pdftotext out/sample/lesson-3p.pdf - | grep -c '[一-龥]'                      # 期望 > 0
cargo test -p matia-core --test pdf_size
```

### 6.2 T-004 文本层保真（C-07）
```bash
python3 - <<'PY'
import subprocess, difflib, re
src = open('docs/sample/lesson-3p.txt', encoding='utf-8').read()
out = subprocess.run(['pdftotext', 'out/sample/lesson-3p.pdf', '-'],
                     capture_output=True, text=True).stdout
norm = lambda s: re.sub(r'\s+', '', s.replace('\f', ''))
a, b = norm(src), norm(out)
sm = difflib.SequenceMatcher(None, a, b)
print('src', len(a), 'pdf', len(b), 'ratio %.6f' % sm.ratio())
for tag, i1, i2, j1, j2 in sm.get_opcodes():
    if tag != 'equal':
        print(tag, repr(a[i1:i2]), '->', repr(b[j1:j2]))
assert len(a) == len(b) and sm.ratio() == 1.0, '文本层丢字符'
PY
```

### 6.3 T-008 盒通道（P3 / §6.1–6.3 黄金判据）
```bash
bash scripts/sample.sh && shasum -a 256 out/sample/lesson-3p.pdf > /tmp/before.sha
# ---- 改代码：BuiltItem / Footprint / PageCursor / Page.items ----
cargo test -p matia-core --test two_pass_identity
cargo test -p matia-core --test page_fill
bash scripts/sample.sh && shasum -a 256 -c /tmp/before.sha || {
  echo "❌ 不是纯增量：Page.items 为空时必须逐字节相同"; exit 1; }
cargo test -p matia-core && bash tools/gate-g6-typeset.sh
```

### 6.4 T-009 回滚终止性（§2.5 / E-6）
```bash
cargo test -p matia-core --test rollback_termination -- --nocapture
cargo test -p matia-core --test page_overflow            # 原有 4 条不许回退
BIN=target/debug/matia-cli
printf '短文本测试。' > /tmp/s1.txt
python3 - <<'PY2'
import subprocess, time
t0 = time.time()
try:
    p = subprocess.run(['target/debug/matia-cli', 'typeset', '/tmp/s1.txt', '--size', '200',
                        '--font', 'assets/fonts/SourceHanSerifSC-Regular.otf', '--outdir', '/tmp/lp'],
                       capture_output=True, timeout=5)
    print('exit', p.returncode, 'ms', int((time.time()-t0)*1000),
          p.stderr.decode('utf-8', 'replace')[:120])
    assert p.returncode == 1                     # MT-2002
    assert (time.time()-t0) < 1.0
except subprocess.TimeoutExpired:
    raise SystemExit('❌ 仍然挂死（超时 5s）')
PY2
```

### 6.5 T-012 props 通道（P1-a）
```bash
cargo test -p matia-core --test doc_props
cargo test -p matia-core --test contracts          # 4 条契约测试
cargo test -p matia-core --test robustness         # 版本门三档
bash bench/b1-stress-book/verify.sh                # 第 7 项字段数断言随版本号同步
cargo run -q -p matia-cli -- dump-doc bench/b1-stress-book/book.mta -o /tmp/b1.canonical
cargo run -q -p matia-cli -- verify /tmp/b1.canonical --check all
```

### 6.6 T-003/T-004/T-006 的"改前红/改后绿"负控制写法（门禁夹具五条纪律）
```bash
# 1) 先喂饱别的门：夹具里不写 pub fn / unwrap / f32 / unsafe / println!
# 2) 第 0 步自证：改前跑一次必须红（把旧实现的输出留档）
# 3) 双向：既证明"该红的红"，也证明"该绿的绿"
# 4) 动真实文件必须可复原：备份 + trap + 结束时 sha256 逐字节断言
# 5) 清理干净：注入文件删掉并 [ ! -e ] 断言
```

### 6.7 T-024/T-026（GUI v0 + ABI）
```bash
cargo build -p shell-desktop-egui
cargo test  -p shell-desktop-egui
shasum -a 256 "$(ls -t out/*/a10*.pdf 2>/dev/null | head -1)" 2>/dev/null || true
cargo test -p matia-ffi test_ffi_undo_roundtrip
grep -c 'pub unsafe extern "C" fn matia_' crates/matia-ffi/src/lib.rs    # ≥17
python3 tools/check-dead-code.py
```

### 6.8 T-015 表格（S4）
```bash
cargo test -p matia-core --test table_split -- --nocapture   # T1..T4 + 表头重印
cargo test -p matia-core page::tests::test_table_span_min_rows
python3 tools/check-dead-code.py                              # table_split_allowed 行已删
bash tools/gate-g6-typeset.sh
bash tools/check-verify-list.sh                               # 缺失 0
```

### 6.9 T-029 鸿蒙（§3.1/§3.3）
```bash
bash tools/fetch-ohos-sdk.sh SDK_URL                      # 真实下载地址，未提供即"未验证"
cargo build -p matia-ffi --target aarch64-unknown-linux-ohos
grep -rn 'LayoutResult\|matia_core::' shells/ohos/entry/src/main/ets | wc -l   # 期望 0
```

---

## 附录 B：worker 手上的三条硬规矩（贴进每个任务卡）

1. **只写「独占文件」列出的路径。** 需要改别的文件 → 停手，报给 integrator，由它改单写者文件（`main.rs`/`lib.rs`/`registry.rs`/清单锁）。
2. **不许为了让门变绿而改断言/放宽阈值/删清单条目**（AGENTS.md；改阈值需 ADR-0012）。删行只许删 `tools/dead-code-allowlist.txt` 里**本任务对应**的那几行。
3. **交付物是「命令 + 数字」**，不是"完成 XX 模块"。PR 里必须贴：改了哪个不变量 / 哪个测试证明 / `make gates` 的 **exit code** / 本任务的验收命令输出 / `bash scripts/worker.sh gate <名字>` 的收据。

---

## 附录 C：一页速查（给派活的 integrator）

```
今天可开工（批 1，5 个 worker 位）：
  W1 T-003 字体子集        （pdf.rs + pdf_text.rs + font/，25 人日）
  W2 T-008 盒通道          （layout.rs + build.rs + stack.rs，15 人日）
  W3 T-007 content.json    （doc/mod.rs + zipread.rs，8 人日）
  W4 T-024 桌面壳 v0       （shells/desktop-egui/，15 人日）
  W5 T-001 → T-026         （台账 3 + ABI 6 人日）
批 2 起一条链一个人：pdf 链（T-004→T-006→T-005）· layout 链（T-009→T-010→T-011→T-013→T-014→T-019）· line 链（T-044→T-046→T-047）
现在**不要**开工：T-016/T-020/T-023/T-025/T-027/T-028/T-030/T-031/T-041（缺 T-051/T-052/T-053/T-057/T-058/T-060/T-061/T-062）
不做：T-022（TrackedChange，M5）
判绿：make gates 的 exit code；报绿必须带 commit
```

---

## §0.4 已拍板的决定与在途租约（2026-12-12）

| 决定 | 内容 | 对任务表的影响 |
|---|---|---|
| **D-01 = C 一人一摊并行** | GUI 与引擎同时开两条线 | **T-024（桌面壳 v0）与 T-003（字体子集）同时在跑**，两组文件零重叠 |
| **D-02 = 降** | 继续压 PDF 体积至 ≤60 KB/页 | T-003 升为批次 1 必做项，需 ADR-0017 |
| **D-03 = 加人** | 用加人补 13.4 个月缺口 | 并行度从 5 提到 **7**；受磁盘约束，需先装 `sccache`（每个独立 target 约 800 MB） |

**在途租约**：

| 任务 | 独占文件 | 负责人 |
|---|---|---|
| T-024 桌面壳 v0 | `crates/matia-desktop/**`、根 `Cargo.toml`、`docs/dev/desktop-shell.md`、`docs/dev/engine-requests.md` | I1 |
| T-003 字体子集 | `crates/matia-core/src/render/pdf.rs`、`render/cff.rs`、`docs/adr/0017-*.md`、`tests/pdf_subset.rs` | I2 |

**规则**：上面两组之外的人不许碰这些文件。GUI 侧需要引擎加 API 时写进
`docs/dev/engine-requests.md`，由引擎侧的人接——**不许自己动引擎**。
