# 性能与像素测量装置（S-03 / S-07）

> **状态：装置已落地，尚未接入 `make gates`。**
> 门禁接入（把密度断言接进 `matia bench`、把 ms/页 接进预算门）是
> `docs/dev/work-split.md` **T-032 / T-056** 的收口动作。本文件只定义**口径**与
> **工具**：不改阈值、不改 `Makefile`、不改 `crates/matia-core/src/budget.rs`。
>
> 两个缺口与 D-20 裁决的对应关系（`docs/dev/spec-gaps.md`）：

| 缺口 | D-20 裁决 | 装置（本文件） | 负控制 |
|---|---|---|---|
| **S-03** 像素一致的**测量装置** | 本机固定基准 + **100dpi 灰度** + **裁到版心** | `tools/pixel-regress.sh` | `tools/fixtures/pixel-diff-negative.sh`（判据层 6 组）+ 本文件 §4.3 的同图/位移验证 |
| **S-07** 性能语料的**字形密度下限** | 语料 **≥1500 字形/页**；单形态导出 **≤30ms/页**；翻页 **≤50ms** | `bench/perf-corpus/gen.py` + `tools/measure-perf.py` | `tools/fixtures/perf-measure-negative.sh` |

---

## 1. 阈值从哪来（只引用，不改）

| 指标 | 阈值 | 来源 | 本装置的行为 |
|---|---|---|---|
| 语料字形密度 | **≥1500 字形/页** | D-20（`docs/dev/spec-gaps.md` S-07；`docs/dev/work-split.md` T-056 原建议值 → D-20 定值） | **硬门**：低于下限 → `exit 1`，不许判绿 |
| 单形态导出 | **≤30 ms/页** | D-20（spec-gaps S-07 原文"单形态导出 ≤30ms/页"） | 只 `report`/`warn`：**本脚本不阻断**，门禁接入待 T-032/T-056 |
| 排版（layout-only） | ≤30 ms/页 | `budget.rs::PAGE_LAYOUT`（PRD §23.1；`docs/dev/product-boundary.md` §4.3） | 只 `report`/`warn` |
| 翻页 | **≤50 ms** | D-20（spec-gaps S-07；实现口径 D-20 写"egui 内部计时 100 次中位数"） | 无逐页渲染入口 → `render_ms_per_page = null`，只写口径 |
| 100 页 B1 全量排版 | ≤3000 ms | `budget.rs::B1_100P_TOTAL` | 不在本装置（`matia bench` 报，G8 门） |

**D-20 原文**（`Matia-开工决策台账.md` 2026-12-13 第二批 24 条规格裁决）：

> 性能/装置（18–21）：像素测量装置：本机固定 + 100dpi 灰度 + 裁到版心；
> 性能语料 **≥1500 字形/页**、单形态导出 **≤30ms/页**、翻页 **≤50ms**；
> 跨格式坐标测试**直接写**；翻页延迟用 egui 内部计时 100 次中位数。

两条环境纪律（与 `docs/dev/bench-machine.md` 同源）：

1. **绝对阈值不随机器调整**——机器太慢就换机器，不改阈值（改阈值需 ADR-0012）；
2. **数字必须绑定环境**：所有测量输出都带 CPU/内存/rustc/时间戳，换机器/换镜像要重记基线。

---

## 2. 性能语料（S-07）：`bench/perf-corpus/gen.py`

### 2.1 为什么不能再用 `matia bench` 的自带语料

`matia bench` 合成的 100 块语料实测只有 **637 字形/页**（`docs/dev/product-boundary.md`
§4.1 / work-split T-056）。在稀疏语料上 **30 ms/页 可以永远绿**——"页"这个分母不钉死，
预算就是橡皮图章。D-20 因此把语料密度写死：**≥1500 字形/页**。

### 2.2 生成

```bash
# 高密度语料（默认）：20 页 A4 中文讲义，固定种子可复现
python3 bench/perf-corpus/gen.py --out out/perf-corpus --pages 20 --seed 20261213

# 低密度语料（负控制注入用：标题密集、正文极少）
python3 bench/perf-corpus/gen.py --out out/perf-corpus-sparse --pages 20 \
    --seed 20261213 --flavor sparse
```

