# Matia v1 可交付性核对报告
> **2026-12-14 定稿说明**：本文件是滚动核对底稿；**最终验收结论以 `docs/v1-final-acceptance.md` 为准**
> （含 9 条标准判定、验收材料实测、限制、3 项未决决策与复现命令）。v1 仍差：3 项决策 + 真机 10 条
> 人工验收 + 发布打包收尾（签名/Apple Event）。


> 生成时间：2026-12-13 14:10 +08:00 · HEAD `075334a`（批次 16 已合并）
> 口径：**只认可复核的证据**（commit / 测试名 / 门禁收据 / 实测数字）。**"已决定" ≠ "已支持"。**
> 结论先行：**v1 尚未可交付**。9 条硬标准中 **7 条达成、2 条部分达成**；剩余缺口集中在
> "图的生产接线 / 页眉页脚 / 插件真实运行时 / 鸿蒙壳"四类，均已在 `worker-requests.md` 与
> `progress/` 报告中登记。

## 0. 一页速读

| 项 | 值 |
|---|---|
| 主干 | `main` = `origin/main`（0/0），工作树 clean |
| 提交数 | **289** |
| 不变量清单 | **379 条，缺失 0** |
| 已实现测试 | **607 个** |
| 已知未实现台账 | **2 条**（TD-16 奇偶页眉、图目录 FigureList） |
| 全门 | **22 步 exit 0**（新增 `perf-gate` 正/负控制） |
| 实测性能 | page-layout **4–5ms/页**、export-pdf **6–7ms/页**、改 1 字"重排+局部重绘" **4ms/0.08ms**（引擎/发布版） |

## 1. 九条硬标准逐项核对

| # | 标准 | 判定 | 证据（commit / 测试 / 收据） |
|---|---|---|---|
| 1 | 能用界面打字、选中、复制粘贴、撤销 | ✅ **达成** | T-E1…T-E7 + 编辑手感 + 剪贴板（`81d…`/`61293b5`/`398965a`/`a13659d`）；desktop 测试 70+；`test_app_ime_commit_roundtrip_headless`、`test_copy_selection_writes_clipboard`、`test_paste_inserts_text_at_caret`；改 1 字增量重排 1ms + 局部重绘 4ms/80µs（`tests/incremental_relayout.rs`、`tests/raster_rule.rs`）。剩：真实窗口 IME 人工手测未做（非代码缺口） |
| 2 | 表格能排（含跨页表头重复） | ✅ **达成（v1 范围）** | T-015（`677dade`）+ 三线表框线（`0fab1d0`）+ GUI 画线（`af56632`）+ span 拒绝（`b1c0ad1`）；`table_split` 10 条、`raster_rule` 4 条；`pdftotext` 验证单元格文本进文本层、续页重印表头。v1 不支持 colspan/rowspan（D-21：明确报错 MT-1005/MT-1002，不静默） |
| 3 | 图与题注不分家 | ✅ **达成**（`f1e38f3`：生产接线完成，含图文档在 CLI/桌面可见） | T-075 渲染通道（`99528fb`：png 解码 + `PageItem::Image` + PDF XObject/SVG/HTML）+ GUI 画图（`6e3386a`）+ T-017 图排版（`c989d07`：`layout_with_resources`、96dpi 定宽、题注在图下 0.5 行、图+题注整组下移、70% 浮动上限 MT-2003、缺资源诊断）。`figure` 6 条 + `image_pipeline` 5 条 + `raster_image` 4 条 + `e2e_figure` 4 条（`.mta resources/**` → `decode_resources` → `layout_with_resources`；`matia build` PDF 含 `/Subtype /Image`、桌面 GUI 可见图）。剩：图目录 FigureList（TD-17）、GUI 不展示资源诊断、多图导出性能（R-37） |
| 4 | 目录 / 编号 / 交叉引用自动生成 | ✅ **达成** | T-019 目录两 pass 不动点（`41fef1e`）+ T-071 编号/CrossRef（`cafa3f7`）+ T-072 默认启用（`80e14a9`）；`toc.rs` 6 条、`numbering.rs` 5 条；台账 TD-18 三条已销。剩：页眉页脚（TD-16）不属于本标准的目录/编号项 |
| 5 | 印刷级 PDF（书签 + 出血 + 字体子集 + 文本层） | ✅ **达成** | T-005 书签/裁切（`7c5fac2`）+ R-07 `/BleedBox` 开关（`6ca25d8`）+ 自研 CFF 子集（`fd45885`）+ T-073 文本层 100%（`80e14a9`）+ R-33 生成块文本层（`8efbf26`）；`render_outlines` 4 条、`pdf_text_100` 7 条、`pdf_size`（≤120KB/页门禁，实测 7009 B/页）；样张三形态可导出。仅 RTL 文本层仍走旧路径（T-41 未做，非 v1 硬要求） |
| 6 | 一份文档导出三种形态 | ✅ **达成** | PDF/SVG/HTML 同源 `Registry`（T-005/`6ca25d8`）；`scripts/sample.sh` 三形态可复现；本轮基线变更已记录在 `visual-baseline.md` |
| 7 | 插件能装能跑（桌面 Python） | ⚠️ **部分达成**：**端口层全齐、真实运行时未正式接** | 骨架（`cfc7cf7`）+ 命令表（`a97f12d`）+ 撤销分桶（`3ba06ff`）+ 文档 API 27/27（`98dbca5`）+ `matia.compute`（`32ec241`）+ UI 描述符/加载/安装/主题/菜单/工具栏/when（`0c3f27b`/`28e777c`/`93125b1`/`bf4b24c`/`8499b49`/`bba7e32`/`7be4758`）；`plugin_store` 6 条、`plugin_api` 11 条、`when_eval` 4+条。**未做**：Tier A（pyo3）正式接入——spike 已证明可行（ADR-0023 Proposed，`311d6f8`），但 CPython 分发/许可例外/GIL 预算未定（R-31）；ArkTS 侧未接 |
| 8 | 全门禁通过 | ✅ **达成** | `make gates` **22 步 exit 0**；每道关键门有负控制（r1/r2/r3/r7/r8/pixel-diff/manifest/g6/perf/G5b）；本阶段修过 3 个"门禁自己失效"的真 bug |
| 9 | 不定量清单全部通过 | ✅ **达成** | 379 条不变量、缺失 0；断言强度 600+ 测试全达标；known-missing 仅 2 条（TD-16 奇偶页眉、FigureList） |

