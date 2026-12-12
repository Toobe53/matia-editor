# 产品边界与实现规格（可执行版）

> 版本：2026-12-12　状态：**可派活**
> 读者：后续 agent（照此开发）、老板（只看 §1.3 与 §5）、integrator（只看 §6）
> 定位：本文回答三件事——**做什么 / 不做什么 / 界面长什么样**，并把每一句变成可执行的判据。
>
> **不新增验收手段**：全部引用仓库里已有的东西（`make gates` / `cargo test` / `tools/*.sh` / `matia` 子命令 /
> `pdftotext`·`pdfinfo`·`pdffonts`·`pdftoppm` / `scripts/sample.sh`）。
> 唯一允许新增的是**测试函数**（ADR-0013）与**门禁的负控制**（`tools/` 下每条门都要能红）。
> 写不出可机检判据的项，一律进 §6.4「需先补规格」，并写清缺什么，**不假装能验收**。

---

## 0. 事实基线（每条都能当场复算）

以下数字是本文所有结论的地基。**凡文中出现的数字，要么在这张表里，要么带【来源】标注指向上表或原文。**

| # | 指标 | 实测值 | 复算命令（在本仓根执行） |
|---|---|---|---|
| S0-1 | crate 行数 | core **9071** / cli **1792** / i18n **568** / presenter **546** / ffi **308**（合计 12285） | `for d in crates/*/; do printf "%-22s %s\n" "$(basename $d)" "$(find $d -name '*.rs' \| xargs wc -l \| tail -1 \| awk '{print $1}')"; done` |
| S0-2 | GUI | **0 行**；`Cargo.toml` 无 egui/eframe；无 `shells/` 目录 | `grep -rn 'egui\|eframe' --include=Cargo.toml . \|\| echo 无GUI依赖; ls shells` |
| S0-3 | 导出形态 | **3 种**：PDF / SVG / HTML | `ls crates/matia-core/src/render/` → `html.rs pdf.rs pdf_text.rs registry.rs svg.rs` |
| S0-4 | 测试与清单 | 清单 **149** 条 / 已实现测试 **156** / 缺失 **0** / 已知未实现台账 **12** | `bash tools/check-verify-list.sh`（末行原文） |
| S0-5 | 门禁 | `make gates` **exit 0**（HEAD `a99f4a1`，2026-12-12 18:0x） | `CARGO_TARGET_DIR=target/p1 make gates; echo exit=$?` |
| S0-6 | 单页样张 PDF | **322,265 B**（315 KB/页） | `stat -f%z out/sample/lesson.pdf; pdfinfo out/sample/lesson.pdf \| grep Pages` |
| S0-7 | 生产路径 `.mta`→PDF | 2 页 / 1568 字形 / **2,290,182 B**（1.15 MB/页） | `./target/release/matia-cli build bench/a10-minimal/book.mta -o /tmp/a10.pdf` |
| S0-8 | `typeset` 12 页 | PDF **9,186,554 B** / 三份产物共 23.9 MB / **0.41–0.63 s**（34–52 ms/页，含三次导出） | `./target/release/matia-cli typeset /tmp/big2.txt --font assets/fonts/SourceHanSerifSC-Regular.otf --outdir /tmp/perf2` |
| S0-9 | 布局-only | 7 页 / 4461 字形 / **2 ms**（0.3 ms/页） | `./target/release/matia-cli bench --font assets/fonts/SourceHanSerifSC-Regular.otf --size 100 --rounds 5` |
| S0-10 | G6 语料 | 18 页 / 200 块 / 547 行 / 21,024 字 / PDF **28,142,593 B**（1.56 MB/页） | `bash tools/gate-g6-typeset.sh` 的 `G6 度量` 行 |
| S0-11 | PDF 内容流占比 | 12 条内容流合计 **9,170,252 B = 文件 99.8%**；单页流 754,336 B / 671 字形 = **1,124 B/字形** | 见 §4.1 的 python 复算片段 |
| S0-12 | 压缩 | 全文 **0 处** `/FlateDecode` | `python3 -c "d=open('/tmp/perf2/big2.pdf','rb').read(); print(d.count(b'/FlateDecode'))"` |
| S0-13 | 轮廓 vs 文本层 | 单页流里文本层 **7,139 B（0.9%）**，可见字形轮廓路径 **747,197 B（99.1%）**；24,783 条路径操作 | 见 §4.1 |
| S0-14 | 字体嵌入 | `Type 3, emb=yes, sub=no`；**133 个字形程序全是 10 字节空定义**（`1000 0 d0`，合计 6,056 B）→ 字体只承载不可见文本层，可见字形与它无关 | `pdffonts out/sample/lesson.pdf`；`python3` 复算（见 §4.1） |
| S0-15 | 超范围文档 | `matia build bench/b1-stress-book/book.mta` → **exit 1**，`MT-1005 unsupported feature: crossref` | 同左 |
| S0-16 | 特性白名单 | `SUPPORTED_FEATURES = &[]`（**空集，刻意**） | `grep -n 'SUPPORTED_FEATURES' -A3 crates/matia-core/src/doc/mod.rs` |
| S0-17 | FFI 面 | 7 个 `matia_*` 符号；`matia_layout` 直接 `Status::Ok`、`matia_open` 忽略入参 | `grep -n 'extern "C" fn' crates/matia-ffi/src/lib.rs` |
| S0-18 | 命令表 | 230 条，id 形如 `file.cmd00`（**占位**），`Command` 只有 `id` + `title_key` | `crates/matia-presenter/src/commands.rs` |
| S0-19 | 文案 | 256 键 × 5 语言，构建期缺键即编译失败 | `head -8 crates/matia-i18n/i18n/en.toml` |
| S0-20 | 块类型 | `BlockKind` 只有 **2 个变体**（`Heading1` / `Paragraph`） | `sed -n '/pub enum BlockKind/,/^}/p' crates/matia-core/src/layout.rs` |
| S0-21 | 节点字段 | `Node { id, kind, parent, unknown, text }`——**无 props**（无 level/字号/行距） | `sed -n '/pub struct Node/,/^}/p' crates/matia-core/src/doc/mod.rs` |
| S0-22 | 交互层空缺 | `hit_test` / `DocCtx` / `CommandHandler` 全仓 **0 命中** | `grep -rn 'hit_test\|DocCtx\|CommandHandler' crates/ --include=*.rs` |
| S0-23 | 排版速度（文档值） | **118 ms/页**（14 页 1646 ms，release） | `docs/dev/reality-check-2026-12-12.md` §三 |
| S0-24 | PDF 体积（文档值） | **2.4 MB/页** → 100 页 240 MB | 同上 |
| S0-25 | 预算 | 单页排版 ≤ **30 ms**；100 页 ≤ **3.0 s**；导出 ≤ **10 s**；增量重排 ≤ **16 ms** | `crates/matia-core/src/budget.rs` + PRD §23.1 |
| S0-26 | 排期缺口 | M1 22.7 人月 / 788 天 / **26.3 个月**，计划 385 天 → 缺 **403 天 = 13.4 个月** | `docs/dev/architecture-review-2026-12.md` §六 |
| S0-27 | 机型 | Apple M2 / 24 GB / macOS 26.3（本文所有 ms 均为该机实测） | `sysctl -n machdep.cpu.brand_string; sw_vers` |
| S0-28 | **HarfBuzz 接入进度** | **0**：依赖未加、`shape/` 目录不存在 | `grep -rn 'harfbuzz\|harfrust\|rustybuzz' crates/ --include=*.rs \| wc -l` → **0**；`ls crates/matia-core/src/shape` → 不存在 |
| S0-29 | **插件引擎进度** | **0**：crate 不存在、`plugin` 字样 0 命中 | `ls crates/matia-plugin` → 不存在；`grep -rn 'plugin' crates/ --include=*.rs \| wc -l` → **0** |
| S0-30 | 转向的决策原文 | `docs/adr/0018-adopt-harfbuzz.md`（**已接受** 2026-12-12）、`docs/adr/0019-plugin-engine.md`（**已接受** 2026-12-12） | 两份 ADR 的"状态"行 |

> **口径（S0-28/29 的含义）**：两项都只是**已决定**，不是**已支持**。
> 本文凡出现"阿拉伯文""竖排""连字""插件"的能力行，**现状一栏一律是"待做 + 任务号"**，
> 不许写成"已支持"（AGENTS.md 的口径纪律）。

> **口径警告（本文最重要的一条纪律）**：S0-8（含导出）与 S0-9（只排版）**差 100 倍**。
> 任何"快了/慢了"的结论必须写明是哪一口径，否则不可比。§4.4 把这件事变成门禁。

---

## 1. 能力边界

### 1.1 承诺能做到的（16 项：12 项有地基，4 项由 2026-12-12 转向解锁）

判据一栏是**命令 + 可断言结果**，全部可在干净树上复现。"现状"一栏是今天的真实状态，
不许把"差实现"写成"已有"。

> **C-13…C-16 的来源**：ADR-0018（HarfBuzz）与 ADR-0019（插件引擎）在 2026-12-12 把
> 原先写在 §1.2"不做"里的 4 项（N-01/N-02/N-03/N-14）挪到了这里。**编号 N 保留不删**（见 §1.2 的"已移出"标记），
> 这样指向 N-01 的旧文档不会断链。
> **这 4 项的现状全部是"待做"**，判据写得出、代码 0 行——这正是 S0-28/29 要钉住的事实。