- 产物：`out/perf-corpus/lesson-20p.txt`（高密度）、`out/perf-corpus-sparse/lesson-20p-sparse.txt`（低密度）。
- **生成物不入库**：`.gitignore` 已有 `/out`；仓库里只提交生成器与说明
  （`bench/perf-corpus/README.md`）。
- 可复现：只用标准库 `random.Random(seed)`，同一 `--seed/--pages/--flavor` 输出逐字节相同。

### 2.3 密度怎么核算（口径钉死）

```
glyphs_per_page = 排版结果的 glyph_count ÷ 排版结果的 pages
                = `matia typeset` 打印的「排版完成：N 页 / M 块 / K 个字形」
```

- **不是**字符数 ÷ 目标页数：页是排版出来的，不是切出来的（`paragraphs_from_text` 没有分页符）；
- `glyphs`/`pages` 由 `tools/measure-perf.py` 实测，并用 `pdfinfo` 独立复核页数（不一致直接判测量失败）；
- 密度 <1500 → **exit 1**（硬门）；耗时只报告。

### 2.4 本机实测（2026-12-13，HEAD `1c7b635`，Apple M2 / 8 核 / 24 GiB）

| 语料 | 页数 | 字形 | 字形/页 | 密度判定 |
|---|---|---|---|---|
| `lesson-20p.txt`（dense，20 页目标） | **20** | **31 680** | **1584.0** | ✅ ≥1500 |
| `lesson-20p-sparse.txt`（负控制） | 20 | 4 571 | 228.6 | ❌ <1500（必须红） |

> 每页目标字符数 `--chars-per-page`（默认 1570）是按当前 HEAD 校准的：A4 210×297mm、
> 25mm 边距、10.5pt 正文、1.5 倍行距、本生成器的段落结构下 ≈1570 字符/页。
> **换排版参数/换引擎后页数会漂移**：先跑 `measure-perf.py` 看实测，再回来调这个值。

---

## 3. 性能装置：`tools/measure-perf.py`

### 3.1 用法

```bash
python3 tools/measure-perf.py --matia target/debug/matia-cli \
    --corpus out/perf-corpus/lesson-20p.txt

# 机器可读 JSON 同时落盘（stdout 仍打印同一份 JSON；人读摘要走 stderr）
python3 tools/measure-perf.py --matia target/debug/matia-cli \
    --corpus out/perf-corpus/lesson-20p.txt --out out/perf/report.json
```

参数：`--matia <cli>`（必填）、`--corpus <txt>`（必填）、`--font <otf>`
（默认仓内 `assets/fonts/SourceHanSerifSC-Regular.otf`）、`--runs N`（默认 3，取中位数）、
`--out <json>`、`--keep`（排障保留临时目录）。

退出码：**0 绿**（密度达标）/ **1 红**（密度不足或测量失败）/ **2 用法或前置条件错误**
（缺 CLI/字体/语料、CLI 无 `typeset`/`build` 子命令）。

### 3.2 输出 JSON 的关键字段

| 字段 | 含义 |
|---|---|
| `pages` / `glyphs` / `glyphs_per_page` | 实测页数/字形数/密度（密度硬门的分母与分子） |
| `density_min_glyphs_per_page` / `density_ok` | D-20 下限 1500；硬门结果 |
| `layout_ms_per_page` + `layout_scope` | 排版耗时口径（**降级口径**，见 §3.3） |
| `export_pdf_ms_per_page` + `export_pdf_scope` | PDF 导出耗时口径（见 §3.3） |
| `render_ms_per_page` + `render_scope` | 逐页渲染耗时（现状 `null`，见 §3.3） |
| `machine` | hostname/OS/CPU/核数/内存/rustc/python |
| `timestamp_utc` | 测量时间（UTC） |
| `corpus.sha256` / `entry.matia_cli_sha256` | 输入与 CLI 的指纹（数字必须可追溯到二进制） |
| `thresholds` / `verdicts` / `exit_code` | 阈值来源、报告结论、退出码 |

### 3.3 三个耗时口径与**降级路径**（必须照实读）

`matia-cli` 现有子命令：`build` / `dump-doc` / `verify` / `bench-check` / `lines` /
`typeset` / `bench` / `gates`。**没有能读任意语料的 layout-only 或 export-only 入口**：