**判定（2026-12-14 00:40 更新）：V-5 保存闭环**完全关闭**（`449e237` 保存/原子写 + `8dd303f` 自动保存/崩溃恢复/面板）：**
**编辑→自动保存→崩溃→恢复→重开内容一致；9 条硬标准 8 达成 + 1 部分（插件运行时，待拍板）。全门 23 步一次 exit 0。**

**新阶段进展（累计，2026-12-14 00:20）**：V-1 图生产接线（`f1e38f3`，标准 3 ✅）；V-2 页眉页脚生产接线（`38d78eb`，默认关）；
TD-17 表题/图目录收口（`9d31f9a`，**known-missing 清零**）；R-38 上限/版本门/批量读取（`ad5260a`）；
R-39 统一入口 `LayoutOptions`（`1a944f1`）；T-067 示例插件包数据/校验（`5139a7e`）；
决策材料两份（页眉页脚默认开启 / Tier A 分发方案，待用户拍板）；**R-23① 注区分隔线**（`030198e`，30% 版心宽、四端渲染）；
**R-41③ 含图/headers 增量缓存**（`d898cdb`，增量==全量、改 1 字 18×提速）；**R-41④ 组合四端 e2e + i18n 修复**（`14409d5`）;
**R-43② 含图落页增量**（`5685e4a`）；**表题/图目录四端导出 e2e**（`619a304`）；**容器 read_entries 聚合上限 512MiB**（`7f44beb`）；
**V-5 保存闭环**（`449e237`，编辑→保存→重开一致、原子写盘）；**修空题注重复排图 + V-6 诊断**（`f404f6c`，MT-2005）；
**CI 信任链**（`a96ab1d`）；**流程升级**（`4cb2fb1`）；**R-50 保存收尾**（`8dd303f`：自动保存/崩溃恢复/面板/content.json）；
**layout.rs 拆 layout/ 纯移动**（`f37dabe`，三 sha 不变）；**G5 缓存 warm 0.28s + gates 23 步**（`fb09438`/`aeb6359`）；
**独立 verifier 首次执行**（批次 23 三项 PASS，`make land` 147s）; **R-48 桌面诊断展示**（`d400ec1`：状态栏 MT-2005/MT-4001 + 详情窗口 + 缓存路径摘要）；
**layout 第二步拆分**（`2d18c00`，mod.rs 3376→2204，三 sha 不变）；**Cargo profile line-tables-only**（`faf86e3`，target −22.9%）; **layout 第三步拆分**（`59b7717`，mod.rs 2204→885，三 sha 不变）；
**R-54 诊断收尾**（`6897f8a`）；**integrate.sh batch 落地模式**（`5867230`，每候选 land + 全批一次 gates、持久 target/integ）