| # | 用户看到的动作 | 引擎做的事（符号级） | 验收判据（命令 → 断言） | 现状 |
|---|---|---|---|---|
| **C-01** | 双击打开 `.mta`；文档要求本版做不到的特性时**明确报错**而不是少一半内容 | `doc::check_features(manifest.features_required)` → 不支持返回 `MT-1005`；`DocumentCodec::decode` → `Tree` | `./target/release/matia-cli build bench/b1-stress-book/book.mta -o /tmp/x.pdf` → **exit 1** 且 stderr 含 `MT-1005`；空需求的文档 `matia dump-doc` → exit 0（`test_doc_features_empty_requirement_always_ok`） | 已通（S0-15/16） |
| **C-02** | 看到 A4 讲义版式：标题、段落、分页 | `LayoutEngine::layout_flow(&blocks,&font,&setup)` → `LayoutResult{pages}` | `bash scripts/sample.sh` → 页数 ≥3、字形 ≥3000、文本层 ≥1000 B（脚本内三项硬断言，读成品 PDF 而非日志） | 已通（S0-6） |
| **C-03** | 看到 16:9 演示版式，一块一屏 | `LayoutEngine::layout_deck`（`PageSetup::slide_16x9`） | `cargo test -p matia-core test_slide_one_block_per_page` 绿；`matia typeset … --deck` → `pdfinfo` 960×540 | 已通 |
| **C-04** | 中文排版四项：行首行尾禁则、连续标点挤压、中西文间距、基线网格 | `line::kp`（整数 Knuth-Plass）+ `page::Grid` + `line/mod.rs` 挤压 | `bash tools/gate-g6-typeset.sh` → `禁则违规=0`、`p50/p95/max` 行宽误差 ≤5‰、`G6 判定 PASS` | 禁则/网格/间距已通；**挤压仅函数级**（`compress_consecutive` 未接线，TD-04） |
| **C-05** | 段落两端对齐，右边缘齐版心 | `layout` 末行伸缩 + `Line::width` 与字形 x 同源（`layout.rs:513-527`） | `cargo test -p matia-core test_layout_justify_fills_measure` 绿；G6 `max=0‰` | 已通 |
| **C-06** | 段落跨页不留孤行/寡行 | `page::para_split_allowed(total, at, 2, 2)`，不满足则断点前移 | `cargo test -p matia-core --test widow_orphan` 绿（夹具先红后绿，TD-15 已闭合）；`bash scripts/sample.sh` 字形数不变 | 已通（TD-01a） |
| **C-07** | 在 PDF 里 Ctrl+F 搜到中文、复制不乱码 | 不可见文本层 `3 Tr … TJ` + `/ToUnicode` | `pdftotext out/sample/lesson.pdf - \| grep -c '[一-龥]'` > 0；序列匹配 **99.96%（4846/4848）**，目标 100%（TD-11） | 已通；**差 2 字符**（待定位） |
| **C-08** | PDF 直接付印：字体全嵌入、出血、书签、可检索 | `outline::glyph_path` + `used_chars` → 子集；`render/pdf.rs` 写 `/TrimBox` `/Outlines` | `pdffonts` 三列 **yes yes yes**；`grep -c '/TrimBox'` ≥1；`grep -c '/Outlines'` ≥1；单页 ≤120,000 B | **差实现**（B-08/B-09 未做，S0-14） |
| **C-09** | 同一份文档导出 PDF / SVG / HTML，位置一致 | 三个 `Exporter` 共用一份 `LayoutResult` + `layout::page_point`（坐标契约） | `matia typeset` 一次产出三份且 `pdfinfo`/文本层非空；`cargo test -p matia-core test_contract_page_point` 绿 | 三份同源已通；**跨格式坐标比对测试尚未写**（`docs/dev/coordinate-contract.md` §3 点名的 `test_xplat_page_point_matches_pdf_svg` 全仓 0 命中）→ S-10 |
| **C-10** | 撤销/重做；只撤销 AI 的改动 | `Patch::from_diff` → `apply_patch`；`UndoStack`（64 MiB / 500 ms 合并 / AI 独立栈） | `cargo test -p matia-presenter` 绿；`cargo test -p matia-ffi test_ffi_undo_roundtrip` 绿（需先做 A-06） | 引擎侧已通；**壳侧 0 行** |
| **C-11** | 界面五语言（中/英/日/韩/阿，阿语 RTL 界面） | `matia_i18n::t(lang,key)`；`build.rs` 构建期缺键即失败 | `cargo test -p matia-i18n` 绿；删掉 `en.toml` 一个键 → `cargo build` **必须失败**（负控制） | 已通（S0-19） |
| **C-12** | 三窗口同时编辑，互不干扰 | 每窗口一套 `MatiaHandle`（`state.borrowed/pixels/seq` 隔离，`test_ffi_handles_are_isolated`） | `cargo test -p matia-ffi test_ffi_handles_are_isolated` 绿；三窗口内存 ≤ 单窗口 ×1.6（ADR-0010 验收，需壳） | 引擎侧已通；**壳侧 0 行** |
| **C-13** | 阿拉伯文/印度文/泰文**正文**能正确连写（原 N-01） | HarfBuzz 整形：`hb_buffer_set_script/direction` + `init/medi/fina/isol` + `rlig`；结果喂 `line::tokenize_items_shaped` | `matia typeset bench/ar.txt` → 字形数 **<** 码位数（连写生效）；`hb-shape` 同参数输出与本引擎 gid 序列**逐字形相同**（ADR-0018 验收第 1 条）；`pdftotext` 取回文本与源文本逐字符相同 | **待做 T-21…T-23**（真源 0 行，S0-28） |
| **C-14** | 西文 kerning + 连字（`fi`/`fl`/`ffi`），旧风格数字 | HarfBuzz `kern`/`liga`/`onum` 特性；`Token.adv` 改用 `x_advance` | ① `hb-shape` 对拍 `A`+`V` 的 `x_advance` 与我们的 `Token.adv` 相同；② 含 `fi` 的段 PDF 字形数 = 字符数 − 连字数；③ **回归门**：无 kern 影响的中文语料，改前/改后 PDF 内容流 `sha256` **相同** | **待做 T-22** |
| **C-15** | 竖排（縦組み）：括号转向、句读位置、标点旋转（原 N-03） | HarfBuzz `vert`/`vrt2` + `vmtx`；**我们**要另做竖排坐标轴模型（`page_point`/`Grid`/`Baseline` 各一套） | 竖排段落里字形 x 固定、y 递增；`（` 转向为 `︵`；行高按 `vmtx`；**前置**：`Section.props.writing_mode` 需要 props 通道（§6.4 S-08） | **待做 T-40**（卡 P1） |
| **C-16** | 装插件让软件变成"你行业的专用工具"：题目编号、参考文献格式、Excel 导入（原 N-14）**——承诺已按平台分档，见下方"分档"段与 ADR-0021 §6** | `matia-plugin`：~~CPython 嵌入~~（**已收窄，见 ADR-0021 §6**：桌面是 CPython 嵌入，鸿蒙是 RustPython-on-wasm）+ `plugin.toml` 权限清单 + 文档 API + 排版钩子 + 导出钩子 + UI 扩展点；**运行时按平台分档**：桌面 = CPython（全量 PyPI）；鸿蒙 = RustPython-on-wasm（**只有纯 Python 包，且禁止数据加工**）+ 声明式规则 | ADR-0019 的 5 条验收：① Python 插件能读写节点/注册菜单/导出前改内容 ② 插件崩溃或超时不影响宿主 ③ 未授权 `net` 的插件调 `requests` 必须报错 ④ 插件改动可撤销 ⑤ 示例插件 ≥3 个各有测试。**这 5 条只在桌面（Tier A）上可验收**；Tier B 的判据见 ADR-0021 §6 与 `docs/dev/plugin-spec.md` §3.15 | **待做 T-30…T-34**（= `docs/dev/work-split.md` 的 T-063…T-067；`crates/matia-plugin` 不存在，S0-29） |

> **C-16 的分档（ADR-0021 §6 实测后收窄，2026-12-12）**——一条承诺，两种成色，**不许再笼统说"插件支持 Python"**：
>
> | 档 | 在哪 | 能做到 | 明确做不到 |
> |---|---|---|---|
> | **桌面全量** | macOS / Windows / Linux（Tier A） | 任意 PyPI 库（含 `numpy`/`pandas`/`lxml`）、整篇文档进出、批量数据加工、任何钩子 | — |
> | **鸿蒙规则级** | 鸿蒙（Tier B + Tier C） | 纯 Python 包；**给选择器和规则、让宿主干活**（编号、格式检查、字段改名）；声明式规则全覆盖 | **数据加工**（整篇文档 json 往返：2000 节点 wasmi 上 23 139 ms / 桌面 6.4 ms，**3621 倍**）；C 扩展库（wasip1 无 `dlopen`）；打字路径钩子（10–50 ms 预算内 wasmi 只够几十个节点） |
>
> 依据：ADR-0021 **§6.1**（三条硬约束）、**§6.2**（四个推翻条件裁决）、**§6.3**（fuel 指令级预算）。
> 规则正文在 `docs/dev/plugin-spec.md` §3.15；27 个 `doc.*` 的逐条档次在同一文件 §3.12。
> **"鸿蒙也支持 Python 库"是违规表述**（只支持纯 Python 包，且不许做数据加工）——见 `AGENTS.md` 口径纪律。

**这张表的用法**：任何"我们已经支持 X"的说法，必须能指到表中一行并跑出判据。
指不到的，就不是承诺，是愿望。

### 1.2 明确不做的（19 项编号保留；其中 4 项已移出本表）

> **2026-12-12 更新**：**N-01 / N-02 / N-03 / N-14 已由 ADR-0018 / ADR-0019 移出本表**，能力承诺移到 §1.1 的 C-13–C-16。
> **编号不删、不重排、不复用**（与 STD-D10 的"编号只增不删"同一条纪律）：旧文档/旧 PR 里指向 N-01 的链接仍然有效，
> 点进来会看到"已移出 + 去哪儿了"。原文的**理由**保留（划掉但可读），因为后人需要知道"为什么曾经这么定"。