| JSON 字段 | 实测命令 | 真实测量范围（scope） | 是否纯口径 |
|---|---|---|---|
| `layout_ms_per_page` | `matia typeset` 墙钟 ÷ 页数 | 一次排版 **+ PDF/HTML/SVG 三份导出 + 写盘** | ❌ **降级**（`layout_scope` 写 DEGRADED）；纯排版要等 T-032/T-056 的 `matia bench --corpus` |
| `export_pdf_ms_per_page` | `matia build` 墙钟 ÷ 页数 | 解析 + 排版 **+ 仅 PDF 一次导出** | ❌ 仍是"排版+导出"合成口径（CLI 无 export-only 入口） |
| `render_ms_per_page` | 无 | 无逐页渲染入口 | `null`（不拿别的数冒充） |

**为什么不用 `matia bench` 当 layout-only**：它只测**自合成稀疏语料**（≈637 字形/页），
且不接受 `--corpus`——不满足 S-07 密度下限，不能当 S-07 判据。
本脚本另跑一次 `matia bench` 作为 `synthetic_layout_only` **机器相互参照**
（字段里写明"不作 S-07 判据"）。

**可选的 render 替代**（手工，不在脚本里隐式依赖）：`matia-desktop --smoke-test`
会用 CPU 光栅化第 1 页并打印 `layout: N ms（M 页）` 与 R3 画布 ink；那是桌面壳
（需额外编译与 `.mta` 输入）。`render_ms_per_page` 留空是**诚实降级**，不是漏测。

### 3.4 本机实测（2026-12-13，HEAD `1c7b635`，Apple M2 / 8 核 / 24 GiB）

语料 `lesson-20p.txt`：**20 页 / 31 680 字形 / 1584.0 字形/页**（密度 ✅）。

| 口径 | 实测（中位，3 轮） | 参考阈值 | 报告结论 | 是否阻断 |
|---|---|---|---|---|
| `layout_ms_per_page`（typeset，含三份导出） | **25.6 ms/页**（中位 511 ms / 20 页） | 30 ms/页（`budget.rs::PAGE_LAYOUT`） | pass | 否（report-only） |
| `export_pdf_ms_per_page`（build，排版+PDF） | **18.0 ms/页**（中位 360 ms / 20 页） | 30 ms/页（D-20 单形态导出） | pass | 否（report-only） |
| `render_ms_per_page` | `null` | 50 ms/页（D-20 翻页） | 无装置 | — |
| `synthetic_layout_only`（`matia bench` 参照） | 见 JSON（自合成稀疏语料） | — | 仅参照 | 否 |

> **注意口径不可比**：`typeset` 口径含 HTML/SVG 导出与写盘（本语料两份各约 42 MB，
> 见 §6.3），数字偏向"整个交付链"而不是排版本身；`build` 口径更接近单形态导出链。
> 两个数都 **<30 ms/页** 只说明"这条链在本机不慢"，不能当作"排版 ≤30ms/页 已达标"的证据——
> 后者要等 T-032/T-056 的纯口径。

---

## 4. 像素装置：`tools/pixel-regress.sh`（S-03）

### 4.1 固定口径（D-20：本机固定基准 + 100dpi 灰度 + 裁到版心）

| 项 | 值 | 依据/来源 |
|---|---|---|
| 机器 | **本机固定基准**（测量时打印 hostname/OS/CPU/核数/内存） | D-20；`docs/dev/bench-machine.md` |
| DPI | **100**（`pdftoppm -r 100`） | D-20（S-03 缺口原文缺的就是"什么 DPI"） |
| 色彩 | **灰度**（`pdftoppm -gray` → P5 PGM） | D-20；`tools/pixel-diff.py` 的输入格式 |
| 裁剪 | **裁到版心**：A4 210×297mm − 25mm 边距×2 → 版心 160×247mm | `PageSetup::a4_default()`（`crates/matia-core/src/layout.rs`：210×297mm/margin 25mm/正文 10.5pt） |
| 版心像素 | @100dpi：页 827×1170 px；边距 ≈98 px；保留 x∈[98, 827−98)、y∈[98, 1170−98) → **631×974 px** | 按 mm×DPI/25.4 折算（页面向上取整，边距四舍五入），脚本输出里打印实际值 |
| 判据 | 复用 `tools/pixel-diff.py`：几何（墨迹包围盒端点差 ≤1px）+ 视觉（σ=3px 高斯模糊后 \|Δ\|>32/255 占比 ≤0.05%） | **不重写阈值**：ADR-0020 / `docs/dev/visual-baseline.md` |