## 1.5 2026-12-13 23:00 外部审查复核：发现新的 P0 级阻塞——保存闭环缺失

外部只读审查（`Matia-项目审查报告-功能与稳健性-2026-12-13.md`，审查起点 `b9aee7a`）指出、
integrator 已用 `grep -rn 'fn save\|file.save' crates/` 复核确认：
- **`.mta` 文档没有写回实现**：`crates/matia-core` 无容器写（只有 read/decode）、桌面无 `file.save` 处理、
  CLI 无保存命令——用户能在界面里改字/排版/导出 PDF，但**改完不能存回 `.mta`**（重启即丢）。
- 内置命令表 230 条里**只有 2 条真正实现**（`file.open`、`file.export.pdf`），其余是登记态（D-15 的 M2 范围）。

**影响**：v1 的“编辑闭环”不成立（编辑→保存→重开→内容一致无法完成）。因此：
- 标准 1 的判定改为 **✅ 内存编辑闭环 / ❌ 持久化闭环缺失**；
- 新增阻塞项 **V-5 保存闭环（P0）**：`.mta` 写回（容器写 + canonical/manifest 序列化 + 资源回写）+
  原子写盘（临时文件→fsync→rename）+ 脏检查/未保存提示 + 自动保存/崩溃恢复（可分两步，先做保存+原子写）。
- 同时登记 **V-6 不支持节点诊断**（布局静默丢弃节点类型 → 必须命名诊断并展示，P1 ⑤）。

**结论修正**：v1 仍不可交付，且阻塞榜首从“插件运行时”变为 **V-5 保存闭环**。

## 1.6 v1 验收材料（2026-12-14 就绪）

- **21 页验收文档** `bench/v1-acceptance/`：只含已支持特性（标题/编号、段落、三线表跨页表头、图+图题、
  表题、TOC、FigureList、脚注+分隔线、CrossRef、PageNumber、页眉页脚），`verify.sh` **40 项产物断言全过**：
  页数 21、PDF 840284B（单页 40013B）、三格式成功、**文本层一致率 100.0000%**（pdftotext + mutool 交叉）、
  D-20 口径 page-layout 3 / export-pdf 5 ms/页、确定性 sha 不变。
- **macOS `.app` 打包**：`scripts/build-macos-app.sh` 产 49MB arm64 未签名包，包内 `--smoke-test` 与
  LaunchServices `open -W -n out/Matia.app` 均 PASS；`docs/dev/manual-acceptance.md` 10 条人工验收清单。
- **2026-12-14 更新**：特性门登记 8 项（`62716f2`，验收书 features 同步、40/40）；CLI 多格式
  `--format pdf,svg,html`（`2be9e10`）；状态栏页码 bug 修复（`5adcd1b`）；验收文档新增
  "verify.sh 总是增量构建 CLI/export3" 防旧二进制假红。
- **还差"人"做的两件事**：① 真机执行 10 条人工清单（IME/选区/翻页/导出/插件/崩溃恢复/五语言）；
  ② 决定是否签名/公证与图标/通用二进制（打包收尾，R-57）。
- 已知 UI 缺陷（本批发现，未改）：状态栏"页码 1/y"不随翻页更新（R-57①）。

## 2. 剩余缺口（按阻塞程度）