| # | 不做 | 为什么（硬约束，不是偏好） | 再有人提议时的回答 |
|---|---|---|---|
| **N-01** | ~~阿拉伯文/印度文**正文**排版~~ → **已移出，改承诺为 C-13**（ADR-0018，2026-12-12） | **当时的理由（已失效）**：自研 shaping 只有 `outline::glyph_for`（cmap）+ `outline::advance`（hmtx），**无 GSUB/GPOS**（全仓 0 命中）→ 阿拉伯文会排成孤立字母。`deny.toml` 同时禁 `harfbuzz-rs`/`rustybuzz`/`harfrust`/`swash` | 不必再提议：直接做 **T-21…T-23**。若要回退到自研 shaping，必须先推翻 **ADR-0018**（不是在 PR 里顺手改） |
| **N-02** | ~~西文 kerning / 连字（fi、fl）~~ → **已移出，改承诺为 C-14**（ADR-0018） | **当时的理由（已失效）**：同 N-01（GPOS/GSUB 范畴） | 直接做 **T-22**；验收含一条**回归门**：无 kern 影响的中文语料改前/改后 PDF 内容流 `sha256` 必须相同 |
| **N-03** | ~~竖排（縦組み）~~ → **已移出，改承诺为 C-15**（ADR-0018） | **当时的理由（一半仍成立）**：需 `vert`/`vrt2` 特性（现在由 HarfBuzz 提供）；但 `outline::vertical_metrics` 只有度量、**无排布逻辑**——这一半**没变**，坐标轴模型仍要我们做 | 做 **T-40**，但前置是 props 通道（§6.4 S-08）与竖排坐标轴模型。**别把"HarfBuzz 有 vert"当成"竖排能做了"** |
| **N-04** | 实时多人协作 | 架构无 CRDT：撤销是单写者 `Patch`（`NodeEdit{index,before,after}` 按节点下标），多写者语义未定义；ADR-0010 单进程多窗口只是"同文档只读跟随" | 这是新架构（OT/CRDT + 冲突合并 + 权限），不是功能项；PRD §1.4 已列非目标 |
| **N-05** | 读 `.tex` 正文 | 铁律 6（PRD §1.2）：一旦解析正文就是在写 TeX 解释器，项目变五年计划。只转 `.cls/.sty` 的样式声明 | 见 PRD §17.1 的"转 / 不转"表 |
| **N-06** | AI 写正文 | 铁律 4：AI 只做改格式/查合规/生成图；出问题算作者的 | 这是责任边界，不是能力边界 |
| **N-07** | 云端编译 / 文档上云 | 铁律 3（单文件本地存储）+ 隐私承诺（不收集文档、AI 走用户 key） | 上传即破承诺；要做得重写商业模型 |
| **N-08** | 嵌套表格 | PRD §1.4 非目标；且表格布局本身 0 行（S0-16 的 `SUPPORTED_FEATURES` 空集） | 先把非嵌套表格做出来再讨论 |
| **N-09** | 手写公式识别 | PRD §1.4 非目标；公式当前是 `ratex` 盒子（未实现） | 识别是另一条技术线（OCR/笔迹），不共用引擎 |
| **N-10** | 海报 / 社媒图 | PRD §1.4 非目标：产品是"能印的书"，不是"好看的图" | 会拉走版式预算，且与"逐页等同预览"承诺冲突 |
| **N-11** | 移动端精简版（功能裁剪版） | 铁律 A1/ADR-0006：功能只写在 presenter，三端命令表必须 230 条完全相等；做精简版=开分叉 | 移动端只允许"渲染窗口小"（只画当前页±2），不允许"功能少" |
| **N-12** | 第二套内容模型 / 导入 `.docx` 正文 | ADR-0015：`.mta` 是唯一可编辑源，其余全是导出物 | 导入 docx 正文 = 造第二个模型，M7 冻结窗口内禁止 |
| **N-13** | 用 egui 自带文本渲染 | ADR-0003：egui 只当"面板系统 + 三角形渲染器"，页面文字一律走**我们的 shaping 输出**（ADR-0018 后 = HarfBuzz 输出 → mesh） | 用 egui 文本就绕过了我们的断行与坐标契约，"三端逐页相同"当场失效。**这条不因转向而松动**：换成 HarfBuzz 只是换了整形器，坐标与断行仍是我们的 |
| **N-14** | ~~插件系统 / 扩展包商城~~ → **已移出，改承诺为 C-16**（ADR-0019，2026-12-12 老板拍板"插件是灵魂"） | **当时的理由（已失效）**：PRD §4.2 写"需 2 万付费用户才立项"；M2 前范围冻结（M7）。→ 老板改判：插件是**最核心的差异化能力**，优先于"2 万用户"这个门槛 | 直接做 **T-30…T-34**。**范围冻结（STD-R02）仍然约束"内置输出形态与节点类型"**，只是插件不进这两个集合（见 `docs/dev/standards/00-index.md` §4） |
| **N-15** | 全局最优分页（O(n³)） | 架构评审 §五：收益 <0.5% 观感，代价是交互延迟 | 局部 KP + 孤寡行规则已经够了 |
| **N-16** | 用覆盖率当门禁 | ADR-0013：AI 全写模式下覆盖率会被假测试刷绿；改用"必须验证清单 + 断言强度门" | 已有 G4b/G5/G5b 三道替代门 |
| **N-17** | Word/PPT 与 PDF **像素级**一致 | PRD §16.2：docx 只承诺"尽量像"+差异报告；OOXML 无等价概念（固定行距/跨页表） | 承诺像素一致=承诺不可能，口碑反噬（R10） |
| **N-18** | 鸿蒙分布式 / 服务卡片 / 跨设备流转 | PRD §22.3：M7 可选；当前连第一帧都没有（R03） | 先有第一帧，再谈流转 |
| **N-19** | **鸿蒙上用 `numpy`/`pandas` 等 C 扩展库**（ADR-0021 §6 实测后新增） | **机制性不可用，不是工程量问题**：① 鸿蒙上没有原生 CPython（`plugin-spec.md` §7.5）；② Tier B 的 Python 跑在 `wasm32-wasip1` 里，而 **wasip1 没有 `dlopen`**，C 扩展无法在运行期加载；③ PyPI 上 numpy 的 **66 个 wheel 里一个 wasm 标签都没有**（`pip download --platform wasm32-wasip1 numpy` → `from versions: none`）；④ Pyodide 的 numpy 是 **emscripten ABI**（要 JS glue），`wasmi`/`wasmtime` 都加载不了。ADR-0021 §6.2 对推翻条件 3 的裁决：**库承诺保持"纯 Python"，不升级** | 不必再提"等生态成熟 / 自己编一个 wasm 版"：要 numpy 的插件**只在桌面跑**；鸿蒙侧的替代物是宿主侧 Rust 实现的 `matia.compute`（ADR-0021 §2.3，落地见 `docs/dev/work-split.md` 的 T-068），插件调它而**不是** `import numpy`。能翻案的唯一证据是"N1 验出有可用的 numpy wasm 构建"（ADR-0021 §5 推翻条件 3）——**今天没有** |

### 1.3 待定的（7 项编号保留：**D-05 已由 ADR-0018 关闭**，其余 6 项仍待拍板）

排列原则：**越靠前越卡住别人**。本文不替老板决策，只保证"信息足够决策"。

#### D-01　GUI 先做还是引擎先补？（卡住：全体后续工作）

| 选项 | 代价 | 后果 |
|---|---|---|
| A 先做 GUI 最小可用版（只读→可编辑），期间引擎不加新能力 | 3–4 个月（`docs/dev/reality-check-2026-12-12.md` §五 问题 1 的原估） | 第一次有"能给人看的东西"；但表格/图/公式继续缺，S4/S5 推迟 |
| B 先补引擎（表格/图/公式），GUI 推到 2027 下半年 | 表格 5.6 人月 + M4 两 pass 54 天（architecture-review §六） | 交付物仍是 PDF，**没有产品**；0 行 GUI 的状态再持续 6 个月 |
| C 并行（一人 GUI、一人引擎） | 需 integrator + 独立 `CARGO_TARGET_DIR`；`layout.rs` 单写者会排队（`docs/dev/module-ownership.md` C1） | 总工期最短，但"我绿了"必须绑 commit（AGENTS.md R4），协调成本真实存在 |

**决策所需最少信息**：① 首个付费客户/演示的时间点；② 能否接受"演示的是一个只读预览器"；③ 是否有第二个可全职的工程师。

#### D-02　13.4 个月缺口怎么补？（砍范围 / 延期 / 加人）

见 §5——三条路的代价、后果、最少决策信息都写在那里。

#### D-03　M1 的交付物形态：只交 CLI + 100 页 PDF，还是必须带界面？

- 选"只交 CLI"：省 3–4 个月，M1 验收（PRD §27.1 六项）本来就是引擎级；**代价**是没有可演示产品，融资/试点困难。
- 选"必须带界面"：M1 实际变成 M1+M2 的一部分，缺口从 13.4 个月变成 20+ 个月（§5 推算）。

#### D-04　表格是否留在 M1？

- 留：S4 才能过（教研员验收动作是"开 `.xlsx` 改一格再逐格比对"），代价 **5.6 人月**（architecture-review §六），且前置 M4 两 pass（已落第一步 `f369d0e`）。
- 砍：省 5.6 人月，M1 六项验收里第 2 项（跨页表格+表头重复）当场不可能达成 → M1 定义要改。
- **附带决策**：`SUPPORTED_FEATURES` 现在是空集（S0-16），加 `table` 前必须先有一条"单元格文本出现在 PDF 文本层"的测试（`docs/tech-debt.md` TD-12 的三步硬规则）。

#### D-05　shaping 熔断线是否允许触发？——**已关闭：老板选了"触发"**（ADR-0018，2026-12-12）

**原文保留**（供后人看这一步是怎么走过来的）：
> PRD §28 熔断线写死："第 6 个月仍排不出一页完整中文 PDF → 停自研 shaping，用现成库（铁律 2 让步）"。
> - 触发：违反铁律 2/ADR-0001，但能救排期；`deny.toml` 的四个 ban 要同时改。
> - 不触发：继续自研，缺口按 §5 处理。
> - **决策所需信息**：到 2027-06 的实测进度（G6 指标 + 标点挤压是否接线）。

**结论**：触发。ADR-0018 已接受——shaping 改用 HarfBuzz，`deny.toml` 四个 ban 由 **T-20** 移除。
**但熔断只解决"整形器"，没解决排期**：省下的是"写一个正确 OpenType 整形器"，
新欠上的是"把整形结果接进以字符下标记账的排版管线"（§1.1 的 C-13/C-14 判据 + `docs/dev/engine-capability-spec.md` §3.3 六项）。
**别把 D-05 的关闭读成"shaping 这条线不用管了"。**

#### D-06　鸿蒙的降级线定在哪？

PRD R03 触发信号是"M3 第 3 个月无第一帧"，应对是"降级为只读 + 导出"。
- **决策所需信息**：`eframe-ohos` spike 的结论（当前 0 行，`shells/` 不存在）；IME spike 的 4 条验收（PRD 附录 F.4）过没过。
- 代价：降级 = 丢掉"三端功能一致"这条卖点（PRD §27.2 A 表），但保住 M3 时间点。

#### D-07　输出格式从 10 种砍到几种？

现状 3 种（S0-3），PRD §16.2 列 10 种；M7 冻结窗口（2028-12 前）**要加一种必须先砍一种**。
- 砍到 3（PDF/SVG/HTML）：省 21 人月里的 ~17（导出总量 21 人月，PRD §26.1.1）。
- 保留 7：`docx/pptx/epub` 各 4/2.5/1.5 人月，且 Word 的"差异报告"是口碑关键（PRD §16.3）。
- **决策所需信息**：三类付费方谁先付钱（P1 教辅要 docx 交给出版社？P3 教师只要 PDF？）。

---

## 2. GUI 规格（当前最大空白）

**现状（S0-2/S0-22）**：0 行 GUI、无 egui 依赖、无 `hit_test`、无 `DocCtx`、无 `CommandHandler`。
`work-split` 的 32 个任务里有 3 个壳任务（B-18 桌面 / B-19 鸿蒙 / B-20 移动），**但没有一条界面规格**：
B-18 的验收只写"能开窗、打开 `.mta`、调 `matia_open/layout`、显示 `FrameView`"，而 `FrameView` 今天是空壳（S0-17）。
本节把空白补成可开发的东西。

### 2.1 桌面版用什么：egui + eframe（决策已存在，不再讨论）

| 项 | 结论 | 依据 |
|---|---|---|
| 框架 | **egui + eframe/winit** | ADR-0003 已接受；`deny.toml` 白名单含 MIT/Apache-2.0，egui 可进 |
| egui 的角色 | **只当"面板系统 + 三角形渲染器"**；页面文字一律自研 shaping → mesh | ADR-0003 §3、PRD §24.1 |
| 不用的部分 | `egui::Text`/`Label` 渲染正文、egui 的布局引擎算版面 | 同上（N-13） |
| 桌面壳与引擎的连接方式 | **同进程直接调 crate**（`matia-core` + `matia-presenter`），**不走 C ABI** | C ABI 是给非 Rust 壳（鸿蒙/移动）的；桌面壳是 Rust，走 FFI 只会多一层空壳（S0-17 证明它现在是空壳） |
| 工具链 | `rust-toolchain.toml` 钉 1.92.0，不改 | ADR-0003 §5 |