### 4.2 用法

```bash
bash tools/pixel-regress.sh A.pdf B.pdf                 # 全部页
PIXEL_REGRESS_PAGES=1-3 bash tools/pixel-regress.sh A.pdf B.pdf   # 只比前 3 页
```

退出码：**0 PASS**（所有页两条判据都过）/ **1 FAIL**（有页不过或页数不同）/ **2 前置条件
或用法错误**。缺 `pdftoppm` 一律 exit 2 并打印安装命令（`brew install poppler`）——
不静默跳过，跳过就是假绿。

脚本输出里固定打印：机器信息、DPI、裁剪口径（含实际像素边界）、页数、
`tools/pixel-diff.py` 的逐页明细与 `RESULT: PASS/FAIL`。

### 4.3 验证证据（本机实测，HEAD `1c7b635`，2026-12-13）

| 输入对 | 期望 | 实测 |
|---|---|---|
| 同一 PDF × 自己（20 页） | PASS | ✅ `RESULT: PASS`（20/20 页；几何端点差 0px；视觉超阈 0.000000%） |
| 同一 PDF vs **整页右移 3px** 的副本 | FAIL | ✅ `RESULT: FAIL`（20/20 页几何 Δ=3>1；视觉超阈最高 0.229%>0.05%） |
| 同一 PDF vs 整页右移 1px 的副本 | **PASS（已知边界）** | 几何 Δ=1（容差内）、视觉 0.0005%（容差内）→ PASS。这是 ADR-0020 的**有意容差**，不是本装漏洞（见 §6.4） |

> 位移副本在 `/tmp` 里构造：`mutool clean -d` 解压内容流 → 把所有 `Tm` 的 x 加
> 0.72pt（=1px@100dpi）/ 2.16pt（=3px）→ 写回。**不改仓库里的任何 PDF**。

---

## 5. 负控制

### 5.1 性能装置：`tools/fixtures/perf-measure-negative.sh`

```bash
bash tools/fixtures/perf-measure-negative.sh
```

全部操作在 `mktemp` 临时目录：临时语料用**同一个生成器**（`--flavor sparse`）产出，
注入后要求必红、复原后要求必绿，并断言复原文件 sha256 与注入前**逐字节相同**；
不碰 `out/perf-corpus/` 里的真实生成物（脚本末尾会校验其 sha256 前后一致）。

| 用例 | 注入/输入 | 期望 | 本机实测 |
|---|---|---|---|
| A | 高密度语料（默认 20 页） | exit 0，`density_ok=true` | ✅ exit 0 / 1584.0 字形/页 |
| B | 注入低密度语料（<1500 字形/页） | **exit≠0**（=1），`density_ok=false` | ✅ exit 1 / 228.6 字形/页 |
| C | 逐字节复原后重跑同一命令 | exit 0，sha256 与注入前相同 | ✅ exit 0 / 复原 sha 一致 |
| D | 缺 `--corpus` / 缺 `--matia` / 语料不存在 / 语料空文件 / CLI 路径不存在 / `--runs 0`（6 组） | exit≠0（用法错误 =2） | ✅ 6/6 exit 2 |
| E | 真实语料 sha256 前后对比 | 不变 | ✅ 不变 |

判定：全部符合 → exit 0；任一不符合 → exit 1（工具坏了）。

### 5.2 像素判据层：已有夹具

`tools/pixel-diff.py` 的判据本身已有 6 组常驻负控制（`tools/fixtures/pixel-diff-negative.sh`，
进 `make gates`）：A 同图绿 / B 平移 3px 红 / C 墨色 0→30 绿 / D 行内错位红（视觉）/
E 墨色 0→40 红 / F 细线位移红（几何）。`tools/pixel-regress.sh` **只新增"图从哪来"**
（DPI/灰度/裁剪），判据仍走这套夹具，所以不重复造 6 组；装置层的验证见 §4.3。