### 2.1 阻塞 v1 的（必须做）

| # | 缺口 | 工作量估计 | 说明 |
|---|---|---|---|
| ~~V-1~~ | ~~图的生产接线~~ | ~~1–2 天~~ | **已完成（`f1e38f3`）**：CLI/桌面均接资源；标准 3 转 ✅ |
| ~~V-2~~ | ~~页眉页脚接线~~ | ~~0.5–1 天~~ | **已完成（`38d78eb`）**：CLI `--headers` / 桌面 `headers=1` / GUI 诊断；默认关（保持基线），是否默认开启属产品决策（R-39） |
| ~~V-5~~ | ~~保存闭环（P0）~~ | ~~3–5 天~~ | **完全关闭（`449e237` + `8dd303f`）**：容器编码/原子写盘/CLI save/桌面保存/自动保存 30s/崩溃恢复 journal/命令面板/content.json 一致性；剩收尾（journal debounce、save_as i18n、GUI 手验，R-50） |
| **V-6** | **不支持节点诊断（P1）**：core 侧已实现（`f404f6c`，MT-2005，逐 kind 计数），CLI 已能打印；**桌面缓存路径展示待接**（R-48） | 0.5 天（展示面） | core 已完成；剩桌面诊断列表 UI |
| V-3 | **插件真实运行时正式化（Tier A）**：CPython 分发方案（framework/静态 + rpath/PYO3_PYTHON）、`deny.toml` 例外、GIL/超时预算 | 3–5 天 + 打包决策 | ADR-0023 已给数据与边界条件；`pyo3` 依赖引入需批准（S-20 已批准 spike，正式接 Tier A 需新一轮排期）。决策材料：`progress/待你拍板-插件运行时分发方案.md` |
| V-4 | **鸿蒙壳 + Tier B**（S-20 后半）：ArkTS 渲染器、pyo3/wasmi 门控、设备验证 | 外部依赖（SDK/设备） | 一直标为外部资源阻塞，未开始（鸿蒙壳需外部 SDK/设备） |

### 2.2 不阻塞 v1 的（可排后续）

- 表题 `TableCaption`（0.5 行/同页）与图目录 `FigureList`（TD-17 剩余）。
- 注区分隔线（30% 版心宽，需扩展 `PageItem::Rule` 几何出 x/width）。
- RTL/bidi 文本层与排版（T-41）；TOC 多行条目；源文本行首空白。
- 表格合并单元格（D-21：报错拒绝，实现留后续）。
- 插件 ArkTS 渲染器、tools/help 宿主菜单、icon、禁用名单 prune；多插件帧开销缓存。
- 真实窗口人工验收（IME、GPU 局部上传、命令面板交互）——非代码缺口，但 v1 发布前必须人工过一遍。
- T-056 密度门（S-07 的 ≥1500 字形/页一半）、`cargo deny` 机械许可门（本机无该工具）。

## 3. 下一步建议顺序

1. **V-3 插件 Tier A 正式化排期**（读 ADR-0023；CPython 分发/许可/GIL——需打包/许可决策，会先给方案）。
2. **等用户拍板 3 项**：页眉页脚默认开启 A/B（材料 `progress/待你拍板-页眉页脚默认开启.md`，含 D-12 口径冲突待裁）、Tier A 分发方案 a/d + 打包 spike、pyo3 依赖与 deny.toml 例外。R-39 入口合并已完成。
3. **人工验收一轮**：真实窗口 IME/编辑/翻页/导出；把发现的问题写成清单。
4. **V-3 Tier A 正式化排期**（需打包/分发决策）→ 再决定是否 v1 包含插件执行。
5. V-4 鸿蒙按外部资源到位后排。

## 4. 复核命令

```bash
cd /Users/zhubinqi/Documents/创业项目/latex新时代客户端
git rev-parse --short HEAD && git status --short
bash tools/check-verify-list.sh
bash tools/check-known-missing.sh
make gates; echo "exit=$?"
bash tools/gate-perf.sh       # 单跑性能门（page-layout/export-pdf ≤30ms/页）
```

*本报告由 integrator 在最后一轮（12/12）生成；结论以本文件为准，progress/ 两份报告是面向人的版本。*