**为什么不是别的**：Qt 有 LGPL/iOS 冲突（ADR-0003 §2 选项 A/B）；Electron 排版性能天花板低（选项 D）；
原生三套 UI = 三份功能实现，直接违反 ADR-0006。

### 2.2 最小可用界面：**5 个区域**

一个能完成"打开→看→改→导出"的最小窗口 = 下面 5 块。少于 5 块无法完成闭环；多于 5 块属于 M2。

| # | 区域 | 内容 | 数据来源（**符号级**） | 现在缺什么 |
|---|---|---|---|---|
| **R1** | 顶部菜单 + 工具栏 | 文件/编辑/插入 三组命令按钮 + 快捷键提示 | `matia_presenter::commands::registry() -> &'static [Command]`；标题 `matia_i18n::t(lang, cmd.title_key)` | **命令 id 是占位**（`file.cmd00`），标题是 `"File command 00"` → 需先补规格 S-01 |
| **R2** | 左侧大纲 | 标题列表，点击跳页 | `Tree.nodes` 过滤 `kind == "Heading"`；页码来自 `LayoutResult.pages[].blocks[].id` | `Node` 无 `level` 字段（S0-21）→ 只有一级；层级需 S-08（props 通道） |
| **R3** | 中央画布 | 分页版面、可滚动、可缩放、光标/选区 | `LayoutResult.pages[p].blocks[b].lines[l].glyphs[g]` + `layout::page_point(res, g.x, g.baseline)` | **无光栅化/无 hit_test** → §2.3 两方案 + S-02 |
| **R4** | 右侧属性面板 | 页面参数（纸张/页边距/字号/行距/标题字号） | `PageSetup{width,height,margin,body_size,heading_size,line_height_permille}`（`LayoutEngine::validate_setup` 校验） | 缺"块级属性"（字号/缩进在 `content.json` props，未读，TD-13） |
| **R5** | 底部状态栏 | 页码 / 字数 / 本次排版耗时 / 字体+字号 | `pages.len()`、`glyph_count`、`Instant` 差值 + `budget::check(PAGE_LAYOUT, ms)`、`setup.body_size` + 字体文件名 | 字体**家族名**未解析（无 `name` 表读取）→ 先显示文件名 |

**状态栏四项的来源是 PRD §13.2 的 `[statusbar] items = ["页码","字数","编译耗时","字体"]`**，不是本文发明。

布局文件也照 PRD §13.2 的数据驱动（`[layout]` + `[[panel]]` + `[statusbar]`），
面板内容由 `panel.id` 决定，**不允许写脚本**；同一断点下不同设备必须长得一样（PRD §13.2 规则）。

### 2.3 编辑区怎么渲染：两个方案，各自代价

#### 方案 A：引擎给 `FrameView` 像素缓冲，壳只贴图

- 链路：引擎光栅化 → `matia_acquire_frame` 借出 `FrameView{format,width,height,stride,len,data}` → 壳拷贝上屏 → `matia_release_frame`。
- **今天的真实状态**：这条链路是空壳。`matia_layout` 直接返回 `Status::Ok`（不排版），`matia_acquire_frame` 只是 `resize(len, 0)` 分配一块全零缓冲（S0-17）。**没有任何光栅化器**：`render/` 只有 pdf/svg/html 三个矢量导出器，全仓无 `raster`/`bitmap` 模块。
- 代价：
  1. **必须新写光栅化器**（字形轮廓 → 位图 + 抗锯齿 + 合成 + 滚动局部重绘）。这是 8–12 人周量级的新 crate，且要与 PDF/SVG 的坐标契约对齐。
  2. 帧协议按像素分辨率固定：A4@150dpi = 1240×1754×4 = **8.7 MB/帧**；缩放/滚动都要重传整帧，与 PRD §23.1「只渲染当前页±2 页、字形图集 ≤32MB」直接冲突。
  3. 优点也是真的：**三端像素一致**（dev doc §18.4 第三层）自动成立——三端跑同一份光栅化器。
- 结论：**M1 不做**。它是"移动端不链接 egui"时的兜底方案，见 §3。

#### 方案 B：egui 直接画字形 mesh（ADR-0003 指定的路）

- 链路：`LayoutResult` → `outline::glyph_path(font, gid, size) -> Vec<PathCmd>` → 三角化 → `egui::Mesh`（纹理图集）+ `page_point` 给的坐标。
- 代价：
  1. 需要**轮廓三角化**：自写（~1–2 周）或引 `lyon`（MIT/Apache，过 `deny.toml`）。建议引 `lyon`，自写部分只保留缓存键。
  2. 需要**字形缓存**：键 `(gid, size)` → 图集位置；CJK 常用 3000 字 × 2 档字号 ≈ 可控（PRD §23.1 给的字形图集预算 32MB）。
  3. 需要**命中测试**（0 行，S0-22）：新写 `hit_test(&LayoutResult,(x,y)) -> Option<(BlockId,usize,usize)>`，口径见 S-02。
  4. 每帧只画可见页：滚动时不重排，只重画（与 PRD §23.1 翻页 ≤16ms 一致）。
- 代价的另一面：像素一致性判据要自己建装置（`pdftoppm -gray` + `tools/pixel-diff.py`），判据两条（几何 ≤1px + 视觉 ≤0.05%，ADR-0020；dev doc §18.4 第三层）。
- **推荐 B**：它是 ADR-0003 的原意；A 需要先写一个我们本来不需要的光栅化器。

| 对比项 | A 像素缓冲 | B 字形 mesh |
|---|---|---|
| 今天有多少代码 | 0（缓冲分配是空壳） | `outline::glyph_path` 已存在，缺三角化 |
| 新增模块 | 光栅化器（新 crate，8–12 人周） | 三角化 + 图集 + hit_test（~3 人周） |
| 缩放/滚动 | 整帧重传（8.7 MB/帧 @150dpi） | 重画 mesh，不动布局 |
| 三端像素一致 | 自动（同一光栅化器） | 需建装置（pdftoppm + pixel-diff，两条判据：几何 ≤1px / 视觉 ≤0.05%） |
| 与 ADR-0003 的关系 | 偏离（等于另建渲染栈） | 一致 |
| 移动端可用性 | 好（壳最薄） | 需 eframe-ohos 跑通（§3） |

### 2.4 完整交互流程：打开 → 编辑 → 导出（12 步，标 API）

```
① 启动            skrifa::FontRef::new(&font_bytes)                    → 进程级共享（ADR-0010）
② 文件→打开       zip 读 manifest.json + content.json
③ 特性门          doc::check_features(&features_required)              → 不支持即 MT-1005，中止
④ 解码            DocumentCodec::decode(canonical)                     → Tree（MT-1002/1003）
⑤ 参数校验        LayoutEngine::validate_setup(&setup)                 → MT-2002/5001
⑥ 组块            layout::layout(&tree,&font,&setup) 内部调 paragraphs()  → Vec<(BlockKind,String)>
⑦ 排版            LayoutEngine::layout_flow(&blocks,&font,&setup)      → LayoutResult
                  （门面今天只有 blocks 入口；Tree 直排只有 layout::layout）
⑧ 上屏            page_point(res,g.x,g.baseline) → egui::Mesh          → 画布（只画可见页）
⑨ 点击定位        hit_test(&res,(x,y)) -> (BlockId,line,glyph)         ← 0 行，需新写（S-02）
⑩ 编辑            Patch::from_diff(&before,&after,Human,now_ms)
                  apply_patch(&tree,&patch,Forward) → 新 Tree
                  UndoStack::push(patch)                               → 64 MiB / 500 ms 合并
⑪ 重排            layout_flow(...)（全量；supports_incremental_relayout()==false）
⑫ 导出/保存       Registry::with_builtin().export(ExporterId::Pdf,&res,&font,&opts,&need)
                  DocumentCodec::encode(&tree) → 临时文件 + 原子替换
```

**每一步今天能不能走通**（这决定 GUI 任务的切法）：

| 步 | 状态 | 卡点 |
|---|---|---|
| ①②③④ | ✅ 可走 | ③ 目前在 CLI 里调用（`cmd_build`），GUI 要重接一次 |
| ⑤⑥⑦ | ✅ 可走 | ⑥ 只认 `Heading`/`Paragraph`/`Exercise`/`Text` 四类（其余 `continue` 丢弃）→ 与 ③ 的拒绝策略配套使用；**门面缺口**：`LayoutEngine` 没有 `layout_tree(&Tree)`，壳只能直接调 `layout::layout`（收窄计划见 `docs/dev/api-narrowing-plan.md`） |
| ⑧ | ❌ 缺三角化 | 需 egui mesh + `lyon`（§2.3 方案 B） |
| ⑨ | ❌ 0 行 | 需 `hit_test` + 坐标口径规格（S-02） |
| ⑩ | ✅ 引擎侧可走 | `Patch`/`apply_patch`/`UndoStack` 全在（TD-09 已修） |
| ⑪ | ⚠️ 可走但慢 | 全量重排；`supports_incremental_relayout()` 默认 `false`（facade.rs） |
| ⑫ | ✅ 可走 | 导出 5 参数签名见 `Registry::export` |

**因此 GUI 的最短可交付切法**：v0 = ①–⑧ + ⑫（**只读 + 导出**，不需要 hit_test、不需要编辑）；
v1 = 加 ⑨⑩⑪（编辑闭环）。v0 一个人 2–3 周可交付，且立刻能拿去做"打开→看→导出"演示。

### 2.5 GUI 明确不做（M1–M2）

| 不做 | 推到 | 依据 |
|---|---|---|
| 实时协作 | 永不做 | N-04 |
| 插件/脚本/扩展点 | M6+ | N-14、PRD §4.2 |
| AI 面板（查合规/修格式/生成图） | M3 | PRD §4.1 |
| 多窗口、分屏、会话恢复 | M2 | PRD §14.1、ADR-0010 |
| 应用内打印 | M2 | PRD §16.5 |
| 题库/绘图/校对模式 | M2 | PRD §13.3 |
| 无障碍（屏幕阅读器/键盘全流程） | M5 | PRD §21 |
| 批注/修订/版本历史 UI | M5 | PRD §19.1（模型先进 M2，界面后进 M5） |
| 自定义主题/skinnable UI | 不做 | 无决策支持；ADR-0003 已接受"无原生观感" |
| 富文本块级属性面板（字号/缩进 per block） | M2 | 依赖 S-08（props 通道） |

---

## 3. 鸿蒙版规格

### 3.1 路径（照 PRD §22.2 + 附录 F，不重新设计）

```
ArkTS 壳（EntryAbility / Index.ets / NativeBridge.ets / ImeProxy.ets / Picker.ets）
  │  XComponent({type:'surface', libraryname:'matia_ohos'})
  │  NAPI
  ▼
libmatia_ohos.so（aarch64-unknown-linux-ohos，`ohos-rs` 构建）
  │  OH_NativeXComponent_GetXComponentSize() → 宽高
  │  OH_NativeXComponent_GetNativeWindow()   → NativeWindow
  │  eglCreateWindowSurface(nativeWindow)    → EGLSurface
  ▼
eframe-ohos 后端（egui::FullOutput.meshes → GLES）
  ▼
matia-core + matia-presenter（与桌面**同一份代码**）
```