---

## 6. 已知局限（写清楚，不假装）

1. **没有纯排版口径**：`matia-cli` 没有能读任意语料的 layout-only 入口，`layout_ms_per_page`
   是 `typeset` 墙钟（含三份导出+写盘）的降级值。**门禁化必须等 T-032/T-056**
   给 `matia bench` 加 `--corpus` + 密度断言 + `export-pdf` 行；本装置不替它做决定。
2. **没有逐页渲染口径**：`render_ms_per_page` 只能留 `null`。手工替代是
   `cargo run -p matia-desktop -- --smoke-test`（会打印 layout ms、光栅化第 1 页），
   但它是桌面壳、需要 `.mta` 输入，本脚本不隐式依赖（否则测性能先要编 egui）。
3. **`typeset` 口径被导出污染**：本语料 HTML/SVG 各约 42 MB、PDF 约 195 KB；
   `typeset` 的墙钟含三份导出与写盘，`build` 口径（单 PDF）更接近渲染链。
   两个数字不能混用（`product-boundary.md` §4.1 已记过"三个数字三个口径"的教训）。
4. **像素判据的容差是故意的**：几何允许 ≤1px、视觉允许 ≤0.05% 面积。整页 1px 位移
   会 PASS（§4.3 实测），这是 ADR-0020 为"抗锯齿/栅格化路径差异"留的量化噪声底；
   要抓亚像素级差异得改判据（需 ADR），不在本装置职责内。
5. **像素装置的机器口径是 PDF 栅格**，不是 egui 编辑区截图：S-03 的目标场景
   （T-04/C-12 的编辑区像素一致）目前只能先比"同一份 PDF 的栅格"；桌面壳截图装置
   随 T-04 壳侧落地再补（本文件不预告未实现能力）。
6. **`pixel-diff.py` 的视觉层是纯 Python 卷积**：真的不一致时会走完整模糊
   （20 页、631×974 版心实测约 1–3 分钟）；PASS 有 fast path（原始最大差 ≤32 跳过模糊）。
   大文档抽页用 `PIXEL_REGRESS_PAGES=1-3`。
7. **本机固定基准不跨机**：本装置的数字只在本机/本镜像内可比；换机器按
   `docs/dev/bench-machine.md` 重记基线。
8. **依赖 poppler**：`pdftoppm`/`pdfinfo` 缺失时 pixel-regress/measure-perf 都**明确报错**
   （exit 2）而不是跳过；安装：`brew install poppler`（macOS）/ `apt install poppler-utils`。
9. **未接入 `make gates`**：本文件与三个脚本都不改 `Makefile`；接入（哪条进 G8/G7、
   负控制怎么挂）由 T-032/T-056 的收口提交负责。

---

## 7. 复跑清单（一条不漏，数字对得上）

```bash
cd <repo worktree>
cargo build -q -p matia-cli

# 1) 生成 20 页高密度语料（2 次运行应逐字节相同）
python3 bench/perf-corpus/gen.py --out out/perf-corpus --pages 20 --seed 20261213

# 2) 性能测量：期望 exit 0，density_ok=true，glyphs_per_page≥1500
python3 tools/measure-perf.py --matia target/debug/matia-cli \
    --corpus out/perf-corpus/lesson-20p.txt

# 3) 负控制：注入低密度必红、复原必绿
bash tools/fixtures/perf-measure-negative.sh

# 4) 像素装置：同图 PASS
bash tools/pixel-regress.sh <同一 PDF> <同一 PDF>

# 5) 像素装置：3px 位移副本 FAIL（副本在 /tmp 构造，见 §4.3）
bash tools/pixel-regress.sh <PDF> <3px 位移副本>
```

本机（Apple M2 / 8 核 / 24 GiB / macOS 26.3 / rustc 1.92.0）在 HEAD `1c7b635` 的期望值：
密度 **1584.0 字形/页**；`typeset` 口径 **≈25.6 ms/页**；`build` 口径 **≈18.0 ms/页**；
同图像素比对 **PASS 20/20**；3px 位移 **FAIL 20/20**。数字随机器变，改机器要重记。