**明确不走**：`winit` 跑在鸿蒙（其 OHOS 后端是社区 PR、无官方维护，PRD §22.2）。

### 3.2 复用边界与必须重写的部分

| 层 | 桌面（eframe/winit） | 鸿蒙（ArkTS + eframe-ohos） | 复用？ |
|---|---|---|---|
| `matia-core`（排版/导出/文档） | 同一份 | 同一份 | ✅ **100% 复用**（A1 铁律） |
| `matia-presenter`（命令/撤销/patch） | 同一份 | 同一份 | ✅ 100% |
| egui 面板与画布代码 | 写一次 | 同一份 | ✅ 复用（前提：桌面 GUI 先落地，见 §2） |
| 窗口/表面创建 | winit | ArkTS XComponent + EGL | ❌ **必须重写** |
| 生命周期（前后台/低内存） | winit 事件 | `EntryAbility` 回调 | ❌ 必须重写 |
| 输入事件 | winit 事件 | `TouchEvent/MouseEvent/KeyEvent/AxisEvent` → `egui::RawInput` | ❌ 必须重写（映射表见 PRD 附录 F.3） |
| 中文输入法 | 系统 IME（winit IME） | **不可见 `TextInput` 代理**（PRD F.4） | ❌ 必须重写（最高风险） |
| 文件/剪贴板/分享/打印 | rfd / muda / NSPrintOperation | `DocumentViewPicker`/`pasteboard`/`share`/`print` | ❌ 必须重写（PRD F.6） |
| 文件关联 | `Info.plist` / 注册表 | `module.json5` 声明 | ❌ 必须重写 |
| 构建 | `cargo build` | DevEco + `oh-package.json5` + `build-profile.json5` | ❌ 必须重写 |

**边界铁律（可机检）**：壳层不得出现文档/布局逻辑（ADR-0006）。
判据：`grep -rn 'matia_core::\|layout(\|LayoutResult\|Tree' shells/ohos/entry/src/main/ets` → **0 命中**；
壳只允许出现 `nativeBridge.*` 调用与命令 ID。

### 3.3 判据与降级线

| 门槛 | 判据 | 现在 |
|---|---|---|
| SDK 就绪 | `bash tools/fetch-ohos-sdk.sh <SDK_URL>` exit 0（**参数是 SDK 下载地址，不是占位符**） | 未跑 |
| 交叉编译 | `cargo build -p matia-ffi --target aarch64-unknown-linux-ohos` exit 0 | 未跑（Rust Tier 3） |
| 第一帧 | XComponent 出第一帧 ≤ M3 第 3 个月 | 0 行（R03） |
| IME | 连续输入 100 汉字无丢键；候选窗偏移 ≤20 vp；组合态移动光标不崩（PRD F.4） | 未测（spike 排在 M1 末 2 周） |
| 一致性 | 与桌面比三层：布局逐字节 / PDF 坐标 ≤0.01pt / 像素两条判据（几何 ≤1px + 视觉 ≤0.05%，ADR-0020） | 无装置 |

**降级线（老板决策 D-06）**：M3 第 3 个月无第一帧 → 鸿蒙降为"只读 + 导出"。
**§3.2 的复用边界不变**：降级只砍编辑交互，不砍 core/presenter 复用。

---

## 4. 性能与体积的整改计划

### 4.1 两条数字的根因（都在本机复算过）

先纠正一个口径问题：**"118 ms/页"与"2.4 MB/页"是同一根因的两面，且都不在排版算法里。**

复算片段（对 `matia typeset` 12 页产物）：

```bash
python3 - <<'PY'
import re
d = open('/tmp/perf2/big2.pdf','rb').read()
streams = re.findall(rb'/Length\s+(\d+)', d)
print('文件', len(d), '内容流合计', sum(int(x) for x in streams[:12]), 'FlateDecode', d.count(b'/FlateDecode'))
m = re.search(rb'\n15 0 obj\s*<<(.*?)>>\s*stream\r?\n', d, re.S)
start = m.end(); n = int(re.search(rb'/Length\s+(\d+)', m.group(1)).group(1)); s = d[start:start+n]
i = s.find(b' m ')
print('单页流', len(s), '文本层', i, '轮廓路径', len(s)-i, '路径操作', s.count(b' m ')+s.count(b' l ')+s.count(b' c '))

# 字体：Type3 的字形程序有多大（证明"字体只是文本层外壳"）
e = open('out/sample/lesson.pdf','rb').read()
objs = {int(k): v for k, v in re.findall(rb'\n(\d+) 0 obj(.*?)endobj', e, re.S)}
font = re.search(rb'\n5 0 obj(.*?)endobj', e, re.S).group(1)
refs = [int(x) for x in re.findall(rb'/c[0-9A-F]{2}\s+(\d+) 0 R', font)]
print('字形程序', len(refs), '合计字节', sum(len(objs[r]) for r in refs if r in objs), '首个程序原文', objs[refs[0]][:40])
PY
```

实测输出（S0-11/S0-12/S0-13/S0-14）：

| 观察 | 数值 | 含义 |
|---|---|---|
| 内容流占文件 | 9,170,252 / 9,186,554 = **99.8%** | 体积就是内容流 |
| 单页流 文本层 vs 轮廓 | 7,139 B（0.9%） vs **747,197 B（99.1%）** | 每个字形画了**两遍**：不可见文本层 + 可见矢量轮廓 |
| 单页 671 字形 | **1,124 B/字形**、24,783 条路径操作（≈37 点/字形） | 坐标按十进制全精度打印，且**每个字形实例各写一份** |
| `/FlateDecode` | **0 处** | 完全没有压缩 |

**五条根因**：

1. **字形轮廓逐实例内联重写**（不是"字体嵌入"问题，是**没走字体**）：可见字形用路径直接画，而不是引用字形程序 → 同一个"的"出现 50 次就写 50 份轮廓。
2. **零压缩**：内容流/CharProcs/ToUnicode 全是明文 ASCII。
3. **字体不子集，而且根本没被用来画字**：`pdffonts` = `Type 3, emb=yes, sub=no`（S0-14）；Type 3 的 133 个字形程序每个只有 `1000 0 d0`（10 字节，空字形）→ 这份 PDF 里**没有任何真实字形数据**，可见的字全是内联路径。所以"字体子集"在这里不是优化，是**第一次真正把字体写进 PDF**。
4. **无增量重排**：`supports_incremental_relayout()==false`（facade 默认值），改一个字 = 全书 `layout_flow` → 16 ms 的增量预算（S0-25）永远不可能达标。
5. **测量口径未固定**（所以"118 ms/页"复现不出来）：`matia bench` 只测排版 → 报 **0 ms/页**（S0-9，合成语料 637 字形/页，稀疏）；`typeset` 含三次导出 → **34–52 ms/页**（S0-8）；文档值 118 ms/页（S0-23）是另一份更密语料（1,564 字形/页）+ 当时机器状态。**三个数字三个口径，谁也无法比较。**

> 诚实结论：**118 ms/页 在本机不能按原样复现**（S0-8 的同口径是 34–52 ms/页）。
> 但这不是好消息——它说明"性能预算"这道门测的是稀疏语料的排版，**导出代价完全没进门**。
> §4.4 就是把这件事变成门的任务。

### 4.2 修法与验收（五步，每步带可断言结果）

| 步 | 修什么 | 改哪个文件 | 验收命令 → 断言 | 工作量 |
|---|---|---|---|---|
| **P-0** | 前置：`scripts/sample.sh` 的字形计数在流压缩后**必须**有 `mutool` 或 `qpdf` 才能解压（脚本已强制：缺则 exit 2，不猜数字） | `scripts/sample.sh`（只加前置检查说明）＋CI 镜像 | `command -v mutool \|\| command -v qpdf` → 至少一个存在；否则 `bash scripts/sample.sh` **exit 2**（不是假绿） | 0.5 人日 |
| **P-1** | 内容流 **zlib 压缩**（`/Filter /FlateDecode`），包括内容流、`/CharProcs`、`/ToUnicode` | `crates/matia-core/src/render/pdf.rs` | `python3 -c "…count(b'/FlateDecode')"` ≥ 页数；`stat -f%z` 单页 ≤ 250,000 B（先要一半）；`pdftotext` 仍能读中文 | 3 人日 |
| **P-2** | **字形走字体、不逐实例内联**：TrueType/CFF 子集（`/FontFile2` 或 `/FontFile3`）+ `/Type0`/`CIDFontType2` + 单一 `/ToUnicode`；`/Subtype /Type3` 归零 | `render/pdf.rs` · `font/mod.rs` · `outline.rs` | `pdffonts` 三列 `yes yes yes`；`grep -c '/Subtype /Type3'` = **0**；`stat -f%z` 单页 ≤ **120,000 B** | 25 人日（work-split B-08 原估） |
| **P-3** | 印刷级：`/TrimBox`/`/BleedBox` + `/Outlines` + 元数据 | `render/pdf.rs` | `grep -c '/TrimBox'` ≥1；`grep -c '/Outlines'` ≥1；`matia build` 出的 PDF 书签数 == Heading 数（TD-19 判据） | 5 人日 |
| **P-4** | **增量重排**（按块）：`dirty` 块标记 + 只重排受影响页 | `crates/matia-core/src/layout.rs` · 新 `layout/dirty.rs` | 新测试 `test_incremental_relayout_one_block`：改一段 → 未变页的 `LayoutResult` 逐字节相同；改一字重排 ≤ **16 ms**（`budget::INCREMENTAL_RELAYOUT`） | 8 人日（**需先补规格 S-04**） |
| **P-5** | **口径固定 + 双门禁**：G8 同时报"排版-only"与"含导出"两个数；语料字形密度 ≥1,500 字/页 | `crates/matia-cli/src/cmd/bench.rs`（新文件）· `tools/gate-g6-typeset.sh`（`main.rs` 的 2 行 dispatch 由 integrator 加） | `matia bench --size 100` 输出两行：`page-layout` 与 `export-pdf`；G6 报 `PDF 字节数` 与 `单页字节数`；单页 >120,000 B → **红** | 2 人日 |

**合计**：0.5 + 3 + 25 + 5 + 8 + 2 = **43.5 人日**（≈1.9 人月）。
**交叉核对**：architecture-review §六 给 S1 阻塞项（字体子集 + 文本层）估 **1.2 + 1.0 人月 = 111 天**；
work-split B-08 估 25 人日。两者口径不同（是否含验收/回归/基线重 bless）。**排期取大值 111 天**。

### 4.3 验收数字（一张表，全部可机检）

| 指标 | 现状 | 目标 | 判据 |
|---|---|---|---|
| 单页 PDF | 322,265 B（S0-6） / 1.56 MB（G6 语料，S0-10） | **≤120,000 B** | `stat -f%z` + `pdfinfo` |
| 100 页 PDF | ≈ 67–240 MB（两份文档推算） | **≤12 MB**（100×120 KB） | 同上 ×页数 |
| `/FlateDecode` | 0（S0-12） | ≥ 页数 | `python3 -c …` |
| `/Subtype /Type3` | ≥1 | **0** | `grep -c` |
| `pdffonts` | `Type 3, emb=yes, sub=no` | `yes yes yes` | `pdffonts \| tail -n +3 \| awk '{print $4,$5,$6}'` |
| 排版（布局-only） | 0 ms/页（稀疏语料，S0-9） | ≤30 ms/页，**语料 ≥1500 字形/页** | `matia bench` + 语料断言 |
| 100 页排版 | 推算 28 ms（S0-9 外推，稀疏） | ≤3.0 s | `budget::B1_100P_TOTAL` |
| 导出 100 页 | ≈3.4 s（S0-8 线性外推：12 页 0.41 s，含三份导出） | ≤10 s | `budget::EXPORT_PDF` |
| 改一字重排 | 全量（无增量） | ≤16 ms | `budget::INCREMENTAL_RELAYOUT` |

### 4.4 已知风险（写进任务卡，别让人踩）

1. **P-1 会让 `scripts/sample.sh` 的字形计数路径改变**：脚本用 `mutool clean -d` / `qpdf --qdf` 解压后再数 `<XX>`（缺工具则**明确失败**，不猜数字）。所以 P-0 必须排在 P-1 前，否则 `make sample` 变红而没人知道是门的问题还是代码的问题。
2. **P-2 会打翻所有基线**：字形度量不变但 PDF 体积/字体对象全变 → G7 基线、`sha256` 字节比对全部失效（work-split R-09）。P-2 单独成批，`tools/bless-baseline.sh` 必须人工跑一次。
3. **P-4 依赖 M4 两 pass**：`M4 第一步已落（commit f369d0e）`，但 `Block.height`/`Page.notes/columns` 之外还是单 pass；无规格的"增量"只能做出伪增量（facade.rs 第 30 行明写）。
4. **不许改阈值**：`budget.rs` 的 30 ms / 3 s / 16 ms 来自 PRD §23.1，改阈值需 ADR-0012（AGENTS.md 硬禁令）。

---

## 5. 排期三选一（缺 13.4 个月）

### 5.1 事实（全部有出处，不重算）

| 事实 | 值 | 来源 |
|---|---|---|
| M1 全套 | 22.7 人月 / 788 天 / **26.3 个月** | architecture-review §六 |
| M1 计划 | 385 天（architecture-review §六原话；PRD §26.2 把 M1 窗口写作"月 1–14"，两处差一个月，排期以评审数字为准） | 同上 |
| 缺口 | **403 天 = 13.4 个月** | 同上 |
| S1–S5 全完成 | 15.9 人月 / 529 天 / 17.6 个月 → 2028-06，吃掉 24 个月资金的 **73%** | 同上 |
| 全部做完 | ≈140 人月 → **84.9 个月** | PRD §26.1 + architecture-review §六 |
| 24 个月裁剪版 | 约 45 人月 → 约 **28 个月**（仍超 4 个月） | PRD §26.3 |
| 最早能发现问题 | **2027-08**（shaping 必须 100% 完成，实际 0 行 GSUB/GPOS） | architecture-review §六 |

### 5.2 三条路：代价与后果

#### 路 1：砍范围

砍什么（按"砍了最不痛"排序，数字来自 PRD §26.1 与 architecture-review §六）：

| 砍 | 省 | 后果 |
|---|---|---|
| 表格 + 数据导出（S4） | 5.6 人月（190 天） | M1 第 2 项验收（跨页表+表头重复）当场作废；教研员验收动作没了 |
| `.mdeck` 演示包 + 演讲者视图（S3） | 34 人日 ≈ 1.7 人月（B-10 12 + B-11 10 + B-12 12） | 讲课场景丢失（P3 教师是主要付费方之一） |
| 七格式砍到三格式（PDF/SVG/HTML） | ≈17 人月（导出总量 21 → 4） | 出版社交付链（docx）断掉，P1 采购理由变弱 |
| 题库语义 | 1.5 人月（PRD §26.1） | 教辅线与普通文档没有区别（核心差异化消失） |
| 双栏 | 2 人月 | 16 开教辅排不了 |

**可砍量怎么算**：按评审口径（**1 人月 ≈ 1 个日历月，单人**；`22.7 人月 / 26.3 个月` 与 `15.9 人月 / 17.6 个月` 都印证这个比例），
上表全砍 ≈ **27.8 人月**，远多于 13.4 个月的缺口。**补缺口只需砍 ≈13.4 人月**，例如
`S4(5.6) + S3(1.7) + 题库(1.5) + 双栏(2) + 部分导出(2.6)`——够用，但 M1 只剩"能排中文段落的 PDF 引擎"。
**代价的形状**：护城河从"题库+双栏+七格式"缩到"排版质量"。**这一栏的每个数字都可被老板直接加总。**

#### 路 2：延期

- 需要 **+13.4 个月**（M1 从 2027-12 推到 **2029-02** 前后），S1–S5 到 2028-06 不变。
- 代价：24 个月资金跑完之后还要 **约 4 个季度**；软著（第 6 个月启动，周期 1–3 个月）、鸿蒙上架、竞品窗口全部顺移。
- 后果：PRD §2.3 失败判定里"M1 延期 > 6 个月即视为失败、必须改路线"——**延期 13.4 个月已经越过这条线**，所以"纯延期"在 PRD 自己的规则下不成立，只能"延期 + 砍范围"组合。

#### 路 3：加人

- 现实并行上限（work-split §2 实测）：每批 5 个 worker，其中 **≤3 个能同时跑 cargo**（`target/` 排他锁）；
  单写者文件一次只能一个人（`layout.rs` / `main.rs` / `docs/verify/*` + 清单锁）。
- 保守推算（**推算，非实测**）：把人从 1 加到 3，墙钟 ≈ 26.3 → 18–20 个月（受 `layout.rs` 与 `page/mod.rs` 两条链限制，不可能线性 1/3）。
- 代价：每个 worker 一个独立 `CARGO_TARGET_DIR` ≈ **3.1 GB**（work-split 实测 w1 809M/w2 875M/w4 237M/w5 809M/w6 353M）；需要 integrator 跑 `make gates` 并把"绿"绑 commit（AGENTS.md R4）；第 4 人起边际递减。
- 后果：能压到 20 个月左右，**仍然超 24 个月资金线 4 个月**（与 PRD §26.3 的结论一致）。

### 5.3 决策所需的最少信息（6 条，缺一条就无法选）

1. **资金跑道**：现在还能烧几个月？可追加额度上限是多少？
2. **最晚上市 / 首个付费客户时间**（决定能不能走"路 2"）。
3. **是否接受 M1 交付物 = 命令行 + 100 页 PDF（无界面）**（决定 D-03，也决定缺口是 13.4 还是 20+ 个月）。
4. **是否接受把表格 + 题库推到 M2**（决定"路 1"能砍多少）。
5. **可用人力**：能否再加 2 个全职？其中是否含一个 integrator（专职跑门禁与合入）？
6. **shaping 熔断线是否允许触发**（D-05）——它单独就能省 6–10 个月，但违反铁律 2。

**不给建议，给判断式**：
- 若 ①<14 个月 且 ③否 → 只能走"路 1 + 路 3"组合（砍表格+题库，加 2 人）。
- 若 ①≥20 个月 且 ②允许 2029 → "路 2"可行，但必须先改 PRD §2.3 的失败判定（延期 >6 个月即失败）。
- 若 ⑥可触发 → 缺口降到 4–7 个月，三条路都好谈（**这是杠杆最大的一条**，但代价是推翻 ADR-0001/0002）。

### 5.4 任一选项下都必须先做的三件事（与排期无关）

1. **PDF 体积修好**（§4 P-1/P-2）：不修则**没有任何正式用户能用**（240 MB 邮件发不出、印刷厂不收、手机打不开）。
2. **GUI 有主**（§2）：0 行 GUI 时，"产品"这个词不成立；v0（只读+导出）就能演示。
3. **测量口径固定**（§4 P-5）：否则"118 ms"和"0 ms"同时存在，任何优化都无法证明有效。

---

### 5.5 2026-12-12 转向的排期增量（**待决策**，不是已批准）

> 状态：**待决策**。本节只提供数字与口径，不给结论——D-02（13.4 个月缺口）本来就还没定，
> 转向让缺口变大还是变小，取决于"净增"怎么算（见下方的扣减项）。

**新增工作量（原始人日，来自 §6.3 的任务卡）**：

| 组 | 任务 | 人日 |
|---|---|---|
| HarfBuzz 接入（ADR-0018） | T-20 5 · T-21 4 · T-22 6 · T-23 12 · T-24 6 · T-25 5 | **38** |
| 插件引擎（ADR-0019，第一阶段） | T-30 20 · T-31 5 · T-32 5 · T-33 8 · T-34 8 | **46** |
| 解锁后的新能力（可推迟） | T-40 竖排 25 · T-41 bidi 10 | **35** |
| **合计** | | **119 人日 ≈ 5.4 人月**（22 工作日/月） |

**按 PRD 自己的系数放大**（`docs/dev/architecture-review-2026-12.md` §六的口径：算法 1.1× / 非算法 2.5× / 40% 返工）：

- HarfBuzz 接入偏算法：`38 × 1.1 × 1.4 ≈ 59` 人日
- 插件引擎整块是新基础设施（偏非算法）：`46 × 2.5 × 1.4 ≈ 161` 人日
- 竖排 + bidi：`35 × 1.1 × 1.4 ≈ 54` 人日
- **放大后 ≈ 274 人日 ≈ 12.5 人月**

**必须扣掉的**（否则这个数字是虚的）：PRD §26.1 里原本给"自研 shaping"的人月预算。
熔断的语义是**换实现路径**，不是**新增能力**——原预算在本轮没有逐项核对，所以这里**只列口径、不下结论**：

```
净增 = 274 人日 − （PRD §26.1 中 shaping 相关条目的人日）
```

**三条结论（可以现在就说的）**：

1. **关键路径变了**：原来"shaping 必须 100% 完成"是 2027-08 的最早问题暴露点（`architecture-review` §六）；
   转向后 **shaping 不再是关键路径**，新的关键路径是 **M4 两 pass（54 天）→ 表格（5.6 人月）**。
2. **插件引擎是净新增**（没有对应的旧预算可扣），**46 人日（放大后 161）里没有一分钱是"本来就要花的"**。
3. **P1（`Node` 没有 props）成了三重前置**：竖排、插件核心场景、块级样式，全卡它一处（§6.4 S-08）。

## 6. 后续 agent 的派遣依据

### 6.1 可完全并行（无文件冲突）

| 任务组 | 独占路径 | 说明 |
|---|---|---|
| **G-1 桌面壳 v0/v1** | `shells/desktop-egui/`（新目录） | 只读壳 2–3 周；编辑闭环再加 2 周。**不碰 core** |
| **G-2 PDF 体积（P-1/P-2/P-3）** | `crates/matia-core/src/render/pdf.rs` · `font/mod.rs` · `outline.rs` | 与 G-1 零交集（G-1 只读 core 的公开面） |
| **G-3 鸿蒙壳** | `shells/ohos/`（新目录） | 纯新目录；但**必须等 ABI 冻结（A-06）** |
| **G-4 门禁/负控制** | `tools/`（各脚本 + `tools/fixtures/`） | 每条门配一条负控制（A-15 的三条缺口：R1/R2/清单锁） |
| **G-5 语料/基准** | `bench/` · `crates/matia-cli/src/cmd/bench.rs`（新文件；`main.rs` 的 2 行 dispatch 由 integrator 加） | 与 G-4 有 `tools/gate-g6-typeset.sh` 交集 → 与 G-4 串行，不与别的组冲突 |
| **G-6 i18n 文案** | `crates/matia-i18n/` | 主体已通（256×5）；只剩真实命令标题（依赖 S-01） |

### 6.2 必须串行（串行链，不能并行）

| 链 | 顺序 | 为什么 |
|---|---|---|
| **L-1 排版内核** | `layout.rs`：A-13（三字段）→ B-01（pass1）→ B-02（pass2）→ B-17（五预设） | 单写者文件（`docs/dev/module-ownership.md` C1）；同时改=语义冲突且测试不报 |
| **L-2 分页** | `page/mod.rs`：B-03 → B-04 → B-05 → B-06 → B-07 | 同一文件 + 语义递进（装箱→孤寡→分栏→浮动体→表格） |
| **L-3 PDF** | P-0 → P-1 → **P-2** → P-3 →（P-4 独立） | 同一文件 `pdf.rs`；P-2 会打翻基线（§4.4 风险 2） |
| **L-4 CLI 入口** | 每加一个子命令：`crates/matia-cli/src/cmd/<name>.rs` + 2 行 dispatch | `main.rs` 是单写者；由 integrator 串行合（work-split R-05，冲突面 ≤3 行） |
| **L-5 不变量清单** | 批次末 `bash tools/check-verify-manifest.sh --bless` | `docs/verify/*` + `tools/verify-manifest.lock` 是全局锁（work-split R-07） |
| **L-6 壳** | A-06（ABI 冻结）→ B-18/B-19/B-20 | `matia_*` 签名一变三端全破（work-split R-11） |
| **L-7 GUI** | S-01（命令真实 id）→ R1 工具栏 → R3 画布（mesh）→ S-02（hit_test）→ 编辑闭环 | 工具栏要真实标题；画布要 mesh；编辑要先有命中测试 |

### 6.3 任务卡（每条 = 文件 + 命令 + 可断言结果）

**规则**：完成 = 命令 exit 0 **且**输出里有指定断言；"我跑通了"不算完成（AGENTS.md R4：绿必须绑 commit）。

> **★本次新增任务卡（T-20…T-41）的状态：全部「待做」**。
> 2026-12-12 这一轮是**文档重写，代码一行没改**：`grep -rn 'harfbuzz' crates/` = 0、`ls crates/matia-plugin` 不存在、
> `ls crates/matia-core/src/shape` 不存在。所以本表里凡是 T-20 及以后的条目，**不许**在任何汇报里写成"已完成"。
> T-00…T-12 的状态以 `docs/dev/work-split.md` 的台账为准（那份按 commit 记账）。

| # | 任务 | 独占文件 | 完成判据（命令 → 断言） | 依赖 | 估时 |
|---|---|---|---|---|---|
| **T-00** | 前置：`mutool`/`qpdf` 可用性进 `sample.sh` 前置检查与 CI 镜像 | `scripts/sample.sh` · `.github/workflows/` | `bash scripts/sample.sh; echo $?` → 0；把 `mutool`/`qpdf` 从 PATH 移除后 → **exit 2**（负控制：缺工具必须明确失败） | 无 | 0.5 |
| **T-01** | PDF 内容流压缩 | `crates/matia-core/src/render/pdf.rs` | `bash scripts/sample.sh` 后：`python3 -c "…count(b'/FlateDecode')"` ≥ 页数；`stat -f%z out/sample/lesson.pdf` ≤ 250000；`pdftotext … \| grep -c '[一-龥]'` > 0 | T-00 | 3 |
| **T-02** | 字体子集 + 字形走字体 | 同上 + `font/mod.rs` · `outline.rs` | `pdffonts out/sample/lesson.pdf \| tail -n +3 \| awk '{print $4,$5,$6}'` → `yes yes yes`；`grep -a -c '/Subtype /Type3' out/sample/lesson.pdf` = 0；单页 ≤120000 B | T-01 | 25 |
| **T-03** | 印刷级（TrimBox/Outlines/元数据） | `render/pdf.rs` | `grep -c '/TrimBox' out/sample/lesson.pdf` ≥1；`grep -c '/Outlines'` ≥1；且 `! grep -q test_pdf_outlines_count_matches_headings tools/known-missing.txt`（台账 TD-19 必须删行——xfail-strict 会强制这一条，否则 `bash tools/check-known-missing.sh` 红） | T-02 | 5 |
| **T-04** | 桌面壳 v0：打开→渲染→导出（只读） | `shells/desktop-egui/`（新） | `cargo build -p shell-desktop-egui` exit 0；`cargo test -p shell-desktop-egui` 绿；人工：打开 `bench/a10-minimal/book.mta` 看到 2 页；导出 PDF 与 `matia build` 产物 `shasum -a 256` **相同** | A-06 可不等（桌面直连 crate） | 10–15 |
| **T-05** | `hit_test` + 编辑闭环（⌨→Patch→重排） | `shells/desktop-egui/` · `crates/matia-presenter/src/`（新 `doc.rs`） | `cargo test -p shell-desktop-egui test_hit_test_roundtrip`：点第 2 行第 3 字 → 返回同一 `(BlockId,line,glyph)`；`test_edit_keystroke_produces_patch`：插一个字符 → `UndoStack::human_len()` +1 → undo 后 `Tree` 与改前**逐字段相等** | T-04 + S-02 | 10 |
| **T-06** | 命令表真实 id + 中文标题（230 条） | `crates/matia-presenter/src/commands.rs` · `crates/matia-i18n/` | `grep -c 'cmd[0-9][0-9]' crates/matia-presenter/src/commands.rs` = 0；`cargo test -p matia-presenter` 绿；`cargo test -p matia-i18n test_i18n_covers_all_command_title_keys` 绿；`cargo test -p matia-i18n test_i18n_key_sets_equal` 绿 | S-01 | 6 |
| **T-07** | ABI 冻结（A-06）：`matia_undo/redo/save/load` + 帧协议真实化 | `crates/matia-ffi/src/lib.rs` | `cargo test -p matia-ffi test_ffi_undo_roundtrip` 绿；`grep -c 'pub unsafe extern "C" fn matia_' crates/matia-ffi/src/lib.rs` ≥ 11；`cargo test -p matia-ffi` 绿 | 无（`undo.rs` 只读） | 4 |
| **T-08** | 鸿蒙壳（XComponent/EGL/IME） | `shells/ohos/`（新） | `cargo build -p matia-ffi --target aarch64-unknown-linux-ohos` exit 0（SDK 就绪后）；`grep -rn 'LayoutResult\|matia_core::' shells/ohos/entry/src/main/ets` = **0 命中**（A1 铁律） | L-6（T-07） | 25 |
| **T-09** | 增量重排（按块） | `crates/matia-core/src/layout.rs` · 新 `layout/dirty.rs` | `cargo test -p matia-core test_incremental_relayout_one_block`：改一段 → 未变页 `LayoutResult` 逐字节相同；`matia bench` 改一字 ≤16 ms | S-04 + M4 pass | 8 |
| **T-10** | 测量口径 + 双门禁（P-5） | `crates/matia-cli/src/cmd/bench.rs`（新文件） · `tools/gate-g6-typeset.sh` | `matia bench --size 100 --rounds 5` 输出含 `page-layout` 与 `export-pdf` 两行；G6 输出含 `单页字节数`；把它设成 120001 → 门**必须红**（负控制） | 无 | 2 |
| **T-11** | 视觉基线首跑（A-11） | `baselines/`（人工 bless） | `bash tools/check-baseline.sh` → `G7 通过`（现在 `SKIP: 尚无基线清单`） | T-02（PDF 稳定后） | 1+人工 |
| **T-12** | 门禁负控制补齐（A-15）：R1/R2/清单锁 | `tools/check-code-rules.py` · `tools/fixtures/` · `Makefile` | 三个夹具各「改前红 / 改后绿」；`make gates; echo $?` = 0；**并证明注入违规后 exit≠0** | 无 | 3 |
| **T-20** | **HarfBuzz 依赖与禁令切换**（ADR-0018 前置） | `matia-core` 的依赖表 · `deny.toml` · 鸿蒙构建脚本 | `cargo tree -p matia-core \| grep -c harfbuzz` ≥1；`cargo deny check bans` exit 0；`bash tools/check-code-rules.sh` 仍 exit 0；鸿蒙 aarch64 目标能链上（`cargo build -p matia-ffi --target aarch64-unknown-linux-ohos`）。**负控制**：把 `harfbuzz-rs` 写回 `deny.toml` 的 bans → `cargo deny check` 必须红 | 无 | 5 |
| **T-21** | **26.6 定点换算 + `shape/` 纳入 R1 扫描** | 新 `crates/matia-core/src/shape/mod.rs` · `tools/check-code-rules.py`（扫描目录表） | 换算函数存在且**整数实现**：`grep -n 'f32\|f64' crates/matia-core/src/shape/` = 0（纳入 R1 后由门禁强制）；性质测试抽样 1e5 个 `i32`，误差 ≤ 0.5 milli；往返误差 ≤ 1 milli。**负控制**：往 `shape/` 塞一行 `let x = 1.0f64;` → `bash tools/check-code-rules.sh` 必须红 | T-20 | 4 |
| **T-22** | **advance 与位置分离**（`Token.x_off/y_off` + `place_line`） | `line/mod.rs`（`Token`）· `layout/build.rs`（`place_line`、两端对齐） | `Token` 加两字段后 `test_line_tokenize_items_boxes_match_tokens_and_kinsoku` **仍绿**；新增断言"字形 x = `pen_x + x_off`，行宽只由 `adv` 决定"；`test_layout_justify_fills_measure` 仍绿；**中文回归门**：`bash scripts/sample.sh` 产出的 PDF 内容流 `sha256` 与 T-22 落地前**相同**（无 kern 影响的语料） | T-21 | 6 |
| **T-23** | **簇化 tokenizer**（禁则按簇 + `BreakToLine` 行号空间 + ToUnicode） | `line/mod.rs`（`tokenize_items_shaped`）· `layout/build.rs`（`BreakToLine`）· `render/pdf_text.rs` | 含 `fi/ffi` 的段在 8 档行宽下**断点不落在连字内部**；`test_line_kinsoku_not_at_line_start` 仍绿；行数守恒不变量（spec §6.4 I1）仍成立；`pdftotext` 取回文本与源文本**逐字符相同** | T-22 | 12 |
| **T-24** | **shaping 缓存**（键 + 失效 + 命中率） | 新 `shape/cache.rs` · `layout` 增量重排接线 | 200 段语料二次排版命中率 **>95%**；同输入两次 key 逐字节相同；改字号 → 命中率归零但不崩；端到端仍 <30ms/页（spec §4.4 口径） | T-23 | 6 |
| **T-25** | **features 开关 + "不接管排版"红线** | `layout.rs`（`PageSetup.shape_features`）· 新 `shape/features.rs` | 阿拉伯 `PageSetup` 传空 features 时**实际生效仍含** `init/medi/fina/isol/rlig`；不请求 `ss01` 时输出与基线相同；`test_contract_page_setup_fields` 已更新并绿；`grep -n 'fn break_\|fn paginate\|fn justify' crates/matia-core/src/shape/` = 0 | T-23 | 5 |
| **T-30** | **`matia-plugin` 骨架 + `plugin.toml` + 权限 + CPython 嵌入** | 新 `crates/matia-plugin/`（独占） | 能加载一个 `plugin.toml`；未授权 `net` 的插件调 `requests` **必须报 MT-7003**；插件死循环 5s **被杀且宿主继续工作**（ADR-0019 验收 2/3） | 无（与 T-20 并行） | 20 |
| **T-31** | **动态命令表**（内置 230 不动） | `presenter/commands.rs`（内置表**只读**）· 新 `presenter/plugin_cmds.rs` | `test_command_registry_is_platform_independent` **仍绿**（`len()==230`）；插件命令 ID 必须 `plugin.<id>.` 前缀；插件命令**不在** `registry()` 里；i18n 的 5 语言 key 集合不被插件文案污染（`test_i18n_key_sets_equal` 仍绿） | T-30 | 5 |
| **T-32** | **撤销栈加 `PatchSource::Plugin`**（三个坑） | `presenter/undo.rs`（含 `mergeable` 的 `discriminant` 改精确比较） | 两个插件 500ms 内改同一节点 → `undo_plugin("A")` **只**撤 A；`redo` 按来源回原桶（不许把插件 patch 塞进人类栈）；插件事务中途 panic → `Tree` 逐字段相等、`UndoStack` 深度不变 | T-31 | 5 |
| **T-33** | **文档 API 端口 + 排版钩子 + 注解层**；B-1/B-2/B-3 机械化 | `presenter/plugin_api.rs`（新）· `layout` 的 `LayoutHooks` · `tools/check-code-rules.py`（新静态规则） | 插件只能拿到 `DocumentApi`/`NodeView`；钩子返注解后 `LayoutResult` 的 `(page,block,line,gid,x,y)` 序列**逐字节相同**；三形态导出字节与无插件时相同；静态规则负控制：在 `matia-plugin` 加一个 `pub fn f(t: &Tree)` → 门禁**必须红** | T-30、T-32 | 8 |
| **T-34** | **示例插件 ×3 + 错误码 + 5 语言 + 文档** | `plugins/` 示例目录 · `error.rs` · `i18n` 五个语言文件 | 3 个示例插件各有测试（题目编号 / 参考文献 GB/T 7714 / Excel 导入）；`MT-7001…7006` 的 `category_key` 为 `error.cat.plugin`；`test_i18n_key_sets_equal` 绿；`cargo test -p matia-plugin` 绿 | T-33 | 8 |
| **T-40** | **竖排坐标轴模型**（C-15） | `layout.rs` · `page/mod.rs` · `layout::page_point` | 竖排段落 x 固定、y 递增；`（`→`︵`；行高按 `vmtx`；**前置**：props 通道（S-08）已通 | T-25、S-08 | 25（XL） |
| **T-41** | **段落级 bidi（UAX#9）** | `font/mod.rs` 的 run 切分 · `layout` 的遍历顺序 | 阿拉伯/希伯来混排段的视觉 run 顺序与 `unicode-bidi` 参考实现一致；逻辑顺序 ≠ 视觉顺序时按视觉顺序遍历（改 `layout.rs:292` 的假设） | T-23 | 10 |

**批（按 work-split §2 的并行上限 5 worker / ≤3 cargo）**：

| 批 | 任务 | 说明 |
|---|---|---|
| 1 | T-00 → T-01 → T-02（一条链，一人）· T-04 · T-06 · T-07 · T-12 · T-10 | 6 条独立起点；`pdf.rs` 那条链一人独占 |
| 2 | T-03（接 T-02）· T-05（接 T-04）· T-08（接 T-07）· T-11（接 T-02）· T-09（接 M4） | 4–5 人 |
| 3 | 收口：清单 bless + 基线复核 + `make gates` 绑 commit | integrator |
| **4（转向批，2026-12-12 新增）** | **T-20 → T-21 → T-22 → T-23 → T-24 / T-25**（**一条链，同一人**：全在 `line/` 与 `layout/build.rs`，拆给两人必然一个编不过）· **T-30**（独立 crate，可并行）· T-31 → T-32（接 T-30）· T-33 · T-34 | 转向批**不与批 1/2 抢文件**：`shape/` 与 `matia-plugin/` 是全新目录；但 T-22/T-23 碰 `line/mod.rs`（单写者，见 `docs/dev/module-ownership.md` §3.2）→ **必须等批 1/2 里碰 `line/` 的 worker 释放租约** |
| **5（转向批的后置）** | T-40（竖排，等 S-08 props 通道）· T-41（bidi，接 T-23） | 两条都不阻塞 M1；T-40 卡在 props 通道，**不是卡在 HarfBuzz** |

> **估时口径说明**：work-split 的 B-18 是 **20 人日**（"调 `matia_open/layout` → 显示 `FrameView`"），
> 那条路今天走不通（§2.3 方案 A：`matia_layout` 是空壳、无光栅化器）。
> T-04 按 §2.3 方案 B（mesh）重估为 **10–15 人日**：省掉光栅化器，多出三角化与图集。
> 两个数字不能相加，也不能混用；**排期用 15 人日**。

### 6.4 需先补规格（不可派活，派了必返工）

| # | 想做的事 | 缺什么规格 | 卡住谁 |
|---|---|---|---|
| **S-01** | 命令表 230 条**真实 id 与标题** | PRD §12.3 只有分组与条数 + 例子（`exercise.insert`/`table.insertRow`），**没有逐条清单**；`Command` 也只有 `id`+`title_key`，没有 PRD §12.2 的 `params`/`undo_group`/`can_execute` | T-06、R1 工具栏 |
| **S-02** | `hit_test` 契约 | 缺：坐标口径（页面坐标 vs 排版坐标）、命中优先级（字形/行/块）、块内偏移定义、点击空白区的返回值 | T-05、R3 光标 |
| **S-03** | 编辑区像素一致的**装置** | 判据有（几何 ≤1px + 视觉 ≤0.05%，ADR-0020；dev doc §18.4 第三层），装置没有：哪台机器、什么 DPI、`pdftoppm -gray` 参数、截图如何裁到版心、`tools/pixel-diff.py` 输入格式（PGM）谁产出 | T-04 验收、C-12 一致性 |
| **S-04** | 增量重排的 **dirty 契约** | 缺：哪些编辑标脏哪些块；跨块影响（目录页码、交叉引用、浮动体）如何传播；脏集合的上下界 | T-09 |
| **S-05** | 「翻页延迟 <50 ms」 | **已关闭（D-09）**：两个都测 | 运行时未定（浏览器？egui？），无测量装置（work-split U-02 原文） | S3/.mdeck 验收 |
| **S-06** | 「PDF 与 `.xlsx` 逐格比对 0 差异」 | **已关闭（D-10）**：文字 + 行列数 | PDF 无 tagged structure，`pdftotext -layout` 不是表格提取；"逐格"的坐标/边界口径未定义（work-split U-03 原文） | S4 验收、T-03 之后的表格 |
| **S-07** | 性能语料的**字形密度下限** | `matia bench` 现在合成 100 块 → 7 页 4461 字形（637/页，稀疏）；"页"的定义与密度下限未写 → 30 ms 预算可以永远绿 | T-10、§4 |
| **S-08** | 块级属性的**存储通道** | **已关闭（D-11）**：现在做，`.mta` v3→v4 | `Node` 无 props（S0-21）；`content.json` 的风格属性（字号/行距/缩进/Heading level）没有读入路径（TD-13 原文） | R2 大纲层级、R4 属性面板 |
| **S-09** | 页码标签 / 页眉页脚契约 | **已关闭（D-12）**：章首页不印页眉 | `Section.header_odd/header_even` 在 `docs/mta-spec.md` 无字段定义；章首页是否印页眉未裁决（TD-16） | C-08 印刷级、目录 |
| **S-10** | 跨格式坐标一致性**测试** | 阈值有（0.01pt，`docs/dev/coordinate-contract.md` §2/§3），**测试本身不存在**（`test_xplat_page_point_matches_pdf_svg` 全仓 0 命中）→ C-09 的"三端逐页相同"今天无法证明 | C-09、鸿蒙一致性 |
| **S-11** | **插件 ABI 版本策略**（`api_version`） | ADR-0019 只写"向后兼容规则"，没写：宿主 1.x 怎么对待 `api_version=0` 的插件、hooks 新增/改名怎么报错、`matia` 模块的函数签名变更算不算 ABI 破坏 | T-30、T-34、插件市场 |
| **S-12** | **字体回退链策略**（谁负责缺字） | HarfBuzz 一次只整形**一个字面**；多字面回退（中文用宋体、西文用 Times、emoji 用彩色字体）由谁切 run、切在哪、缺字时是回退还是报 `MT-3003`——**没定**。这条不定，`MT-3003` 的语义就是空的 | T-23、§7-⑩、C-13 |
| **S-13** | **插件权限清单的粒度与授权范围** | ADR-0019 给了 7 个权限名（`doc.read`/`doc.write`/`ui.menu`/`fs.read`/`fs.write`/`net`/`exec`；细化粒度见 `docs/dev/plugin-spec.md`），但没定：`fs.write` 是全盘还是限定目录、授权是每次还是永久、插件升级后权限变多怎么办 | T-30、T-34 |
| **S-14** | **竖排的坐标轴模型** | `page_point` 在竖排下返回什么？`Grid.pitch` 沿 x 还是 y？`Baseline` 变成"竖基线"吗？——三个定义都没有，T-40 无法开工 | T-40、C-15 |
| **S-15** | **插件隔离模型：线程还是进程** | ADR-0019 写"独立线程/进程"，二选一没定。线程 = 造一个死循环就只能靠信号/超时机制杀，Python 的 GIL 还会拖慢宿主；进程 = 每次调用要序列化文档状态（性能与内存翻倍）。**这个决定同时决定 T-30 的成本与 5s 超时的可实现性** | T-30、C-16 验收 2 |

**判据**：上表任一项在规格落地前**不许派活**。理由与 TD-12 的教训同源——
"声明了但没有"比"不声明"更坏（`docs/tech-debt.md` TD-12 的三步硬规则）。
