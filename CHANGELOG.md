# 变更日志（Changelog）

格式遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)；版本号遵循语义化版本。

## [Unreleased]

### Added
- **H-31 正文选段和目录导航（2026-12-18）**：Flutter 显示可编辑的普通正文段落，切段时将光标放在目标段末。输入草稿仍在或输入法正组合文字时暂停切段。Rust 维护跨段撤销与重做，保存时将各段修改写入同一份文档。读者目录使用 `matia_outline` 返回的排版标题与起始页，点选即可跳转。
- **H-26～29 桌面文档保护（2026-12-17）**：正文和标题插件编辑后重算容器清单，保留附件和可迁移的旧版属性。发现旧内容无法无损写回时停止保存并提示 MT-1002。编辑区切换后保留输入草稿，退出时可取消、保存或放弃。当前段落内全选后输入会替换选区，一次撤销可恢复原文和选区。双端原生关窗待现场复验。
- **H-15 同源交互导出（2026-12-17）**：`matia build --format interactions` 保留文档标题与排版统计，通过 `Timeline::interactions_json` 导出与 `.mdeck` 一致的校验后动作。容器接口 `read_optional_entry` 区分条目缺席与损坏。无时间轴时仍输出空数组，动画源损坏时交互导出会报告失败。
- **H-15 Flutter 标题示例插件（2026-12-17）**：在插件工作区按文档授权、异步添加前缀并独立撤销。`matia_task_submit` 与导出共用后台队列，插件完成事件带 `changed` 字段，壳层据此刷新页面和保存状态。
- **H-15 桌面 ABI 首标题插件（2026-12-17）**：显式启用后，桌面 ABI 运行随应用嵌入的 CPython 示例。首标题更新进入当前页帧与保存结果，示例撤销与正文撤销各自保留。Tier A 增加 `load_embedded` 入口供可信宿主加载构建时嵌入的源码与清单。
- **H-15 内测文档插件写回（2026-12-17）**：Tier A CPython worker 支持按节点类型和数量上限查询文档。示例插件通过宿主 API 选择首个标题，同一份内测文档通过写回、重复调用、保存重开和撤销的集成测试。
- **H-15 内测文档矢量图（2026-12-17）**：`Figure` 可引用定点 `.mvec` 资源，与 PNG 共用分页和图注布局。CLI 与桌面 ABI 导出保留 PDF、SVG、HTML 原生路径，桌面 ABI 页帧绘出矢量。新增 `decode_vectors` 和 `layout_with_vectors`，现有 PNG 排版接口继续可用。
- **H-7 K3-a 动画域 `matia-anim` 最小闭环（2026-12-17）**：新增 `crates/matia-anim`——`matia.anim/1` beta-1 时间轴/关键帧/缓动采样（整数毫秒，`Timeline::{from_json,duration,sample,playback,to_mdeck,open_mdeck}`、`Playback::{click,sample}`）；`.mdeck` 只读打包（anim/timeline/interactions/layout.bin/player.html + sha256 清单，复用内核 ZIP 容器逐字节校验）；`spec/mta-anim-1.schema.json`；`docs/dev/mta-animation-spec.md` §1.1/§1.2 冻结内测范围；`web/player/player.html` 断网可播（10 对象时间轴 + 点击显隐 + 重播）；新增 20 测（16 时间轴 + 4 打包）；`tools/api-surface.txt` 登记 H-7/H-24 新增公开面。
- **H-24 K1-A 素材库最小集（2026-12-17）**：`matia-core` 新增 `assets` 模块（素材库 JSON 解析/序列化、属性与槽位数据模型、`MT-86xx` 诊断、整数包围盒的最小穿模校验与 7 个约束 op），`examples/assets/` 正反样例，新增 13 测（core 共 547 通过）；规范状态更新并记 G 类待拍板（§8 内容哈希规范化字节与 hash 字段处理）。
- **H-9 P1-a 五域能力 API 首批 20 方法 + 权限门控（2026-12-17）**：`matia-presenter` 新增
  `capability_api` 模块（doc 读/查询 6、layout/export 3、graphics 3、image 3、anim 2、ui 面板 2、
  compute 1，共 20/65 个类型化能力端口；权限分类与未授权拒绝 MT-7003、Tier B 累计预算），
  `plugin_api` 增加 `capability_*` 桥接；新增 30 测（20 方法各 1 + 8 拒绝 + 预算）；
  `docs/dev/plugin-capability-model.md` 矩阵更新为 20/65；`tools/api-surface.txt` 登记新增公开面。
- **H-8 K4-a Tier A 真实 CPython 端到端最小闭环（2026-12-17）**：`matia-plugin` 新增 `tier_a`
  模块（独立 CPython 子进程 + 双向 JSON-RPC，ADR-0028；`load_trusted` 显式信任边界、默认 200ms
  可配超时、异常/死循环隔离且不提交、一次调用=一事务 `PatchSource::Plugin`、每插件撤销桶精确
  比较、MT 错误码）；新增 `examples/plugins/heading-prefix` 示例纯 Python 插件；
  `crates/matia-plugin/tests/tier_a.rs` 新增 17 测（crate 共 52 通过）；限制如实记录：仅可信
  单文件 Python、无 OS 级沙箱/进程树/内存配额；新增 serde/serde_json 依赖（未改 `deny.toml`）。
- **H-11 MIG-3-a 三态导出 + macOS unsigned `.app` 打包（2026-12-17）**：`matia-cli` 的
  `--format` 新增两个 CLI 级格式（不改内核 `Registry`/输出形态）——`player` 复用内核 HTML
  投影包单页播放器外壳（离线可开、方向键/按钮翻页、无外链）写 `<stem>.player.html`，
  `interactions` 写声明式 `<stem>.interactions.json`（`matia.interactions/1`，H-7 前
  `interactions: []`）；新增 `crates/matia-cli/tests/e2e_tristate.rs`（3 测）；新增
  `scripts/package-macos.sh`（Flutter release app + `libmatia_abi.dylib` + 字体/样张 + bash
  启动器 + Info.plist + ad-hoc `codesign` + `--smoke-test`）→ `make app` 产 `dist/Matia.app`，
  `packaging/macos/Matia.entitlements` 与 `packaging/README.md`。
- **H-6 K2-a 图像域 `matia-image`（2026-12-17）**：新增 `crates/matia-image`（PNG 解码
  normalize 到 RGBA8、坏图 `MT-4001`、`RgbaView`/`RgbaImage` 最近邻缩放/裁剪/旋转/翻转、
  alpha 平面拆分、有界 LRU `ImageCache`、确定性 PNG 编码；11 测 + 1 release 计时：4K 解码
  中位 ~19.5 ms ≤50 ms）；`matia-core` 接入：PDF 图像 XObject 半透明写 `/SMask`、SVG `<image>`
  `preserveAspectRatio="none"`、`render::raster_image::page_to_png` 光栅 PNG 出口；
  `tools/api-surface.txt` 重新生成登记新增公开面。
- **H-14 MIG-2-b 编辑工作区接通（2026-12-16）**：`matia-abi` 把 4 个占位函数接真——
  `matia_apply_txn`（最小事务集：UTF-8 文本插入，压撤销栈/清重做栈）、
  `matia_command_invoke`（转发 presenter `execute`，8 条 `Done`/其余 `-8002`/未知 `-8001`）、
  `matia_command_list`（230 条命令 ID 逐行输出）、`matia_command_state`（编辑态快照 JSON：
  text/cursor/selection/page/page_count/zoom_percent/undo_depth/redo_depth），统一输出缓冲约定
  （`*out_len` 入参容量、出参所需/已写长度；容量 0 + 空指针 = 查询）；新增
  `flutter/lib/editor/`（`editor_state_view.dart`/`editor_session.dart`/`editor_workspace.dart`：
  中文 IME commit 提交、撤销/重做/光标/翻页/全选/放大工具栏与快捷键、状态栏）及
  `flutter/test/editor_workspace_test.dart`（7 测）、`crates/matia-abi/tests/commands_abi.rs`（4 测）。
：`matia-presenter` 新增 `commands_exec` 模块——统一
  `CommandOutcome`（`Done`/`Unimplemented`/`Unknown`）与 `execute(cmd_id, &mut EditorState)`；
  `edit.cmd00..06`（撤销/重做/光标左右/上下页/全选）与 `view.cmd00`（放大）8 条接真实 handler，
  其余 222 条保持 `Unimplemented` 占位语义；`COMMAND_COUNT == 230` 与 registry 顺序不变；
  `tools/api-surface.txt` 登记新增 20 个 pub fn（同时修正生成器漏记重复函数名的问题，见下）。
- **H-22 Flutter Windows 壳工程（2026-12-16）**：新增 `flutter/windows/` 工程（19 个文件）、
  `scripts/package-windows.sh`（组装 exe + `matia_abi.dll` + 字体 + 示例 + zip/.sha256）、
  `.github/workflows/windows.yml` 新增 `windows-flutter` job（复用 `matia-abi-windows` → 
  `flutter build windows --release` → 发行包 artifact）；`flutter/lib/ffi/native.dart` 的
  `resolveMatiaDylibPath()` 按平台解析（Windows `matia_abi.dll`、macOS dylib、Linux so）。
  Windows 真机打开示例第一页仍 `⛔需 Windows 测试者`。
- **H-10 MIG-2-a Flutter 七工作区壳 + 12 面板白名单（2026-12-16）**：新增
  `flutter/lib/screens/workspace_shell.dart`（七工作区导航 + 状态栏；成功态由 `MatiaWorkspaceShell`
  包住 `MatiaReader`）、`workspace_area.dart`/`workspace_views.dart`（图像/演示/交互/发布/设置只读
  fixture）、`workspace_theme.dart`（design/matia-ui 12 个主题 token）；新增
  `flutter/lib/palette/command_registry.dart` + `command_palette.dart`（⌘K 只读列出 presenter
  registry 230 条：`assets/commands/commands_registry.json`，14 组、只读过滤）；新增
  `flutter/lib/descriptor/workspace_descriptor.dart` + `panel_view.dart` + `plugin_workspace_view.dart`
  （`matia.workspace/1` 白名单 12 种面板只读渲染；未知字段/未知类型忽略并提示"插件需要更新"；
  超限 64 KiB/深度 8/32 面板/256 字符 → MT-7025；结构非法 → MT-7001 整份拒绝不崩；H7：不执行
  描述符命令/URL，webview 不启用）；`flutter/test/workspace_shell_test.dart` 10 测；`flutter analyze` 0、
  `flutter test` 19 测全绿。
- **H-5 矢量路径接入三渲染器（2026-12-16）**：`matia-core` 新增 `PageItem::Vector(PageVector)`
  （局部路径 y 向上、`left/top` 经 `layout::page_point` 定位，`VectorPaint` Fill/Stroke/FillStroke
  固定黑墨、`stroke_width` 定点）并接入 SVG（`<path class="vector" transform="translate(x y) scale(1 -1)">`）、
  PDF（内容流 `cm` + 路径算子 `f`/`S`/`B`）、HTML（`<svg class="vectors">` 覆盖层）；
  `matia-graphics::Path::to_page_path()` 降为核心路径指令；`render/registry.rs` 与 `raster.rs`
  把 Vector 记为已接；新增 `crates/matia-graphics/tests/vector12_render.rs`（12 类图形样例 × 三格式
  断言 + `out/beta/k1d/` 产物）；`tools/api-surface.txt` 登记 `to_page_path`、`push_page_vectors`。
- **K0-a 内核五域门面（2026-12-15，`85fdff2`）**：新建 `crates/matia-kernel`——layout 域转发 +
  graphics/image/anim/plugin 四域占位；`matia-cli` 后续统一经此门面访问内核。
- **MIG-0-a ABI v3 函数清单（2026-12-15，`725ac86`）**：`docs/dev/abi-functions.txt` 冻结 **60** 个
  函数 + `tools/gen-abi.py`（`--check` 校验单一真源）与 dart 绑定桩生成。
- **K0-b CLI 只经 kernel 门面（2026-12-15，`83a6c89`）**：`matia-cli` 不再直接引用
  `matia_core::*`，行为零变化；`matia-kernel` 增补 9 个纯转发模块。
- **MIG-0-b Flutter 壳最小骨架（2026-12-15，`499d529`）**：新增 `flutter/` 工程（pubspec/main +
  生成的 `matia_ffi.dart` 桩），`flutter analyze` 0。
- **K1-a 图形域骨架（2026-12-15，`d73ba6b`）**：新建 `crates/matia-graphics`——定点 Path/几何/
  SVG 路径类型与 `outline PathCmd` 转换（7 单测，R1 零浮点）。
- **K1-b 图形域收口（2026-12-15，`858a0f6`）**：R1 浮点扫描扩到 `crates/matia-graphics/src`
  （带负控制）、`Path.segments` 收为 crate 内、内核/`context.md` 口径同步。
- **v1 最终验收报告（2026-12-14）**：新增 `docs/v1-final-acceptance.md`——一句话结论
  （**v1 当前不可交付：8✅+1⚠️**，差 3 项决策 + 真机 10 条人工验收 + 发布打包收尾）、9 条硬标准逐项
  判定（证据到 commit/测试名/命令）、验收材料实测（verify 40/40、文本层 100%、D-20 3/5ms）、
  15 条已知限制、3 项未决决策的推荐值/影响/回滚、复现与核数命令、版本快照。verifier28 抽查
  5 个数字全部复现（含实跑 verify.sh 40/40、make land 4m44s/1m57s），2 处措辞与打包章节已修正
  （`e62daa6`）。
- **打包收尾（R-57 ②③，2026-12-14）**：`scripts/build-macos-app.sh` 支持 `.mta` 文件关联
  （CFBundleDocumentTypes=Matia Document/.mta/Editor/Owner）、占位图标（python3→sips→iconutil 生成
  AppIcon.icns 127KB）、`--universal` 通用二进制（aarch64+x86_64 lipo，失败明确降级并打印原因）；
  真构建：`.app` 59MB、`lipo -archs=x86_64 arm64`、包内 smoke PASS、**Rosetta x86_64 slice 也
  smoke PASS**、LaunchServices `open -W -n` exit 0；`--check-only` 增plist 关联/图标工具/universal
  可行性体检。已知：未签名/未公证、Apple Event 未接（Finder 双击 .mta 不保证自动打开）、图标为占位。
- **开发工具链 onboarding（R-52 收尾，2026-12-14）**：新增 `tools/devtools-check.sh`
  （--check 体检 sccache/nextest/cargo/磁盘/profile/target、--require 缺失即红、--apply-env 打印
  `export RUSTC_WRAPPER=sccache`）+ 六步负控制 `tools/fixtures/devtools-check-negative.sh`
  （a–e/b2/e2：缺 sccache 必红点名、shim 自证红绿由检测决定、不写仓库、apply-env eval 安全）
  + `docs/dev/devtools.md`（已落地/未落地、安装命令、收益引用、风险与回滚）。本机未装
  sccache/nextest（已安装分支用 shim 自证）；未接 `make gates`（CI/nightly 接线待后续）。
- **R-57① 状态栏页码修复（2026-12-14）**：`engine.status_text(page)` 改用 app 当前页（唯一真值）并夹取
  到 [1, max(1,pages)]，翻页（PageUp/Down/◀▶/滚轮/大纲跳转，均经 `goto_page`）后状态栏"页码 x/y"
  与 app 前缀"第 x/y 页"同帧一致；空文档仍"页码 1/0"。证据：engine 2 条 + app 1 条测试
  （翻页只改页码段、边界/越界/空文档、app 级翻页）；desktop 100 passed；smoke PASS。
- **R-56① 特性门登记 8 项（2026-12-14）**：`SUPPORTED_FEATURES` 由 `["table"]` 扩为
  `table/figure/footnote/toc/figure-list/crossref/page-number/header-footer`（每项都有"真排出来"的
  测试依据；`image`/`math`/`exercise`/`multicolumn`/`endnote` 仍按 MT-1005 诚实拒绝）；
  既有负控制实例 crossref→math（有据更新，断言强度不变，单独 commit）。证据：白名单逐项相等+
  全声明放行+7 个未登记项逐项拒；v1 验收文档同步声明 8 项（`verify.sh` 40/40 PASS，book.mta 重生成）。
- **R-56② CLI 多格式导出（2026-12-14）**：`matia build --format pdf|svg|html|pdf,svg,html`
  （逗号/重复 flag/等号写法；默认 pdf；单格式 `-o` 文件或已存在目录、多格式 `-o` 目录；
  未知格式排版前拒绝 MT-4001 exit 2；部分失败继续其余+清单+exit 1）；`--headers` 与多格式组合。
  证据：`e2e_formats.rs` 8 条内容等式（产物 == 独立复算 `Registry::export` 逐字节）+ 实测
  21 页验收书 pdf 840284 / svg 22471571 / html 22480605 字节；cli 39 passed。
- **R-55 integrate.sh batch 善后（2026-12-14）**：batch 落地时若 main 在集成期间被并发推进 →
  **fail-closed**（main 不被本批推进），整批已验证结果在移除临时树**前**钉到
  `refs/matia/batch-final/<时间>`，错误提示给出可执行善后（重跑批或 `git merge <ref>` + 清理 ref），
  不再误导 `--ff-only`；gates 红时建议"按 land 收据二分/拆批"；低磁盘清理列出被删目录与阈值。
  证据：单候选 selftest 4/4、batch selftest **5/5**（新增"main 前进"场景：真实推进 main、断言候选未进
  main、rescue ref 含全部候选、提示的 merge 实际执行成功）。
- **v1 验收文档（外部审查 P1④，2026-12-14）**：`bench/v1-acceptance/` ——21 页中文教材章节
  （TOC/FigureList/10 标题/101 段/3 表含跨页表头/14 图+图题/3 表题/3 脚注含分隔线/9 处 CrossRef/
  PageNumber/页眉页脚），`make_book.py` 确定性生成 `.mta`，`verify.sh` **40 项产物断言全过**：
  页数 21≥20、PDF 840284B（单页 40013B<120000）、三格式成功、**文本层一致率 100.0000%**
  （正文 13405 + 表格 3986 字符；pdftotext 与 mutool 交叉）、页眉页脚开关不改页数/字形、
  D-20 口径 page-layout 3 / export-pdf 5 ms/页；`book.mta` 与 PDF 重跑逐字节相同。
  已知限制：`matia build` 只导 PDF（SVG/HTML 由 `export3` 同 core 入口导出）、dev 下 14 张大图使
  export-pdf 内部 ~137ms/页（非 D-20 口径，release 未验）、`features_required` 目前只登记 table。
- **macOS 打包 + 人工验收清单（外部审查 P0③，2026-12-14）**：`scripts/build-macos-app.sh`
  （`--check-only` 体检 + release 构建 + 组装 `out/Matia.app`：Info.plist 合法、字体进 Resources、
  启动器 wrapper 处理 cwd 隔离/参数转发/绝对字体；49MB arm64、未签名、幂等组装、二次运行 0.28s）；
  实测 `.app` 内 `--smoke-test` **SMOKE PASS**、`open -W -n out/Matia.app --args --smoke-test` 也通过
  （LaunchServices 双击链路）。`docs/dev/manual-acceptance.md`：**10 条人工验收清单**（A1–A10，
  含打印预览明确"不支持"、"插件运行时未接入"提示、崩溃恢复四分支、五语言限制）。
  遗留：无图标/单架构/未注册 .mta 关联；**发现既有 UI 缺陷——状态栏"页码 1/y"不随翻页更新**
  （已记录，未改 src，R-57）。
- **R-53 layout 第三步拆分（纯移动，2026-12-14）**：`layout/mod.rs` 2204 → **885** 行，新增
  `layout/{flows,toc,entries}.rs`（858/69/451）。多重集审计：删除的 1295 条非空行全部在新文件出现
  （披露的 3 处调用点改 `flows_styled_with_resources`、2 个 generated 结构体 `pub(super)`、可见性标注）；
  **三形态样张 sha 逐字节不变**；api-surface 仅 17 行路径迁移（R8 新增 0）。剩余：mod.rs 885 行 =
  PageSetup + 跨子模块私有 helpers + 门面 + tests（322 行；独立 tests 文件会触发 G2b R2 误红，故留内联）。
- **R-54 诊断收尾（2026-12-14）**：无诊断时视图菜单不渲染「诊断详情…」占位项（有诊断才出现）；
  `ShellEngine::recent_diagnostics()` 改为登记 API（零拷贝借用、R8 登记 2 行）；
  缓存复用摘要追加「缓存结果」标注（`starts_with(fresh)` 正文不变）；状态栏/详情窗口共用文案。
  证据：desktop 97 passed（3 条新测试：菜单隐藏+正控制、API 指针/内容相等、缓存标注 starts_with+原摘要不变）；
  smoke PASS。已知残留：菜单测试走生产渲染函数但未做真实 GUI 手验。
- **integrate.sh batch 落地模式（R-52 收尾，2026-12-14）**：`land --batch <branches>`——同批候选逐合并进
  临时集成树、**每候选 `make land`、全批只跑一次 `make gates`**、绿则整批原子 ff 落 main、红则指出
  候选+步骤（merge|land|gates）并整批回退 main 不动；持久 `target/integ`（不再 rm -rf，磁盘低于阈值只清
  N 天未动的 `target/<worker>`）；旧单候选行为与 `selftest` 保留。自证 `selftest --batch`：
  land×3 + gates×1 落地、land 红 gates 不跑、gates 红只跑 1 次且 main 不动、`target/integ` 哨兵保留。
- **R-48 桌面诊断展示（2026-12-14）**：engine 汇总布局诊断（MT-2005 不支持节点类型+数量、MT-2003 图超高、
  MT-4001 缺图资源）与资源诊断（去重计数、最多 N 条+"另 N 条"），并保留最近一次摘要供缓存路径显示；
  状态栏显示摘要（正常文档 note 逐字节不变），视图菜单/状态栏按钮打开只读"诊断详情"列表窗口。
  证据：desktop 4 条 app 测试 + 2 条 engine 测试（内容断言：MT-2005+Formula+数量/MT-4001+资源名/
  正常文档不变/缓存重排前后逐字相同）；smoke PASS。已知残留：无诊断时视图菜单仍渲染 disabled 占位项、
  `recent_diagnostics` 用 pub(crate) 字段而非登记 API、缓存标签文案未直接断言（R-54）。
- **R-53① layout 第二步拆分（纯移动，2026-12-14）**：`layout/mod.rs` 3376 → **2204** 行，新增
  `layout/{flow,paragraphs,furniture}.rs`（434/493/308 行）。`git diff --color-moved`：**1178 行 moved
  add == 1178 moved del**，真新增 73 行（头/import/门面）、真删除 10 行（旧 import/私有 plan_len）；
  api-surface 仅 24 行路径迁移（592 条目多重集不变，R8 新增 0）；**三形态样张 sha 逐字节不变**。
  剩余：建流主循环 `flows_styled_once`（386 行）、TOC/两 pass 支撑、公开入口与行距 helpers、单元测试
  （≈1200 行）仍在 mod.rs，第三步拆分与 W-EX 粒度切换待后续（R-53）。
- **R-52③ 构建 profile 优化（2026-12-14）**：`[profile.dev]`/`[profile.test]` 改 `debug="line-tables-only"`
  （release 逐字未动）。实测自有 target **608M→469M（−22.9%）**、冷构建 18.25s→15.97s、panic 栈仍保留
  `file:line`（变量不可见时临时 `CARGO_PROFILE_DEV_DEBUG=2`）；lib 测试 186 passed。已知：改 profile
  会让全员触发一次全量重编译，且 cargo 不自动清旧 debug 产物（清 target/<name> 才拿到体积收益）；
  sccache/nextest/持久 target/integ 仍未落地（R-52）。
- **R-50 保存收尾（2026-12-14）**：自动保存（30s 注入时钟可测；仅脏时写、失败保留脏）、崩溃恢复
  （journal = 完整 `.mta` 容器、原子写；编辑后落盘，正常保存清理；重开检测可恢复、恢复失败/损坏不破坏
  原文件）、命令面板 `file.save`/`file.save_as` 接线（palette 最小 3 处 + app 执行链，内存文档引导另存）、
  `content.json` 一致性（过期删除 + SaveReport 诊断，不静默保留）。证据：desktop 3 条 + core mtafile 1 条
  （29s 不触发/30s 触发、journal canonical 逐字节、面板清脏、content.json 保留/删除内容等式）。
  已知残留：journal 无 debounce（每次编辑同步 fsync）、`file.save_as` 缺 i18n 键、GUI 手工验收未做、
  内存文档不写 journal（R-50 残项）。
- **layout.rs 拆 `layout/` 目录模块（纯移动，R-52① 第一步，2026-12-14）**：3892 行 `layout.rs` →
  `layout/{mod,blocks,items,slides,coords}.rs`（**零行为变化**：非空行 98.8% 逐行相同、55 行纯公开面
  路径迁移；`pub use` 门面保持原路径全部可用）；**样张三形态 sha 逐字节不变**（PDF/SVG/HTML）。
  证据：core lib 154 passed、props_channel/figure/note_separator/layout_options 全绿、`sample.sh` 三 sha
  与基线相等、R8 新增 0 / 陈旧 1（既有 page_empty）。剩余：mod.rs 仍 3376 行，下一步拆
  `layout/{paragraphs,furniture,flow}.rs` 后才能把 W-EX 粒度切到子模块（R-53）。
- **G5 清单门缓存（R-52②，2026-12-14）**：`tools/check-verify-list.sh` 加缓存（键含 docs/verify +
  verify-manifest.lock + Cargo.lock/toolchain/全部 Cargo.toml/.cargo + **全部测试源码内容**；
  命中跳过 `cargo test --list`、损坏回退重算、`MATIA_G5_NO_CACHE=1` 禁用）。实测：cold（fresh target）
  72s → **warm 0.25–0.28s**；`tools/fixtures/g5-cache-negative.sh` 六步负控制（注入假名必红点名、
  坏缓存不假绿、源码变化必失效、禁用不读不写）；已接 `make gates` 第 23 步。
- **流程：独立 verifier 首次执行（2026-12-14）**：批次 23 由只读 verifier 独立验收（不实现者自己判绿）：
  `make land` 147.46s 全绿（92 test binary / 938 passed）、三项候选逐条 PASS（含 29s/30s 时钟、纯移动
  98.8% 逐行、G5 独立造假必红），并标注租约登记欠账（palette.rs/mtafile.rs/api-surface 例外）与
  kill-9 为 `drop(app)` 模拟。全门 23 步一次 exit 0。
- **V-5 保存闭环（P0，2026-12-13）**：`.mta` 写回打通——core 容器编码器（STORE，确定性；读兼容性不变）+
  `mtafile::save_book`（canonical 重序列化、manifest/资源/未知条目逐字节透传）+ **原子写盘**
  （同目录临时文件→fsync→rename→父目录 fsync；失败原文件不变、无 tmp 残留）；CLI `matia save`；
  桌面 `Ctrl/Cmd+S` 保存/另存 + 脏状态（标题星号/状态栏）+ 保存失败保留脏状态。
  证据：`save_roundtrip.rs` 4 条（a10 往返 canonical/manifest 逐字节、资源透传、原子失败、CRC 可读）+
  CLI `e2e_save.rs` 4 条 + 桌面 2 条（编辑→保存→重开一致、失败不破坏原文件）。**v1 编辑闭环成立**。
  已知残留：自动保存/崩溃恢复、命令面板 file.save、原生 save-as 对话框、content.json 与 canonical 一致性、
  保存时双份内存（R-50）；core 首次出现生产 IO 与"lib 只做计算"口径偏差待 ADR。
- **修空 FigureCaption 重复排图真 bug + V-6 不支持节点诊断（2026-12-13）**：空题注不再造成文本 id 空洞
  （`text_id` 只在题注块真实产出时前进），同一张图不再被排两次；新增
  `LayoutDiagnostic::UnsupportedNode{kind,count}`（MT-2005）——布局丢弃的节点类型逐 kind 计数上报
  （同类合并、首次出现排序），禁静默丢弃。证据：`figure_caption_empty.rs` 3 条（最小复现 images==1/
  id 唯一/负控制）+ `unsupported_nodes.rs` 3 条（逐 kind 内容等式/合并/负控制）；默认样张字节不变。
  已知残留：桌面缓存默认路径的展示（R-48）、CLI 文案已能打印 MT-2005。
- **CI 信任链加固（R-49，2026-12-13）**：字体 LFS/preflight（`tools/font-preflight.sh` + 六步负控制；
  存在/大小/SFNT/sha256 对账）、workflow 加 `lfs: true` 或 preflight 失败即红、G8 从手写数字改为真实
  `tools/gate-perf.sh`（阈值只来自 budget.rs/D-20，本地实测 4/7ms 通过、并发时实测 99/148 必红）、
  fuzz 真目标 `mta_parse`/`font_parse`（独立 cargo-fuzz 工程，不入 workspace）+ `tools/fuzz-smoke.sh`
  （缺 nightly 打 SKIP 不假绿，带 `--self-test`）。**未本地验证**：真实 GitHub runner LFS/G8、nightly fuzz
  （R-51）。
- **开发流程升级（ai-velocity-guide，2026-12-13）**：门禁三档 `make fast`(<60s)/`make land`(<5min)/
  `make gates`(全 22 步，每批一次)；`worker.sh gate` 默认 tier=fast（`--land/--full` 可选，收据带 tier）；
  AGENTS.md 顶部加必读三行；CHANGELOG/verify/manifest/报告由 integrator 单写者每批改一次；
  外部审查报告收录 `progress/外部审查-2026-12-13/`。
- **R-43② 含图文档落页增量（2026-12-13）**：`stack::materialize_incremental` 为 Figure 组实现页级增量
  落页（图组原子：图 rect+题注行；图目录标签走"图是否换页/题注是否变"安全阀），含图文档改 1 字从
  "整篇落页"变为"只重画脏页"（release 2.75ms→120µs，约 23×；debug 63.7→1.6ms），且增量结果 ==
  `layout_with_options` 全量逐字段；B1 全书增量仍 4ms/预算 16ms 不退化。证据：`figure_incremental.rs`
  4 条（5 步编辑==全量/页级增量/题注编辑/图目录安全阀）+ 负控制（Figure 分支改回全量 → rebuilt_pages==总页数 必红）。
  已知残留：题注编辑的真实编辑路径仍升级全量（`DocMap` 块空间不含题注节点，R-45①）；含脚注/TOC 文档仍全量。
- **表题/图目录四端导出 e2e（2026-12-13）**：新增 `caption_list_export.rs` 3 条——表题在 PDF 文本层
  （整行逐字、行号==该块前布局行数）/SVG/HTML（字形路径数==可见字形数、transform==`page_point`、
  d 序列==同文本参考导出）/raster（行带落墨、无题注版纯白、差分墨==全带墨）；图目录三格式逐行内容等式 +
  raster 连续墨行段数==条目数；负控制齐全。零生产代码改动。
- **容器 `read_entries` 聚合解码上限 512 MiB（2026-12-13）**：解压前用中央目录声明尺寸预检 + 解码后复核，
  超限整批 `None`（all-or-nothing，不半返回、不 OOM）；`read_entry` 单条语义不变。
  证据：`read_entries_limits.rs` 4 条（640MiB 超限预检 18.9µs/512MiB 边界/+1B/单条 256MiB）。
  已知残留：`read_entries` 目前生产无调用方；测试大用例峰值 ~551MB（CI 需 ≥1.5GB 内存，R-45③）。
- **注区分隔线（2026-12-13，R-23①）**：新增 `PageItem::RuleSegment { left, width, top, thickness }`
  （additive），有脚注页在注区顶部上方 0.5 行画 **30% 版心宽**横线（left=版心左缘、厚度 0.5pt）；
  PDF（描边线段，经 `page_point`）/SVG `<line>`/HTML 元素/GUI raster 四端渲染，局部光栅==整页；
  Rule（三线表）通道零变化、无脚注样张三形态 sha 不变。证据：`note_separator.rs` 5 条
  （几何/无注页负控制/四端渲染/顺序/样张 sha）。已知残留：页排满时线可能靠近正文末行 descender
  （未计入注区占高，R-43）。
- **R-41③ 含图/页眉页脚文档增量排版缓存（2026-12-13）**：`LayoutCacheKey` 纳入资源内容指纹
  （名称+尺寸+RGBA FNV-1a64）、furniture 开关与书名；engine 在 headers=1/含图时恢复增量路径，
  **结果与全量 `layout_with_options` 逐字段相等**；资源/headers 变化必然失效全量。证据：
  `layout_cache` 2 条键/复用测试 + engine 3 条（含图/headers 增量==全量、换资源失效）；负控制
  （资源指纹改成常量 → 两处必红）。性能：改 1 字 debug 28→1.5ms（18×）、release 2.7→0.07ms。
  已知残留：每次重排重算资源哈希（大资源集 O(10ms) 级）、含图文档落页仍走全量 materialize（R-43）。
- **R-41④ 组合场景四端 e2e + 插件 i18n（2026-12-13）**：新增 `combo_export.rs` 4 条——同页
  Image+Furniture 分别过 PDF（`/Subtype /Image` 与 9pt 算子条数等式）/SVG（`<image`+furniture 分组）/
  HTML（`<img`+furniture 分组）/raster（页眉带与图矩形墨、图位置手算差 ≤1px），各含负控制；
  i18n 五语言补 `error.cat.plugin`（`PluginErrorCode::category_key` 实引用），并修好
  `i18n/gen_tables.py` 的漂移（补 `error.cat.plugin` 与 `MT-1005`，计数注释改动态）——重新生成
  与仓库 toml 逐字节一致，不再会"重生成丢 key"。
- **R-39 统一排版入口 `LayoutOptions`（2026-12-13）**：新增 `LayoutOptions { resources, furniture }` +
  `layout_with_options`，图资源与页眉页脚**可同时生效**（含图文档 `--headers` 不再"保图舍页眉页脚"）；
  既有 `layout`/`layout_with_resources`/`layout_with_furniture` 改为薄包装、行为逐字段不变；
  CLI/桌面统一走新入口（默认无选项路径仍走增量缓存，字节不变）。证据：`layout_options.rs` 6 条
  （三入口等价 + 组合 + 双负控制）、`e2e_figure` 组合 e2e（PDF 同时含 `/Subtype /Image` 与 9pt 页眉字形、
  无 `--headers` 时字节与旧入口相同）、desktop 组合测试；组合入口耗时≈单入口（release 1.70ms/4 页）。
  已知残留：headers/含图文档仍禁用增量缓存、组合场景四端只对 PDF 做 e2e（R-41）。
- **T-067 示例插件包（数据/校验部分，2026-12-13）**：`plugins/` 下 3 个示例插件包（题目编号 /
  GB/T 7714 / Excel 映射），含合法 manifest、UI 菜单描述符、纯 Python 逻辑文件与 README；
  excelmap 附 **Tier B 规则级变体说明**（只给规则、数据留宿主，`matia.compute.sum_by/group_by` 语义、
  `TIER_B_NODE_LIMIT=128`）。证据：`plugin_examples_validate.rs` 6 条（目录结构/三个包 load 成功且
  命令 id 命名空间/最小权限/确定性逻辑/坏 manifest 负控制）。**运行前提：S-20 Tier A 真实运行时未接，
  当前只能加载/校验、不能执行**；i18n 文案与插件自测目录未做（R-42）。
- **决策材料（docs，2026-12-13）**：新增 `progress/待你拍板-页眉页脚默认开启.md`（默认开 A vs 保持 opt-in B，
  推荐 A + 9 步落地清单；含 D-12"章首页不印页眉"口径冲突发现）与
  `progress/待你拍板-插件运行时分发方案.md`（Tier A 分发 a/b/c/d 四方案 + 推荐 a + 三平台打包 spike 熔断建议）；
  ADR-0023 追加"分发方案选项"附录；v1 报告 V-3/V-4 行指向决策材料。**等待用户拍板**。
- **V-2 页眉页脚生产接线（2026-12-13）**：CLI `matia build --headers` 与桌面 `ui.conf headers=1`（默认关）
  接入 `layout_with_furniture`（书名取自 manifest title）：页眉页脚进 PDF/SVG/HTML/GUI；无开关时
  产物与旧入口**逐字节相同**、页数/块/字形统计不变。R-38：CLI/桌面/FFI 的 canonical 解码改用
  `Tree::from_canonical_bytes`（非法 UTF-8 → MT-1002，不再 lossy 替换）；GUI 新增诊断通道
  （ResourceIssue/LayoutDiagnostic 汇总到状态栏，坏图/缺图/图超高有提示，最多 3 条 + 计数）。
  证据：`e2e_header_footer.rs` 5 条 + desktop 3 条（页眉带像素/开关回旧结果/诊断 summary）。
  已知残留：含图文档同时开 headers 时"保图舍页眉页脚"（两个 core 入口未合并，R-39）；
  PDF 页眉为字形轮廓不进文本层（T-077 决策）；headers=1 时禁用增量缓存（正确性优先）。
- **TD-17 收口：表题 TableCaption + 图目录 FigureList（2026-12-13）**：TableCaption 排在表**上方**、
  9pt、0.5 行间距、标签 `表 章-序`，表+题注同页整组下移、续页重印表头不重试题注；FigureList 生成
  图目录行（图标签+题注+页码，两 pass ≤5 轮收敛），条目与 Figure/题注/页码逐条内容等式。
  证据：`table_caption.rs` 3 条 + `figure_list.rs` 2 条；**`tools/known-missing.txt` 清零（0 条 xfail）**；
  无表题/图目录文档三形态 sha 不变。已知残留：FigureList 两 pass 排版 ≈2×（T-019 架构既有）、
  `layout_cache` 未加 FigureList 判据（编辑退全量）、极小正文字号下 0.5 行间隙退化无断言。
- **R-38 内核上限/版本门/批量读取（2026-12-13）**：`from_canonical` 版本门与 `is_readable` 一致
  （v0 拒、过新拒，MT-1003）；新增 canonical 资源上限（节点 200k / 行 500k / 单字段 1MiB / 总字节
  64MiB，超限 MT-1002 点名）防内存放大；新增 `container::read_entries`（一次解析目录）并让
  `read_entry` 复用同一路径——1024 条目容器批量读取 **3.46ms vs 1.20s（×347）**，内容逐字节相等。
  证据：`canonical_limits.rs` 10 条；合法大文档（b1）仍可读；样张不变。
- **V-1 图的生产接线（2026-12-13）**：`.mta` 的 `resources/**` → `decode_resources` → `layout_with_resources`。
  CLI `build`/`typeset` 打开容器后构建资源表并把图排进导出（PDF 含 `/Subtype /Image`，尺寸=PNG 像素）；
  桌面 `ShellEngine` 打开含图文档同样接资源（GUI 光栅器显示图；含图文档暂回退全量重排）。
  坏图/缺资源/超限逐条 `ResourceIssue` 诊断（stderr；不 panic、不阻断、无引用资源不改字节）；
  上限：单图 ≤8MiB、容器 PNG 总量 ≤32MiB、数量 ≤64。证据：`e2e_figure.rs` 4 条（含图 PDF XObject/
  坏图/缺资源/无引用不变）+ core resources 5 条单测 + desktop 3 条；无图样张 PDF sha 不变。
  已知残留：GUI 不展示资源/布局诊断（图没出来无提示）、含图文档编辑全量重排、多图导出受自研
  deflate 限制（≈91ms/图 release）、解码后内存无总量预算（R-37）。
- **T-077 页眉页脚 v1（TD-16，2026-12-13）**：新 `PageItem::Furniture(Block)` 通道 +
  `layout_with_furniture` 入口（默认 `layout()` 零行为变化）：页眉 9pt（奇=当前章名去编号、偶=书名，
  居中于页边距区）、页脚页码外侧（奇右偶左）、目录页印页眉不印页脚页码；Furniture 只在
  `Page.items`、不占版心高、不影响分页；PDF/SVG/HTML/GUI 四端渲染；R-11 门禁放行。
  证据：`tests/headers_footers.rs` 8 条（奇偶文本/页脚外侧/目录页/只在 items/不改变分页/无标题负控制/
  四端渲染/局部光栅一致）；默认样张三形态 sha 不变。**未接生产入口**（CLI/桌面仍调 `layout()`，
  R-37）；PDF 页眉为字形轮廓（不进文本层、不可搜索）；页眉 shaping 走 cmap 路径（无 kern/liga）。
- **内核鲁棒性加固（2026-12-13）**：新增 `tests/robustness_adversarial.rs` 17 条对抗性测试并修复 4 个真 bug：
  ① STORE 条目 CRC 从不校验（被篡改数据静默当正常文档）→ 现在 CRC 非 0 时校验，不符 MT-1001；
  ② 中央目录重复条目名 → 整份拒绝（同容器两种文档歧义）；③ `from_canonical` 不检查重复节点 id →
  MT-1002；④ 新增严格字节入口 `Tree::from_canonical_bytes`（非法 UTF-8 → MT-1002，不做有损替换）。
  覆盖：容器截断/坏 CRC/垃圾目录/重复条目/解压比与声称尺寸上界/`read_entry` 语义、canonical 五类畸形 +
  极端输入、13 种畸形 LayoutResult × 三格式导出 × 2 次确定性、整页/局部光栅、12 种畸形 PNG。
  已知残留：DEFLATE 条目 CRC 仍不校验（既有测试锁定，R-38）、调用点仍用 lossy UTF-8、
  `format_version 0` 被接受、canonical 无节点数上限、`read_entry` O(N²)。
- **T-017 图排版 v1（2026-12-13）**。
  新增 `layout_with_resources(tree, font, setup, &ResourceMap)` 入口（默认 `layout()` 不接资源、无 Figure
  文档零行为变化）：`Figure`（`text` = 资源名）→ `PageItem::Image`，按 **96dpi 定宽**
  （`px_w×25400/96` 整数）、等比缩放、超版心缩到版心宽、水平居中；`FigureCaption` 排在图下方、
  **间距 0.5 行**、9pt、编号入口下标签 `图 章-序`；图+题注放不下**整组下移不拆开**；
  **浮动面积上限 70%**（超 1 毫点 → 诊断 MT-2003 拒放图、题注照排；图+题注高于整页 → Err MT-2003）；
  缺资源 → 诊断 MT-4001 不 panic、不静默。证据：`tests/figure.rs` 6 条（rect 内容等式/题注同页 0.5 行/
  70% 边界/缺资源/无图零变化/整组下移）+ 无 Figure 样张三形态 sha 逐字节不变。性能：60 图+正文
  27 页排版 11.56ms（release）。已知残留：**CLI/desktop 未把 `.mta` 的 `resources/**` 喂给
  `layout_with_resources`**（布局侧入口已交付、还不能算"软件支持插图"，R-35）；图目录 FigureList 未做；
  表题未做。
- **T-056 性能门禁化（2026-12-13）**。
  新增 `tools/gate-perf.sh`：跑 `matia-cli bench --size 100 --rounds 5`，用 `page-layout` 与
  `export-pdf` 两行实测 ms/页判定 D-20 阈值（各 **≤30ms/页**；page-layout 取 `budget::PAGE_LAYOUT`），
  退出码 0 过 / 1 超限（点名项）/ 2 测不出来；新增 `tools/fixtures/perf-gate-negative.sh` 负控制
  （真绿 / 强制 1ms 必红且点名 / 边界 0 与实测+1 / 复原绿无残留 / 红由强制阈值决定 / 字体缺失 exit 2），
  已接入 `make gates`（**20 → 22 步**）。实测 page-layout 4–5ms/页、export-pdf 6–7ms/页（余量 4–5×）。
  已知残留：`matia bench` 自合成语料约 639 字形/页，低于 S-07 的 ≥1500 密度下限（密度一半仍靠
  `tools/measure-perf.py`，未接 gates，R-36）；绝对阈值不跨机（只在基准机/开发机接）。
- **R-33 生成块文本层 100% 收尾（2026-12-13）**。
  表格行块/目录行/页码/脚注区块现在都携带 `Block.text`：表格块 = 行内单元格文本空格连接（行间无分隔符、
  空单元格跳过）、目录块 = 条目（编号+全角空格+标题）+页码标签、页码块 = 页标签、注区块 = 编号+注文。
  PDF 文本层对含表/目录/脚注文档也 100% 序列保真（旧字形反推在 5 页夹具上丢 102B 表格列间空格，现全部找回）。
  证据：`tests/pdf_text_100.rs` 7 条（生成块口径/含表目录序列/注区序列/无生成块文档三形态 sha 不变）。
  已知残留：源文本自带行首空白仍会丢（T-073 通道方向性）、TOC 多行条目未钉测试、RTL 仍旧路径（T-41）。
- **GUI 光栅器画 `PageItem::Image`（R-34①，2026-12-13）**。
  `raster.rs` 整页与局部矩形路径都按页内 rect 绘制解码图像（最近邻缩放、整数灰度公式、
  alpha 整数混白；`max` 合成与字形/线一致）；局部 == 整页逐字节、无图页零变化、Image+Rule+文字混排
  像素越界为 0。证据：`tests/raster_image.rs` 4 条 + 无图指纹由既有 `raster_rule` 守护。
  已知残留：GUI 预览仍是灰度（`RasterImage` 仅有 gray 通道）、大图 debug ~50ms/页（release 未测）、
  图与文字真正重叠的合成语义未钉（R-34）。
- **命令面板按命令级 `when` 过滤（R-28 收口，2026-12-13）**。
  `PluginCommandTable` 暴露 `when_satisfied`/`visible_commands`（复用 `eval_when`）；桌面命令面板候选
  对插件命令按当前上下文过滤（`when=false` 隐藏），与菜单/工具栏共用同一个 `plugin_when_context()`；
  内置 230 条与已实现 2 条不变。证据：presenter `test_plugin_command_table_when_evaluation` +
  desktop `test_palette_filters_plugin_commands_by_when`/`test_palette_keeps_builtin_commands`
  （含"菜单==面板"同上下文断言）；过滤开销 ~5.4µs/次。已知残留：ArkTS 侧 when 未接（R-28）。
- **T-072 自动编号默认启用（D-21，2026-12-13）**。
  默认 `layout()`（含 `layout_with_toc_report`/门面 `layout_tree`/编辑缓存/`layout_blocks`/`layout_slides`）
  现在走编号路径：Heading `1 / 1.2 / 1.2.3`、图/表按章编号、CrossRef 解析默认生效。
  **明确基线变更**：样张三形态字节变化（PDF `175883f9…`/169150B、SVG `2157bec7…`、HTML `9965415a…`），
  字形 4843→4844（标题多编号字形），页数 3 不变；A-10 1568→1573；`raster_rule` 像素指纹按新行为重采一次
  （判据未放宽）。有据更新：`props_channel`/`toc`/`numbering`/`render_outlines`/cli/ffi 等测试期望。
  顺带修编号入口暴露的 O(n²)（CrossRef 父节点预计算）：B1 846 块增量重排 21ms→3ms（16ms 预算内）。
- **T-073 S-19 文本层 100% + 书签标题按块文本（D-21，2026-12-13）**。
  `LayoutResult` 通道：`Block.text` 携带源文本（跨页片段各带完整文本、生成块为空串；ADR-0024 Proposed）；
  PDF `/Outlines` 标题改用块文本（空格/连字多码点不丢，UTF-16BE+BOM 规则不变）；ToUnicode 支持多码点簇、
  空白回填到前一簇末字形，`pdf_size` 码数不变量保持。证据：`test_block_text_channel_is_source_text`、
  `test_pdf_outlines_title_from_block_text`（负控制证明旧字形反推会丢 `office flow` 空格与 `ffi/fl`）、
  `test_text_layer_sequence_roundtrip_100pct`（中英混排+连字，抽取序列逐字节相等、空格 171 个不丢）。
  已知残留：表格/目录/页码/注区等生成块仍走字形反推（其内部空格可能丢，R-33）、RTL 簇序回旧路径。
- **GUI 光栅器画表格框线（R-29①，2026-12-13）**。
  `raster.rs` 整页与局部矩形光栅化都消费 `PageItem::Rule`（与 PDF/SVG/HTML 同几何口径；线宽 round 到整数像素、
  保底 1px、不做抗锯齿）；局部结果与整页逐字节相同；items 为空时像素零变化（ink 各档/灰度总和/FNV-1a64 指纹基线）。
  证据：`tests/raster_rule.rs` 4 条；无头 GUI 三线表截图 `progress/assets/2026-12-13-batch14-table-gui.png`。
  已知残留：`PageItem::Image` GUI 仍不画（R-30）、真窗口 GPU 未人眼验证（R-34）。
- **插件 when 谓词求值 + 菜单/工具栏按上下文过滤（R-28③，2026-12-13）**。
  复用 T-064 的 `parse_when` AST，新增纯函数求值（三种单谓词，未知形态 false，不 eval 代码）；桌面插件菜单
  `when=false` **隐藏**、工具栏按钮**灰显禁用**（spec §4.3 口径）；上下文取自当前光标节点 kind/文档 kind 集合/
  当前导出格式 pdf。证据：presenter `when_eval` 3 条 + desktop `test_plugin_menu_when_filters_by_context`；
  每帧菜单过滤 ~10.7µs（无 when 时零开销）。已知残留：命令面板未按命令级 when 过滤、ArkTS 侧未接（R-28）。
- **T-075 图像管线 v1：PNG 解码 + `PageItem::Image` + 三格式渲染（D-21/S-21，2026-12-13）**。
  workspace 引入纯 Rust `png` 依赖；新增 `doc/resources.rs`：`decode_png` 支持 8-bit RGB/RGBA/灰度/灰度+alpha
  （统一转 RGBA），限制输入 ≤8 MiB、单边 ≤4096px、RGBA ≤64 MiB，非法/超限返回明确 `MatiaError`（不 panic）。
  `PageItem::Image` 新变体（解码像素 `Arc` + px 尺寸 + 页内 rect，Clone/PartialEq/Eq 可派生）；渲染：
  PDF image XObject（DeviceRGB + FlateDecode + 精确 `cm /ImN Do` ImageMatrix，Type0/Type3 两路径同批）、
  SVG `<image>` data URI、HTML `<img>` data URI；R-11 门禁 v2：Image/Rule 放行、Text/TableSlice 仍 MT-4001。
  证据：`tests/image_pipeline.rs` 5 条（解码逐像素、XObject 算子精确、SVG/HTML 像素同源、错误路径、
  无图样张三形态 sha 逐字节不变）。实测：1024² RGBA 解码 10.48ms、PDF 导出 +117.8ms（既有自研 deflate 26MB/s）、
  SVG +12ms、HTML +10.3ms（release）。已知残留：排版侧未构造 Image（Figure 放置下一批，R-30）、
  PDF alpha 丢弃（无 /SMask）、大图压缩慢（可换 flate2/预压缩流）、有图文档无视觉基线。
- **T-074 pyo3 可行性 spike + ADR-0023（D-21/S-20，2026-12-13）**。
  `spike/pyo3/`（独立 workspace，不进生产面）：pyo3 0.29.3 嵌入 CPython 3.14.2 跑通（`sys.version`、
  `1+1`、`#[pyfunction]` 调用、exit 0，macOS 动态链接 libpython）；debug 冷构建 64.39s、release 42.72s，
  产物 release 478 KiB，依赖 14 个；许可链 13/14 命中现有 deny 白名单，`target-lexicon` 需加
  `Apache-2.0 WITH LLVM-exception`；crate 根 `deny(unsafe_code)` 可行（宏面在 /tmp 副本用更严
  forbid 亦过，负控制有效）。产出 `docs/adr/0023-pyo3-feasibility.md`（Status: Proposed，
  **建议接桌面 Tier A**）与 `docs/dev/pyo3-spike-report.md`。已知残留：CPython 随应用分发方案未定
  （当前绝对路径不可分发）、cargo-deny 未安装（许可为静态核对）、GIL 并发/超时未测、Tier B 门控未交叉编译（R-31）。
- **T-076 纯文字界面按钮 + 表格 span 拒绝（D-21，2026-12-13）**。
  活动栏/工具栏按钮由 emoji/中文字形改为**纯文字标签**（无图标资产依赖，消除豆腐块；点击语义/持久化/
  6 区布局不变；smoke PASS）。表格合并单元格按 D-21 **拒绝并报错**：`features_required=["table.span"]`
  → MT-1005；content.canonical 带 `colspan`（v4 props 只允许 6 字段）→ `Tree::from_canonical` 拒绝，
  不静默丢列；负控制：普通 Table 正常加载。证据：desktop 69 条测试、`tests/span_reject.rs` 3 条。
- **三线表框线：layout 产 `PageItem::Rule`（D-20 第 15 条 / R-17 第一部分，2026-12-13）**。
  表格排版为三条线画框：每页表片**顶线**（跨页续片也画）+ **表头行下线**（含重印表头）+ 仅**结束片底线**；
  线宽常量 `TABLE_RULE_THICKNESS = 1000` 毫点（1pt，集中一处）；线厚计入分页 cursor（不覆盖行内容），
  `PageItem::Rule` 走上一批已打通的 PDF/SVG/HTML 渲染通道真画出来。证据：`table_split` 10 条
  （新增三线表 3 条：逐页 Rule 内容等式/不覆盖行/无表文档零 items；T4 原「items 必须为空」升级为
  「只允许 Rule 变体」）；无表文档样张三形态 sha 逐字节不变；b1 全书排版耗时在噪声内、页数 81 不变；
  60 行跨 2 页表 → 5 条 Rule 且 PDF 描边段数 == 5。**跨任务改动（已批准）**：`numbering.rs` 的
  T-071 断言随三线表语义有据更新；`desktop/engine.rs` 局部重绘守卫从「items 非空→整页」精确化为
  「items 变化→整页」（items 逐字段相同则局部重绘像素正确）。已知残留：桌面 GUI 光栅器仍不消费
  `Page.items`（GUI 暂看不到三线，导出正常）；表头加粗/行高 1.5/题注未做；续页表头放不下时不重印。
- **插件 UI 渲染第三阶段：工具栏按钮 + 菜单 slot 锚点/order 排序（2026-12-13）**。
  插件 `[ui] toolbar` 按钮渲染到菜单栏下方横向工具栏（无新 region id；无插件时整行不画/零高度；
  label i18n 解析、点击与插件菜单同一执行入口）；插件菜单项按 `slot` 分派到宿主 file/edit/insert/view
  菜单，未知 slot 入兜底「插件」菜单；同菜单内按 `order` 升序**稳定**排序（同 order 按插件发现序）。
  证据：desktop 68 条测试（新增 2 条 + 2 条旧口径有据更新：UI 工具栏内容等式/点击提示、slot 映射与
  稳定排序、禁用同步）；无插件 smoke `ui ink=44850` 与改前相同、样张三形态 sha 不变；
  20 插件包（30 菜单/20 按钮）每帧工具栏数据收集 15µs、无插件路径 74ns。已知残留：tools/help
  宿主菜单未建（留兜底）、icon 仍只显示 label、`when` 未求值、无 E2E 点击、多插件帧开销线性（R-28）。
- **T-071 自动编号 + 交叉引用（TD-18 收口，2026-12-13）**。
  新增编号入口（`layout_numbered` / `layout_with_diagnostics`，`layout()` 默认路径不变）：
  Heading 编号 `1 / 1.2 / 1.2.3`（显示 = 编号 + 全角空格 + 标题）、图/表按章编号
  `图 {章}-{序}` / `表 {章}-{序}`（章前对象章号 0、题注 9pt）；`CrossRef` 节点 `node.text` = 目标 id，
  解析为行内标签文本（Heading→编号、图/表→标签），悬空/重复目标记 `LayoutDiagnostic` 不 panic、
  原文保留。编号是**派生量**（Tree 前后 `to_canonical()` 逐字节相同，重排自动重算）。
  证据：`tests/numbering.rs` 5 条（逐级连续/0 悬空/改序同步/无编号对象零变化/TOC 一致）+
  `known-missing` 删 TD-18 三行（9→4 条：仅剩 TD-16/17）；样张三形态 sha 不变。
  已知残留：`layout()` 默认未接编号（props_channel/TOC 既有断言需同批改，R-27）、编辑层未接编号入口、
  引用标签可被行内断行、b1 未实测。
- **PageItem::Rule 渲染通道 v1（R-11 收口第一步，2026-12-13）**。
  三个内置导出器真正渲染 `PageItem::Rule`：PDF 在每页 `/Contents [正文流 规则流]` 追加
  `q 0 0 0 RG {w} w {x0} {y} m {x1} {y} l S Q`（坐标经 `layout::page_point` + `to_pdf_space`，
  两条页对象 Type0/Type3 同批）；SVG 追加 `<line>`；HTML 追加绝对定位 rule div；
  R-11 门禁从"任何非空 items 都拒"改为**按变体判定**（Rule 渲染；`Text`/`TableSlice` 仍 MT-4001
  且文案点名变体）。证据：`render` 3 条新测试（三格式手算几何逐字符、Rule 不改文本层、越界不 panic）
  + `test_render_rejects_unrenderable_page_items` 语义升级；items 空时样张三形态 sha 不变、
  10 条 Rule 导出增量 <0.02ms。这为注区分隔线/三线表框线（R-23/R-17）铺好渲染通道。
- **插件 UI 渲染第二阶段：`[ui]` 菜单 + 启用/禁用热更新（2026-12-13）**。
  桌面菜单栏新增顶层「插件」菜单（按插件发现序→描述符序平铺；label i18n：当前语言→主标签→en→
  `"*"`→id；插件命令点击走既有 `"插件运行时未接入（S-20）"` 提示、内置命令走既有执行入口）；
  「已安装插件」子菜单可勾选启用/禁用（`ui.conf` 写 `plugins_disabled=`，无禁用时字节不变），
  禁用立即同步菜单/命令面板/主题，已选插件主题立即回退内置 light；「重新加载插件」重新发现目录
  （1 包 ~0.55ms）。证据：desktop 66 条测试（新增 3 条：菜单渲染内容等式/禁用回退主题/reload 发现新插件）。
  已知残留：工具栏按钮未渲染、菜单 slot 锚点/order 排序未做、`when` 未求值、禁用名单不 prune（R-28）。
- **T-015 表格布局 + 跨页表（2026-12-13）**。
  新增 `layout/table.rs`：`Table` 节点 → 表盒（列宽先 max-内容、超出按比例压到版心、
  余量按列均分且 `Σwidths == 可用宽`；行高 = max 单元格行高）；**行块策略**接线
  `layout.rs/build.rs/stack.rs`：每个表行进入 `Block.lines`（三渲染器零改动、PDF 文本层自动含
  单元格文本），跨页切点用 `table_split_allowed(..., MIN_SIDE=2)`（总行数 <4 整表下移；整表高于
  整页按页容量硬切，不 panic/不产空页），续页**重印表头**（≥2 行时第一行）。
  `page/mod.rs` 补 `test_table_span_min_rows` 全枚举内容等式并删 allowlist；
  `doc/mod.rs` 按 **TD-12 先测后准入**：`test_table_cell_text_in_pdf_text_layer` 绿后才把
  `SUPPORTED_FEATURES` 改为 `&["table"]`。证据：`tests/table_split.rs` 7 条（T1 行覆盖完整 /
  T2 片不越界 / T3 合法切点 / T4 表头不重复 / 表头重印 / PDF 文本层 / 含表格增量==全量）+
  72 行×4 列 demo 导出 2 页、`pdftotext` 第 2 页首行是重印表头、`学生` 命中 71 次（内容行不重复）。
  无表格文档三形态 sha 逐字节不变。**v1 明确不做**：`colspan/rowspan`（会被接受但按独立单元格排版，
  属已知缺口 R-17）、caption/note、单元格内换行、表框线、表格单元格编辑（不在 DocMap/选区/增量寻址）。
- **打字体感收尾：`repaint_page` 局部重绘（2026-12-13）**。
  `raster.rs` 新增 `rasterize_rect`（只画与矩形相交的行/字形，返回子画布；**局部结果 == 整页
  同区域逐字节相同**）；`engine.rs` 新增 `dirty_pages()/dirty_rect_on_page()`（新旧 `LayoutResult`
  行级差分，页数/块集合/Page.items/页面设置变化 → None 不猜）；`app.rs` 在"仅文本变化 + 页不变 +
  脏矩形 ≤ 页面 35%"时用 `TextureHandle::set_partial` 局部上传，否则回退整页；新增会话级
  `GlyphCache`（跨帧/跨编辑复用字形位图）。实测 b1 改 1 字：**重排+光栅化+上传 合计
  debug 4.04ms / release 80µs**（改前整页 ~90ms），上传面积 8.0%。证据：desktop 55 条测试
  （新增 4 条：局部==整页逐字节、局部上传 + 像素范围、页变化回退、性能预算）。
  `--smoke-test` PASS、样张三形态 sha 不变。已知残留：长段落整段重排时脏矩形 >35% 会回退整页
  （设计如此）；字体墨迹超出 `2×(ascent+descent)` 的理论漏像素风险由端到端校验兜住（R-18）。
- **插件 UI 描述符第一阶段（T-V2 前置，2026-12-13）**。
  新增 `presenter/ui_desc.rs`：`ThemeContribution/MenuItem/ToolbarButton/UiContribution` 类型、
  12 个 token 名（与 desktop `ui_theme` 逐字一致）、`Rgba` 严格颜色解析（`#RGB/#RRGGBB/#RRGGBBAA`）、
  **手写最小 JSON 子集解析器**（无新依赖；重复键/浮点/控制字符/代理对外全拒）、严格校验器
  （未知字段/token/icon/命令 id/锚点 → 拒；§2.3 长度条数上限；`when` **复用 T-064 的
  `plugin_cmds::parse_when`**）、主题合并（只覆盖不删除）；错误码 MT-7001/7003/7025。
  证据：presenter 11 条测试（token 白名单/合并顺序/命令/icon/when 复用/上限/未知字段/错误码/
  锚点/授权/JSON 严格性）。已知边界：manifest `[ui]` 文件读取与渲染器（T-V2）未接；
  `MT-7025` 未进 `engine-capability-spec §9.5` 单一真源；token 名字两处真源有漂移风险（R-19）。
- **T-V1：桌面壳主题系统 + VS Code 式六区布局 + 命令面板（S-16/S-17/D-18/D-20，2026-12-13）**。
  新增 `desktop/ui_theme.rs`（12 个语义 token、亮/暗两套内置主题、`~/.config/matia/ui.conf`
  手写持久化、颜色解析严格校验）与 `desktop/palette.rs`（命令面板状态机 + 过滤/执行/Esc）；
  `app.rs` 改为 **6 区布局**：菜单栏 / 活动栏（4 按钮）/ 侧栏（大纲 + 页面参数，Ctrl/Cmd+B 折叠）/
  画布 / 底部面板（默认隐藏，Ctrl/Cmd+J）/ 状态栏；折叠与主题立即写回配置。光标/选区颜色
  改从主题 token 取（`ui.caret`/`ui.selection`），**值不变时纸面像素不变**（负控制测试钉住：
  `tex_key`/墨像素数/`LayoutResult`/`layout_ms` 切换前后全相等）。证据：`cargo test -p matia-desktop`
  **51 passed**（新增 10 条：12 token 逐值、持久化 roundtrip、6 区可见性、活动栏 dispatch、
  面板过滤/执行/快捷键、主题切换不重光栅化）；`--smoke-test` PASS、样张三形态 sha 与改前相同。
  已知残留：活动栏图标用 emoji/CJK 字形（无头 PNG 里显示豆腐块，需图标资产决策）；
  真实窗口（GPU/输入法焦点）未人工验证；`smoke.rs` 的 R1–R5 标签未同步（不在改权范围）。
- **T-068：`matia.compute` 能力下沉（Tier B 数据加工的唯一宿主侧替代物，2026-12-13）**。
  新增 `core/compute/`：`select`（Selector AND 语义，回 id 列表）、`sum_by`/`group_by`
  （只取既有 `NodeProps` 的 6 个数字字段，不新造属性通道）、`sort_by`（全序：值→id，稳定确定）、
  `dedup_texts`、`array`（sum/min/max/mean_floor/prefix_sums，整数地板除）、`matrix`
  （mat_mul/transpose，形状非法 → None 不 panic）；**全整数、i128 中间量 + 溢出饱和、零浮点、
  零新依赖**。插件只拿结果（id 列表 / 两个整数 / `BTreeMap<String,Stat>` / `(文本,次数)` 列表），
  `&Tree` 只在宿主内部；`TransferStats::add` 供 T-069 RPC 层按钩子记搬运量，compute 自身
  `copied_nodes == 0`。证据：`tests/compute.rs` 8 条（聚合/分组/排序/去重/数组/矩阵与独立复算
  逐值相等、只读前后 canonical 逐字节相同、2000 节点大树上输出规模与 n 无关）。
- **T-032 + T-E9：测量口径双门禁 + edit/ 纳入 R1/R6 扫描（2026-12-13）**。
  ① `matia bench` 现在输出 **`page-layout` 与 `export-pdf` 两行**（各自中位 ms/页；`export-pdf`
  按 100 页外推与 `budget::EXPORT_PDF` 比较；既有预算判定/exit 语义不变）。实测：page-layout
  **4–5 ms/页**、export-pdf **7–8 ms/页**（上限 30 ms/页 / 100 页 10 s）。② `gate-g6-typeset.sh`
  增加 `单页字节数` 度量行：**> 120000 B → 门红**（实测 7193 B/页），并新增
  `tools/fixtures/g6-negative.sh` 五步负控制（真绿 / 强制 120001 必红且点名 / 120000 边界绿 /
  复原绿无残留 / 红由钩子决定）。③ **T-E9**：`R1_SCAN_DIRS` 加 `edit`、`R6_SCAN_ROOTS` 加
  `crates/matia-core/src/edit/**/*.rs`；`r1-float` 负控制加"扫描表必须有 edit"回归锁与
  edit/ 注入 float / y 翻转的能红能绿证明（`edit_view.rs` 因 3 处合法坐标比较会误报，未纳入 R6，
  理由写在检测器注释）。④ **`make gates` 接入 `g6-negative.sh`：19 步 → 20 步**（收据格式相应为
  `gates=20/20`）。
- **T-E7 增量重排 + 剪贴板接线（2026-12-13）**。
  `edit/layout_cache.rs`：会话级 `LayoutCache`（保住 pass 1 的 `BuiltBlock` + 检查点续跑 +
  `DirtySet` 脏块标记，块消失/结构编辑自动升级全量）；`shape/cache.rs`：`ShapeKey`
  shaping 缓存（32 MiB、按字形数 LRU、无清空接口）。desktop：`ShellEngine` 持有缓存、
  `relayout_dirty` 走增量；**剪贴板 Ctrl/Cmd+C/X/V** 接线（复制=选区文本、剪切=复制+删除、
  粘贴=caret 处插入；与文本编辑共用同一 `Patch`/undo 通道）。证据：`tests/incremental_relayout.rs`
  4 条（**200 组随机编辑增量 == 全量逐字段**、rebuilt_blocks==1、升级路径、b1 全书改 1 字
  **≤16ms 阈值未放宽**）+ desktop 4 条剪贴板/脏块测试 + engine 级
  `test_relayout_dirty_uses_incremental_cache`。实测（b1 816 块/74 页改 1 字）：
  **debug 1 ms / release <1 ms**（改前全量 debug ~1.5 s / release 86 ms）；pass-2 重放 1 块。
  样张三形态 sha 逐字节不变。已知未做：全量入口仍拷字体（需改 `layout_blocks` 公开签名，留 T-24）、
  `repaint_page` 局部重绘未做（无头 E2E 预算未测）。
- **T-066 插件文档 API：NodeView + 27 个 `doc.*` + Tier B 三档 + `LayoutHooks`（2026-12-13）**。
  新增 `presenter/plugin_api.rs`（约 2000 行）：只读 `NodeView`（无借用字段，H4 由静态测试守）、
  `GrantSet` 默认拒绝（MT-7003）、`DocumentApi` 端口 + 宿主实现（Tree/Node 引用只在 impl 内）、
  **27 个 `doc.*` 全部实现**（只读 12 / 遍历 3 / 写入 9 / 事务 3），写入一次 = 一个
  `Patch(PatchSource::Plugin(id))`（可进 T-065 插件撤销桶，撤销后 canonical 逐字节回改前）；
  Tier B 三档：`walk`/`select`/`text(deep=true)` 直接 MT-7034、`children`/`siblings`/`insert_many`
  累计 > `TIER_B_NODE_LIMIT=128` 即拒；`LayoutHooks::after_layout` 只回注解、签名上无法改几何。
  证据：presenter 11 条集成测试（Tier B 拒绝、H4 静态扫描、hook 不改几何、权限、撤销、
  128/129 边界、预算累计、27 方法往返、选区往返、常量钉值、块级属性保留）。
  已知偏离：Tier B 的 `select/walk` 比规格更严（整方法拒，等 T-068 宿主侧选择器）；
  属性通道按 §3.13 返回 MT-7012 降级；结构编辑+位置 diff 的撤销不收敛属 §3.14 既有缺口。
- **S-03/S-07 测量装置（2026-12-13）**。
  新增 `bench/perf-corpus/gen.py`（20 页高密度语料，实测 **1584 字形/页 ≥ D-20 下限 1500**，
  种子可复现）、`tools/measure-perf.py`（输出 layout/export-pdf ms/页 + 字形密度 + 机器信息，
  密度 <1500 直接 exit≠0）、`tools/pixel-regress.sh`（S-03 口径：100dpi 灰度 + 裁到版心 +
  调现有 `pixel-diff.py`，同图 PASS 20/20、整页右移 3px FAIL 20/20）、负控制
  `tools/fixtures/perf-measure-negative.sh`（高密度绿/注入低密度必红/逐字节复原必绿/坏参数必红）
  与口径文档 `docs/dev/perf-measurement.md`。实测：layout(typeset 含三导出) 27.64 ms/页、
  export-pdf(build 含排版) 19.84 ms/页；**未接入 `make gates`**（不改 Makefile，接入属 T-032/T-056）。
- **编辑手感补齐：选区高亮 / 双击三击 / 退格删除 / Up-Down 保列 / 滚动跟随（T-E6 未覆盖项，2026-12-13）**。
  core：`selection_rects`（按页分组、逐行求交，矩形面积和 == 簇盒面积和，跨页 page 集合 {0,1}）、
  `CaretMove`/`move_caret`（10 个变体；↑/↓ 保列，§3.7）；desktop：双击选词、三击选段、
  Shift+点击扩展、左键拖选、**Backspace/Delete**（有选区删选区、无选区删字，走同一 Patch/undo）、
  Up/Down/Home/End/Word 键、Ctrl/Cmd+A、滚动跟随光标页；选区高亮为矢量叠层（15% 强调色占位，
  **不进纹理/PDF**，拖选不触发重光栅化）。证据：core `selection` 11 条 / `caret` 6 条、
  desktop 36 条（含 `test_selection_rects_cover_exactly`、`test_caret_arrow_down_keeps_column`、
  `test_double_click_selects_word`、`test_backspace_deletes_char_or_selection`、
  `test_drag_select_does_not_rerasterize`、`test_keyboard_follows_caret_page`）；smoke PASS。
  性能（debug）：全选 `selection_rects` ≈ 62.7 µs/帧、`caret_rect` ≈ 1.2 µs/帧；仍为全量重排
  （T-E7）与整页重光栅化。已知未做：拖出页面不自动翻页、100 页级全选叠层无按页缓存。
- **T-009 分页回滚事务化：PageMark + RetreatBudget + 硬切兜底（TD-23 结构保证，2026-12-13）**。
  `PageMark` 五项快照（`plan_len`/`cursor_y`/`pc`/`frag_start`/`bi`）全还；
  `RetreatBudget` 每块撤回额度 1 次（字面 `open_page()` 清空会让 3/2 容量永远退到闸 2、
  额度形同虚设 → 改为块级跨页累计、正常换页 `reset()`，已备案）；额度耗尽走硬切（返回 `Ok`、
  内容守恒、片段 1 行是可机检签名），P0 病态输入仍在 ~10ms 内报既有 `MT-2002` 逐字文案；
  `PageCursor` 成为唯一游标观察点（E-6：`open_page` 清 `frag_lines`）。
  **零行为变化**：样张三形态 sha 与改前完全相同（`a0b20265…`/`294ff18f…`/`53dfe105…`）、
  I2 摘要不变、b1 压力书 14 项仍全过。**规格验收句自相矛盾已备案**：原文要求
  `pages.len()==2` 且无 1 行片段，而 3 行 / 2 行容量只能是 2+1 或 1+2；唯一"整块"落页要允许
  块溢出，会改红既有 P0 契约 → 实际按"终止性 + P0 契约 + 硬切测试"落地（见 `page.verify.md`）。
  证据：`tests/rollback_termination.rs` 2 条 + `page_overflow.rs` 新增 1 条 + 原 4 条仍绿。
- **T-065 插件撤销分桶：`PatchSource::Plugin` + 精确来源比较 + 全局 seq 跨桶撤销（O2，2026-12-13）**。
  `UndoStack` 改为 Human/AI 桶 + `BTreeMap<plugin_id, bucket>`；`mergeable` 从 `discriminant`
  改为**精确来源比较**（两个插件不再误合并；不同 AI 模型也不合并）；每条 patch 带内部全局 seq，
  `undo_last_any` 取各桶顶 seq 最大者（跨来源 O2 顺序由测试钉住）；`redo_any` 按来源回原桶。
  既有 7 条 human/ai undo 测试逐条仍绿、签名与预算行为不变。**公开面**：新增 fn 暂为
  `pub(crate)` + 独立 impl 块 `#[allow(dead_code)]`（T-066 接线后删除；不碰共享 allowlist 文件），
  `tools/api-surface.txt` 按 R8 实际口径登记（R8 把 `pub(crate) fn` 也计入，见 R-08 注）。
  证据：`undo.rs` 新增 4 条（`test_undo_does_not_merge_across_plugins` /
  `test_undo_global_order_across_sources` / `test_undo_merge_requires_exact_source` /
  `test_redo_routes_patch_back_to_own_bucket`）。
- **T-E6：IME + 编辑闭环 —— 里程碑"能打字"打通（2026-12-13）**。
  新增 `matia-core/edit/preedit.rs`（预编辑串按版心宽断行、遵守禁则）与
  `matia-desktop/editor.rs`（编辑状态机：Tree 真值 + `DocMap` + `Selection` + `UndoStack` +
  `caret` + 预编辑串）。事件链路：点击 → `hit_test_mapped` → `DocMap::caret_at` → 插入点
  （D-15 空白吸附）；键盘 Left/Right/Home/End/Shift+方向；**IME**：`Preedit` 画在光标处、
  `Commit` 插入文本（Preedit 存在时忽略 `Event::Text`，同帧不双计）、`output.ime` 锚定候选窗；
  一次改动 = 一个 `Patch`（`PatchSource::Human`）+ 一步撤销（Ctrl/Cmd+Z、Shift+Ctrl/Cmd+Z），
  撤销用 `apply_patch` 回放，**Tree 逐字段回到改前**；改动后全量 `ShellEngine::relayout`
  （代码注释标好 T-E7 的一行切换点）+ 重光栅化。证据：core `tests/preedit.rs` 3 条 +
  desktop 28 条（含 `test_ime_commit_roundtrip`、`test_ime_does_not_double_count_text_event`、
  `test_click_sets_caret_via_hit_test`、端到端无头 `test_app_ime_commit_roundtrip_headless`）；
  `cargo run -p matia-desktop -- --smoke-test` PASS。性能（debug，A-10 2 页）：一次上屏
  ≈ **102.8 ms**（编辑器 0.06 ms + 全量重排 12.5 ms + 整页重光栅化 90.3 ms）——这是
  T-E7 之前的降级路径，正确性优先。**本轮明确未做**：选区高亮绘制、双击/三击/Shift+点击
  交互接线、Backspace/Delete、Up/Down 视觉行移动、滚动跟随（见报告与 `edit.verify.md`）。
  产物字节不变（编辑态不进导出）。
- **T-008：盒的和类型（P3 通道）——表格/图/目录的共同前置（2026-12-13）**。
  `layout.rs` 新增 `PageItem`（`Page.items`，只增字段）、`Footprint` trait、
  `BuiltItem`/`FixedBox`/`TableBox` 和类型；`build.rs` 新增 `build_flows`（`build_blocks`
  内部转调）；`stack.rs` 新增 `stack_items`（`stack_blocks` 内部转调）与 `PageCursor`
  （`page_empty`/`has_content`/`frag_lines`/`advance_block_tail` 等）。**I2 黄金判据实测**：
  改前后 `sample.sh` 的 PDF/SVG/HTML 三份 sha256 **逐字节相同**（`a0b20265…`/`294ff18f…`/
  `53dfe105…`），两份二进制导出产物也相同；`LayoutResult` 规范串摘要
  `0xafde_d0b8_2943_edd6` 与改前一致。证据：`tests/two_pass_identity.rs` 1 条、
  `tests/page_fill.rs` 2 条、build/stack 转发与 Footprint 契约单测。
  已知缺口：`PageItem` 非空时渲染器的 MT-4001 门禁未做（R-11）；`FixedPayload` 的
  Image/Math 变体延后（等 T-017/T-018）。
- **T-064 + R-09：插件命令描述符下沉 + 动态命令表（2026-12-13）**。
  按依赖方向把插件命令/UI 描述符从 `matia-plugin` 下沉到 `matia-presenter`
  （`plugin_desc.rs`），`matia-plugin` 单向依赖 presenter（`grep matia_plugin presenter/src`
  = 0）；新增 `presenter/plugin_cmds.rs`：`PluginCommandTable`（注册/卸载/查询/枚举）、
  命令 id 形状校验、`when` 声明式谓词解析（AST，非 eval；合法 9 例 / 非法 12 例逐个拒绝）、
  标题 locale 回落链。**内置 230 条命令零污染**：`commands.rs` 0 行改动、
  `COMMAND_COUNT=230` 不变、内置表与插件表为两张独立表（同指针断言）。
  证据：presenter 9 单测 + 7 集成、matia-plugin 12 条（原 10 条仍绿）。
- **文档：前 50 条命令候选表 + ADR-0022 插件 UI 扩展点 + 规格（2026-12-13）**。
  `docs/dev/command-catalog-50.md`（50 条候选：id/中文标题/双列快捷键/现状；
  D-08 落地方式与 7 个待确认点）；`docs/adr/0022-plugin-ui-extension.md`（声明式 UI 扩展：
  插件只交数据、宿主渲染，H4 逐面映射，自绘 UI 留 M2，权限沿用现有 `ui.menu`）；
  `docs/dev/plugin-ui-extension.md`（菜单/工具栏/主题描述符字段表、校验、权限生命周期、
  Tier B 限制、16 条待实现测试清单）。
- **T-E4：选区（跨块/跨页复制与删除）+ 双击分词（2026-12-13）**。
  填 `edit/selection.rs`/`edit/word.rs`：`Selection{anchor,focus}`、`selection_range`、
  `selection_text`、`delete_selection`（只在 `Node.text` 上切片，聚合块的合成 `' '` 跳过）、
  `WordClass`/`word_class`/`word_span_at`（D-20：中文/日文一字一选；拉丁数字同类连续段，
  内部允许 `'`/`-`；标点/空白各自成段；跨类必断）。证据：`tests/selection.rs` 9 条全绿——
  全选文本逐字符等于源文本、跨页选择/删除、反向选区、三击整块（聚合块到子节点边界）、
  6 组双击单元、删除+重插逐字节回到原树（含 561 组跨块反例）。**本轮不做 `selection_rects`**
  （依赖 T-E5 的 `caret_rect`，留下一波）。纯新增、产物字节不变。
- **T-E5：`caret_rect` + 光标矢量叠层（2026-12-13）**。
  `edit/caret.rs`：字节 → 块 → 簇 → 页内像素矩形（`RectPx`），页号由排版结果现算
  （`Caret` 不存页号）；`caret_blink` 530 ms（D-20）。桌面 `edit_view.rs` + `app.rs`：
  在画布纹理上用 egui 矢量叠层画光标（**D-20：2 逻辑像素**、居中加宽），**不进纹理、
  不进 PDF**，闪烁不触发重光栅化。证据：`tests/caret.rs` 5 条（簇起止矩形内容等式、
  字节单调、跨页片段、530ms 相位、空文档/坏 zoom 不 panic）+ `matia-desktop` 22 条
  （画布映射往返 ≤1 逻辑点）；`cargo run -p matia-desktop -- --smoke-test` PASS，
  截图核验光标 2 列 × 22 行（`progress/assets/2026-12-13-caret-overlay.png`）。
  选区高亮留到 T-E4/T-E5 合并后的下一波。
- **T-044 + T-047：标点挤压接线 + 空格分类宽度（排版质量 C-04 收口，2026-12-13）**。
  `line/mod.rs` 新增 `space_width`/`space_glue`/`compress_punctuation_runs`：U+3000=1em、
  U+0020=0.25em、U+2009=0.2em、NBSP 保留宽度但永不作为断点；连续**闭合类全角标点**
  （`。，、；：？！）〕］｝〉》」』】""''`）的串总宽 ≤1em（首 0.5em + 其后 0.25em），
  只改 `Token::adv`、字形/文本层不变（无内容丢失：字形数 4843 不变）。`compress_consecutive`
  成为生产调用者，`tools/dead-code-allowlist.txt` 删行（死代码 0）。**有意的排版行为变更**：
  样张 PDF `db457e18…/165 493 B → a0b20265…/165 489 B`、SVG `cce69b8d… → 294ff18f…`、
  HTML `02334787… → 53dfe105…`（17 处连续标点变窄、KP 断点前移）；`export_cache` 与
  `kinsoku_whitespace` 的金标已显式重 bless（旧→新逐条列在提交信息，断言一条没删、阈值没放宽）。
  证据：`tests/space_width.rs` 6 条（全角=1em 内容等式、挤压串 ≤1em 公开 API 复算、
  半角/ thin / TAB 同宽、NBSP 不断行）。
- **T-E2：`hit_test`（纯几何命中）——编辑层"点击 → 字节偏移"打通（2026-12-13）**。
  新增 `edit/hit.rs`（`Hit`/`hit_test`/`hit_test_mapped`/`hit_test_doc`）与 `edit/mod.rs` 的
  共享几何类型（`Px`/`Point2`/`ViewMap`/`layout_to_px`/`px_to_layout`，全部整数）。
  算法按编辑层规格 §2.3：L3→L1 整数反算 → 版心外判 → 纵向选行带（用 T-E1 的
  `Block.ascent/descent`）→ 行内按**簇**合并（连字/多字形簇/零宽附标都按簇吸附）→
  返回块内 UTF-8 字节偏移。证据：`crates/matia-core/tests/hit_test.rs` **21 条全绿**——
  主力 `test_hit_test_roundtrip_all_glyphs`（样张每个字形左右两点逐字形反查）、
  §2.4 的 14 条边界、缩放不变、坏 zoom 拒绝、L3↔L1 与 `page_point` 对拍（无损档 0 误差）、
  跨页片段行号累计、`hit_test_doc` 节点级合成。性能：debug 一次 `hit_test_mapped`
  ≈ **5.3 µs**（点击级，不在热路径）；不改任何产物字节。规格内三处自相矛盾已按
  "可实现 + 内容等式"裁定并记录在测试文件头（隙吸附 / 行末悬挂标点 / 多字形簇中心点判据）。
- **T-005：印刷级 PDF —— `/TrimBox` + `/Outlines` 书签树（C-08b / TD-19，2026-12-13）**。
  `/TrimBox`（= `/MediaBox`，语义独立）写在每条页对象；有标题时 `/Catalog` 挂
  `/Outlines` + `/PageMode /UseOutlines`，按 `Heading1/2/3` 建书签树（深度==level、
  `/Dest` 指标题所在页、非 ASCII `/Title` 用 UTF-16BE+BOM）。标题文本从标题块字形
  `ch` 按 `cluster_start` 去重重建——**已知限制**：空白在 KP 里是胶、不产字形 → 标题
  空格会丢；连字只取首码点（根治需把块文本/簇→文本映射放进 `LayoutResult`，记为 S-19）。
  证据：`crates/matia-core/tests/render_outlines.rs` 4 条（条目数/层级/Dest+Title、
  每页 TrimBox；自带 xref 对象读器只断言真实 PDF 字节，含负控制）。样张 PDF
  `165 103 → 165 493 B`（sha `efd2b678… → db457e18…`，+0.24%，新增对象）；
  `mutool show outline` 与 `pdfinfo -box` 双工具复核；`tools/known-missing.txt`
  删除 TD-19 三行。**`/Count` 口径修正**：按 PDF 32000-1 Table 152 根 `/Count` =
  全部可见条目总数（不是"顶层条目数"），`render.verify.md` 文案已同步。
- **T-063：插件引擎骨架 —— manifest + 权限 + 生命周期 + 双后端运行时端口（2026-12-13）**。
  新 crate `crates/matia-plugin`（约 2400 行，**零外部依赖**）：`PluginManifest` 全字段
  解析与校验（`runtime` 只认 python/wasm/dotnet/declarative，未知同义词拒）、7 个权限
  枚举 + 默认拒绝 + 宿主授权集合、`WorkerState` 生命周期转移表、`RuntimePort` trait
  （load/instantiate/call_hook/terminate）+ 两个 **Mock** 后端（Tier A/Tier B 各一，
  证明端口可替换）。证据：`tests/skeleton.rs` 10 条（含任务卡要求的 3 条：拒绝未知
  runtime、未授权拒绝、双后端启动；另有 manifest 全字段/坏 id/缺字段/未知权限、
  非法状态转移 MT-7007、Tier B fuel 预算的 Mock 形状）。**口径：这是骨架，不是
  "插件能用了"**——真实 CPython（pyo3）与 wasmi 后端、进程隔离、熔断退避都**未实现**
  （见 `docs/dev/spec-gaps.md` S-20）；不接任何生产路径，产物/性能零影响；R8 公开面 +41 行。
- **T-E1：排版元数据透传（编辑层所有后续任务的前置，2026-12-13）**。
  `GlyphBox` 新增 `cluster_start`/`cluster_end`（簇在**块文本**中的 UTF-8 字节区间，`u32`）——
  此前它只活在 `line::Token` 里，`place_line` 落点即丢，编辑层的 `hit_test` 拿不到字节偏移；
  `Block` 新增 `ascent`/`descent`/`pitch`（该块字号的 hhea 度量与行距）——`hit_test` 的
  签名里没有字体，没有这三项就无法把"点击的 y"归到某一行。两项都只是把 pass 1 已算好的值
  穿到 `LayoutResult`（渲染器不读）→ **产物字节不变、基线无需重 bless**。证据：
  `crates/matia-core/tests/edit_metadata.rs` 2 条全称内容等式（逐字形：簇区间是合法 UTF-8
  边界且非空、块文本在该区间的首字符逐字 == `GlyphBox.ch`、同行簇起点单调不减、块内
  **每个非空白字节都被某个簇覆盖**；逐片段：`ascent`/`descent` 逐 milli 等于测试独立从
  字体算出的值、`pitch == max(行距千分比×字号, ascent+descent)`、`top == 首行基线 − ascent`、
  同页块带不重叠、相邻行基线差是页网格步长正整数倍）。**一处偏离规格判据已记账**：
  A4 网格步长是行距的 gcd（实测 2250 毫点），标题相邻基线差 24750 不是 pitch 27000 的
  整数倍 → 判更强的「基线贴网格 + 行带不重叠」契约，规格 §6.1 的该条措辞待改。
- **T-E3：`DocMap`（块 ↔ 节点 ↔ 字节，编辑层的写回安全网，2026-12-13）**。
  新增 `crates/matia-core/src/edit/`：`NodeId`/`Caret`/`CaretKey`（共享类型）+
  `TextSpan`/`BlockEntry`/`DocMap`（`build`/`block`/`len`/`caret_at`/`block_byte`/`key`/
  `node_ranges`）。`build` 调 `layout::paragraphs_indexed` 后按同一规则重建 spans 并
  **逐字节自证**（不等即 MT-5001，绝不静默错位）；聚合块的 `' '` 分隔符不属于任何节点、
  **不可落光标**（吸附到前一段末尾）。证据：`crates/matia-core/tests/doc_map.rs` 4 条
  （b1 真语料 803 块逐字节相同、分隔符 30 字节的吸附内容等式、LayoutResult 的 BlockId
  全覆盖、聚合块子节点写回不串父节点）。纯新增、无生产调用点 → 零行为变化。
- **基建：两处"门禁自己失效"的修复（2026-12-13，`d25b7c4`）**。
  ① `scripts/worker.sh` 的 gate 把 Makefile gates recipe 原样交给 `bash -c`，而首行是
  make 递归惯用法 ``@$(MAKE) -s disk-check``（`$(MAKE)` 被 bash 当命令替换 → `@make` 不存在），
  **每个 worker 的收据都假红在第 1 步**（实测 `gates=17/19`，真正要跑的 18 道全过）；
  ② `scripts/gate-lock.sh` 用 trap 释放锁，而夹具 source 完它会再设自己的 `EXIT` trap
  把释放覆盖 → 锁目录泄漏，后面每道夹具等满 60s 才"强行继续"，一份 `make gates` 从
  ~60s 膨胀到 **572s**。修法：gate 里展开 make 递归行；锁目录写持有者 PID、等待者发现
  持有者已死就清掉重抢。证据：修后 te1/te3 收据 `GREEN commit=… gates=19/19 141s clean`；
  门禁锁 4 条负控制（正常加锁释放 / 陈旧锁 0s 抢到 / 活锁仍互斥 / 夹具覆盖 trap 后自救）全过。
- **D-11：块级属性通道 + `.mta` v3 → v4（2026-12-13 裁决）**。
  `doc::Node` 新增 `props: NodeProps`（**定长 `Copy`，不是 `HashMap`**：序列化要逐字节稳定、
  排版要按值传递、`== default` 要能当"没设属性"的判据）。`NodeProps` 六个字段：
  `font_size`（覆盖 `PageSetup.body_size/heading_size`）、`line_height`（千分比）、
  `heading_level`（1–3 → `BlockKind::Heading1/2/3`，**修 S0-21「大纲只有一级」**）、
  `space_before`/`space_after`（段距）、`indent_first`（**只存不排**：正确实现要逐行行宽，
  断行器今天只吃一个行宽，见 `docs/mta-spec.md` §3.1）。
  **格式**：`SUPPORTED_FORMAT` 3 → 4；`content.canonical` **前 5 列一字不动**，属性走
  **可选的第 6 列**（`fs=12000;lh=1500`，键序固定，全默认时整列省略）——所以"没设属性的 v4
  文档"与 v3 文档逐字节相同；`content.json` 仍是作者形态（引擎**只读不写**，未知属性不丢）。
  **迁移**：新增 `migrate::v3_to_v4(bytes)`（容器或裸 canonical 都收）：v1–v3 读得出来，
  从 `content.json` 按节点 id 补 `font_size/line_height/indent_first/space_before/space_after`
  与 `Heading.level`（`TocEntry.level` 不算），版本号写 4，**正文一字节不动**，且幂等。
  `is_readable` 的判据从"当前−2 的滑动窗口"改成闭区间 `[1, 4]`（v1 的 4 列节点行仍吃得下，
  升版不该顺手砍掉能力）。
  **D-12**：章起始页不印页眉的**规则**落成 `layout::is_chapter_start_page`
  （页首块是 `Heading1` 的首片段）；**页眉本身仍未实现**，`docs/mta-spec.md` §3.3 已写明文
  `Section.header_odd/header_even/header_first_page`，条目仍挂 TD-16。
  证据：`crates/matia-core/tests/props_channel.rs` 13 条。**最重要的一条**是防回归：
  props 全默认时 `layout(tree)` 与 `layout_blocks(paragraphs(tree))` **逐字段相等**
  （整份 `LayoutResult`，不是抽样）；**产物字节**与改前 `c3d98a9` 逐字节相同——
  `lesson-3p` / `lesson` / `--deck` 三种输入的 PDF/SVG/HTML 六份 sha256 全部相等
  （PDF `efd2b678…`、SVG `cce69b8d…`、HTML `02334787…`）。真语料迁移：
  `bench/b1-stress-book/book.mta` 2 363 节点逐节点比对 `id/type/parent/unknown/text` 全等，
  195 个 Heading 拿到层级，迁移后排出**多级**大纲。公开面 +11 行（`tools/api-surface.txt` 手工插行）。
  因格式版本升级而同步的两条既有契约断言（**逐条列明**）：
  `tests/contracts.rs::test_contract_format_version_range`（3 → 4，并说明 v1 仍可读是超集）、
  `tests/robustness.rs` 的版本门边界（同上）。
- **T-22 / ADR-0018 第 2、3、5 项：HarfBuzz 真接入 —— advance 与位置分离（全链条第一个实接点）**。
  `shape/mod.rs` 新增正式入口 `shape_runs(&dyn Shaper, text, size, features) -> Result<Vec<ShapedRun>, ShapeError>`
  （内部 `split_runs` → 逐 run 整形，特性取 `features.effective_for(run.script)`）+ 契约类型
  `ShapedRun` / `ShapedGlyph`（`gid`/`cluster`/`x_advance`/`y_advance`/`x_offset`/`y_offset`，单位已换 `Length`）/
  `ClusterSpan`（`byte_start`/`byte_end`/`glyph_start`/`glyph_end`）/ `ShapeError` / `ShapeFont::new` /
  `Shaper` trait（**`line/` 只认这个 trait，不认识整形库** —— "换库只影响 `shape/`"由结构保证，不靠约定）。
  **S = `size.milli()`**，输出整数直接就是 1/1000pt：边界上零除法、零浮点、零二次舍入（T-20 spike §4.1）。
  `line/mod.rs::Token` **加 4 个字段**：`x_offset`/`y_offset`/`cluster_start`/`cluster_end`（字段只增不删），
  新增 `tokenize_items_shaped`（整形路径；整形失败**整段**退回原 cmap 路径 `tokenize_items`，不半整形）。
  `layout/build.rs::place_line` 改为 `落点 = 笔位 + x_offset`、**笔位只由 `adv` 推进**、
  `baseline = −y_offset`；`layout/build.rs` 的字形号回填改成**只补 `gid == 0`**
  （按 `ch` 反查 cmap 会把连字字形覆盖成单字形）。
  **簇语义**：一个字形一个 token（而不是一簇一个 token），token 覆盖的字符由
  `[cluster_start, cluster_end)` 给出 → **"一 token 一 Box"契约不变**，`BreakToLine` 不动；
  禁则按**簇的首尾字符**判定（跨字符边界取前簇末字符/后簇首字符）。
  证据：`crates/matia-core/tests/shape_wire.rs` 6 条 + `layout/build.rs` 单元测试
  `test_place_line_mark_offsets_do_not_touch_line_width`，五项验收逐条对账：
  ① **1/8pt 网格逐 milli 相等**：10 000/10 500/11 000 milli 下 50 个汉字的 gid 与 advance
  与 cmap 路径**逐 milli 全等**、总宽恰好 50em；负控制：12.3pt 时整形 12 300 / cmap 12 297（差 3，
  错在 cmap 的 ppem `floor`，不是整形）；
  ② **kern**：`AV`@10.5pt 整段 13 650（kern=1）vs 15 036（kern=0），**差 1 386**，`A` 6 153/7 539；
  ③ **阿语**：11 码点→10 字形，gid 与官方期望逐字形相同；5 个 mark advance=0 且 offset≠0
  （`uni0651` x=187/y=736、`uni064E` y=1 259）；`place_line` 之后每个字形 x = 笔位 + x_offset
  （mark 确实离开笔位）、行宽只由 advance 决定；lam-alef 簇实测覆盖 **12 字节/6 码点**（连字 + 4 marks + alef，
  cluster 归并的实测值，不是"2 码点"）；
  ④ **连字**：`fi` → **1 个 token**（gid 58 903）且簇覆盖 2 字节；关 `liga` 回到 2 个字形；
  中英混排 `中fi文` → 3 个 token（连字没吞掉后面的汉字）；
  ⑤ **大幅面**：`lesson-3p.txt` 3 页 / 4 843 字形（= 4 848 源字符 − 5 处 `ccmp` 合并的 `——`），
  PDF 带 `/ToUnicode`，`scripts/sample.sh` 的三项硬断言全绿。
  **基线重 bless（D-04 的必然结果，不是回归）**：PDF `46a7231d…` → `efd2b678…`、
  SVG `4267c52c…` → `cce69b8d…`、HTML `f1039f2b…` → `02334787…`；
  像素判据**几何 3/3 过**（墨迹包围盒端点差 ≤1px）、视觉仅第 1 页超阈（0.73%，第 2/3 页 Δ>32 为 0）；
  账在 `docs/dev/visual-baseline.md` §9。`export_cache.rs` 的两条 SHA-256 金标与字节数同步重 bless。
  **已知退化（T-23 的活，不是 T-22 能修的）**：文本层序列保真 99.96% → **99.86%**
  —— `ccmp` 把 `——` 并成 1 个字形，而 `GlyphBox::ch` 只能装一个字符，ToUnicode 少还原一个 `—`；
  修法是"一字形 → 多字符"的 ToUnicode 映射（`render/pdf_text.rs`，spec §3.3.3 判据 4）。
  **另一个缺口**：`y_offset` 已写进 `GlyphBox::baseline`，但 pass 2 会把它统一覆写成行基线
  （`layout/stack.rs` 不属本任务 owner 区），**附标的纵向位移目前到不了渲染层**。
  因 D-04 而更新的既有测试（逐条列明，未偷偷改断言）：`e2e_content.rs` / `e2e_typeset.rs` /
  `dual_layout_content.rs` 的判据从"字形 id == cmap 查表"改成"字形还原出的源字符序列 == 源文本"
  （`locl` 会换数字字形、`liga` 会改字形数，旧判据对**合法**的整形结果报红）；
  `kinsoku_whitespace.rs` 的 `CONTROL_GOLDEN` **1/9 档**重 bless（`(0,40)` 行宽 409 897 → 409 681，
  `《Matia文档》` 的 `Ma/at/ti` 三笔 kern）；`break_index_invariant.rs` 的独立复算改走
  `tokenize_items_shaped`（否则是"用错尺子的证人"）。公开面 +4 行（`tokenize_items_shaped` /
  `cluster_of` / `ShapeFont::new` / `shape_runs`），`tools/api-surface.txt` 手工插行并订正了
  已经陈旧的条目计数（206 → 238）。
- **T-25 / ADR-0018 第 5、6 项：整形特性开关 + script/direction 推断（D-04 已定为「开」）**。
  新增 `matia-core/shape/features.rs`：`ShapeFeatures`（**定长、有序、`Copy`** 的 tag 集合，
  容量 `MAX_FEATURES = 12`）、`ShapeTag`（4 字节 OpenType tag；`parse` 拒绝空串/超长/非 ASCII，
  短 tag 右补空格）、`kernel_default()`（D-04：`kern`+`liga`）、`for_script(Script)`、
  `effective_for(Script)`（**脚本强制项 ⊕ 用户设置，强制项永远赢** —— 阿语 5 项写 0 也关不掉）、
  `with`/`with_value`（`false` 是**显式 0**，不是删 tag：空列表下字体默认仍开 kern，两者语义相反）、
  `ot_features()`（到整形库的**唯一**转换点）。**内部不变量：tag 升序无重复**（写入顺序不影响值，
  `entries()` 顺序固定），这是 STD-T02 在特性层的前提；**保持 `Copy` 是为了不动 `PageSetup` 的契约**
  （`layout.rs` 三处 `setup: *setup` 与 `page_overflow.rs` 的 `let mut big = *setup` 都依赖它）。
  与 `engine-capability-spec` §3.3.5 的 `FeatureBits(u64)` 草案**有意不同**：位图表达不了
  `ss01`..`ss20` / `cv01`..`cv99` 与模板级任意 tag；验收判据一条没少（差异写在模块文档 §5）。
  新增 `matia-core/shape/script.rs`：`split_runs`（UAX #24 最小实现：Common 继承相邻强 script、
  切点在变化字符自身、区间首尾相接覆盖全文）、`Script::{of_char,from_text,direction,shaper_script,iso15924}`、
  `Direction`、`TextRun`（`start`/`end` 是 **UTF-8 字节**下标，与整形库 `cluster` 同一坐标系）。
  覆盖 Latin / Han / Arabic / Hebrew，其余落 `Other`（不猜）；**RTL 只按基础方向判定，不做 UBA
  行内重排**（那属于 `line/`/`render/`，顺序上也在断行之后）。`PageSetup` **追加**字段
  `shape_features`（`layout.rs`，字段只增不删；`a4_default`/`slide_16x9` 均为 `for_script(Han)`），
  `contracts.rs::test_contract_page_setup_fields` 同步加断言。**全程无二进制浮点**（`shape/` 在 R1 射程内）。
  证据：`crates/matia-core/tests/shape_features.rs` 10 条 —— 思源宋体 @10.5pt 的 `A`：
  **kern=1 → 6153 milli / kern=0 → 7539 milli，差 1386**（与 T-20 spike 逐 milli 相同；且 kern=0
  与 cmap 路径逐 milli 相等，证明差异只来自 kern）；阿语用推出的 script/direction 整形得到 gid
  `[22,20,8,16,17,14,17,11,15,4]` 与 HarfBuzz 官方期望**逐字形相同**（负控制：关掉
  `init/medi/fina/isol` → `[21,19,7,16,17,1,14,17,5,15,3]`，11 字形）；同一文本整形两次**逐字节相同**；
  中英混排切 3 段（Han/Latin/Han）；`PageSetup` 加字段后**几何逐字段相同 + 成品 PDF 字节相同**
  （`layout_to_pdf` 两种设置逐字节相等）。样张侧独立复核：`scripts/sample.sh` 的 PDF/SVG/HTML/PNG
  四项 sha256 与改前**逐字节相同**（PDF `46a7231d5b69f0b2c2486c43d43afca81e4453d1e06d3db7f0a333cecbea9240`）。
  **口径**：`shape_features` 今天**只是数据**，没有任何排版代码读它 —— D-04 的几何后果要等 T-22
  接线才出现，届时 `baselines/` 与样张必须重新 bless。公开面 +25 行；`tools/api-surface.txt`
  **手工插行**（`--gen-api-surface` 按 key 去重，会吞掉 `render/cff.rs postscript_name` 的第二行）。
- **T-21 / ADR-0018 第 1 项：26.6 定点 ↔ 1/1000pt 定点的唯一整数换算 + `shape/` 纳入 G2b R1**。
  新增 `matia-core/shape/{mod,units}.rs`，公开面只有两个函数（STD-A16 的"全仓一处实现"）：
  `shape::units::hb266_to_milli(i32) -> Length`（`round(v×1000/64)`，i64 中间量 + 半格进位 `±32` + 符号分治）、
  `shape::units::milli_to_hb266(Length) -> i32`（`round(m×64/1000)`，`±500`）。**全程整数，一步浮点都没有**。
  边界：`|v| ≤ 137_438_953`（= `i32::MAX×64/1000`）时精确；越界**饱和**到 `i32::MIN/MAX`
  ——`as i32` 的回绕会静默产生"看起来合理"的错误长度，比饱和危险（新增测试逐点钉住）。
  `tools/check-code-rules.py` 的 R1 从硬编码两条 glob 改成**扫描目录表** `R1_SCAN_DIRS = ("line","page","shape")`，
  `tools/fixtures/r1-float/run.sh` 改为**按表逐目录注入**（表里加目录就自动被覆盖，另加"表里必须有 shape"的回归锁）。
  证据：`crates/matia-core/tests/shape_units.rs` 11 条 —— 全 i32 域 + 域内各 10 000 个随机样本
  （自写 xorshift64 固定种子，可复算）：**生产方向往返偏差 0**、反向偏差 ≤8 milli（半格，见下）、
  与 f64 参考 `(v/64.0*1000.0).round()` **逐步相等（偏差 0）**、与 i128 余数法（算法不同的独立实现）全 i32 域逐步相等、
  1 000 个 advance 累加漂移 9 milli（界 `N/2`）；
  `i32::MIN/MAX`、`0`、`±1/±32/±64/±128/±768` 不 panic、不回绕。
  **口径修正（本次实测与文档不符处）**：engine-capability-spec §3.3.1 判据 2 写的
  "`hb266_to_milli(milli_to_hb266(x))` 往返误差 ≤ 1 milli"**不可达**——26.6 的格是 15.625 milli，
  反方向必然丢半格：`8 milli → 0.512 → 1 → 16 milli`（偏 8）。真实界是 ≤8 milli（0.5/64 pt）。
  生产方向（26.6→milli→26.6）反而**无损**（0 偏差），判据应改成"生产方向 0、反向 ≤8 milli"。
- **引擎请求 R-01：`.mta` 容器层公开成 `matia_core::container`**（消灭"同一格式两份解析器"）。
  新增模块 `matia-core/container.rs`：`read_entry(&[u8], &str) -> Option<Vec<u8>>`、
  `MtaArchive::{open, manifest, canonical, content_json, entries}`、条目名常量
  `MANIFEST_ENTRY`/`CANONICAL_ENTRY`/`CONTENT_JSON_ENTRY`。**支持面从 STORE 扩到 STORE + DEFLATE**
  （`docs/mta-spec.md` §1 "推荐 DEFLATE" vs CLI "只支持 STORE" 这条 TD 缺陷的正解）：
  解压是手写 INFLATE（RFC 1951，`mod inflate`），**零新增依赖**（core 依赖表仍只有 skrifa/read-fonts）；
  解压尺寸必须与中央目录声明逐字节相等，超 256 MiB 直接拒绝（zip bomb 防线）。
  错误码分工：结构坏 = **MT-1001**，结构对但缺必需条目 = **MT-1004**（壳侧此前两者都报 MT-1001）。
  证据：`crates/matia-core/tests/container_api.rs` 13 条 —— STORE/DEFLATE/混装、两种错误码精确断言、
  **500 条随机字节序列**与**每一个截断前缀**不 panic、逐位比特翻转、仓库真样本
  （a10：5 152 B / 19 节点；b1：301 153 B / 2 363 节点）；DEFLATE 夹具由 Python `zipfile` 压缩产生，
  并与真实样本前 300 字符**逐字节比对**（我的 INFLATE 与 zlib 同行为的外部交叉验证）
- **引擎请求 R-02：`LayoutEngine` 新增 `layout_tree` / `paragraphs` / `paragraphs_indexed`**
  （消灭桌面壳"抄 4 条过滤规则"的技术债：规则一改，壳的大纲会静默跳错页且没有测试会红）。
  过滤规则的全仓唯一实现下沉为 `layout::paragraphs_indexed`（`pub(crate)`），`layout::paragraphs`
  改为它的投影 —— **排版语义一个字节未变**。三个门面方法都带默认实现（§32 R2：外部实现者零改动）。
  证据：`crates/matia-core/tests/layout_tree_facade.rs` 4 条 ——
  `layout_tree(tree)` == `layout_blocks(paragraphs(tree))`（`LayoutResult` 逐字段相等，A4 + 16:9 两种 setup）、
  `layout_tree` == `layout::layout`、`paragraphs_indexed` 的位置 == 结果里 `BlockId.0` 的取值、
  以及**负控制**（从块序列删掉一块 → 立刻不等，证明等式不恒真）+ 多页文档的"标题 → 页码"单调性
- **T-003 / ADR-0017：PDF 走真正的字体——自研 CFF 子集 + Type0/Identity-H**。新增 `matia-core/render/cff.rs`
  （子集器：**冻结 CID、密排 GID、展开 local/global subr**；`read-fonts 0.47` 只在读的一侧，写的一侧自研 ~700 行）。
  3 页样张 **426,520 B → 163,576 B（142,173 → 54,525 B/页，目标 ≤60 KB）**；`pdffonts` `emb=yes sub=yes uni=yes`
  （此前 `sub=no`）；文本层逐字符不变（99.96% 序列保真、4848 个字形码、4846/4848 与改前逐字节相同）。
  为什么"保留 gid"改成"保留 **CID**"：`CharStrings INDEX` 的偏移数组是 `(nGlyphs+1)×offSize`，样张 max_gid=63059
  → 保留 gid 要 189,183 B 偏移数组（fontTools `--retain-gids` 实测 flate 278,957 B vs 密排 140,072 B），
  3 页会落到 105 KB/页。CID 冻结 + GID 密排后 PDF 侧码空间/`/ToUnicode`/`/W` 全都不用改。
  同时把 `pdf_size.rs` 的单页预算从 300 KB **收紧到 60 KB**，并新增 `tests/pdf_subset.rs`（逐 gid 逐点轮廓比对）
- **TD-22（P0）FFI 跨端通路真正接通**：`matia_open` 真解析 `.mta`（STORE 容器 → `manifest.features_required` 特性门 →
  `content.canonical` → `doc::Tree`），`matia_layout` 真跑排版（`build` + `stack`）并把页面**光栅化成 RGBA8 帧缓冲**。
  此前两者都是空实现（`Status::Ok` 后什么都不做），任何外部壳层（鸿蒙/桌面）接上只会看到黑屏。
  新增 `matia-core/raster.rs`：`Renderer`（轮廓展平 → 非零环绕扫描线填充 → 横向解析抗锯齿 + 纵向 4 子扫描线）、
  `RasterImage::page_to_px`（L2→L3 唯一出口，仍走 `layout::page_point`）、`to_rgba8`。
  新增 7 个 FFI 入口：`matia_open_font` / `matia_set_font` / `matia_last_error` / `matia_page_count` /
  `matia_set_page` / `matia_page_size_px` / `matia_doc_len`；`Status` **追加** `NoFont=3` / `FontInvalid=4` /
  `LayoutFailed=5`（0/1/2 不变），`MATIA_ABI_VERSION` → 2。实测 A-10（794×1123）：墨像素 9.85%、
  非白字节 263 577、排版+光栅化 13.8ms（release）/ 154ms（dev）。证据：`crates/matia-ffi/tests/ffi_layout.rs`
  （3 条端到端：尺寸契约 / 有字区域 vs 页边距像素值必须不同 / FFI 帧与独立光栅化**逐字节相等**）
- **TD-12（P0）** `manifest.features_required` 真接线：文档要求的特性本引擎做不到时必须**拒绝打开**（新错误码 **MT-1005** `DocFeatureUnsupported`），此前该字段全仓 0 处读取，导致 1560/2363 个节点（66%）被静默丢弃。新增公开面 `doc::check_features`
- **统一错误模型** `error.rs`：MT-1xxx…5xxx 编号，只增不改，`detail` 不含文档内容
- **性能预算** `budget.rs`：5 项绝对上限（100 页 3s / 单页 30ms / 单段 1ms / 增量 16ms / 导出 10s）
- **导出器注册表** `render::registry`：`Exporter` trait + `Capabilities`，能力缺口在导出前报错
- **演示版排版** `layout_slides`：一块一屏，`matia typeset --deck` 出 960×540pt 6 页
- 开发文档升 **v1.3**：§26 模块契约表 / §27 扩展点 / §28 错误码 / §29 性能预算 / §30 版本矩阵 / §31 增量重排 / §32 接口稳定性
- **四类输出契约**（`docs/dev/output-matrix.md`）：演示 `.mdeck` / 文档 / 表格数据 `.xlsx`+`.csv` / 交互层
- **ADR-0016**：`.mdeck` 是单向发布包（source.json 哈希绑定），不是第二种可编辑源
- **坐标契约**（`docs/dev/coordinate-contract.md`）+ `layout::page_point()`，G2b 新增 R6 规则
- **双版式参数**（`docs/dev/dual-layout.md`）：16:9 / 4:3 / A4L / iPad / custom，24pt，一块一屏，各自重排
- **`.mta` v3**：节点增加 `text`，支持 v1–v3 读取与 v2 自动迁移
- **交付切片**（S1–S5）与**架构评审**（`docs/dev/architecture-review-2026-12.md`，M1–M7）
- **开发体验**：`scripts/sample.sh` / `scripts/bootstrap.sh` / `Makefile` / `AGENTS.md` / `docs/ai/context.md`
- **端到端成品测试** 4 条（三形态同源 / PDF 合法 / HTML 自包含 / 确定性）
- 首个第三方依赖 `skrifa 0.50`（只读 OpenType 表，不做 shaping）
- 字体资产：思源宋体 SC + 思源黑体 SC（OFL-1.1，Git LFS 管理，SHA256SUMS 校验）
- `tools/font_probe`（example）：读真实字形度量；`tools/ttf-metrics.py`：独立的第二实现，用于交叉验证
- `tools/fetch-fonts.sh`：多源拉取字体（github → jsdelivr → npm 镜像提示），快速失败
- 整数版 Knuth-Plass 断行（`crates/matia-core/src/line/kp.rs`），含逐级宽容度与应急断行
- `matia lines` 子命令：直接观察断行结果与 badness
- G2b 静态规则门：禁 `f64`（line/page）、禁 `unwrap/expect/panic!/println!`（core）、禁 `unsafe`、禁裸 `Box::leak`
- 差分测试链路（`tools/diff-xelatex.sh`，含 `--self-test`）与语料说明 `bench/oracle/README.md`
- 13 条 ADR、开发手册（入门/日常）、架构图（Mermaid + ASCII）、开发规范（13 组正反例）

### Changed
- **H-30 文档快照（2026-12-18）**：`matia-kernel::document` 管理打开时的正文和附件，并将当前正文及插件标题改动组装为同一快照供桌面保存、排版和文稿导出使用。演示和交互继续从同一文档来源读取已校验的附件。C ABI 函数签名保持不变。
- **H-18 / D5 页眉页脚默认开启**：`matia build` 用 `--no-headers` 关闭，`--headers` 仍可显式开启。桌面 v1 的 `ui.conf` 缺行时开启，显式 `headers=0` 关闭。开关前后页数和正文统计相同。
- **SVG/HTML 导出共享 `(gid, 字号)` 字形缓存（纯性能优化，输出逐字节不变）**：`render/mod.rs`
  新增 `GlyphPathCache`——照 `render/pdf.rs` 的 `/CharProcs` 去重模式，按 **`(gid, 字号毫点)`**
  缓存轮廓（同字不同字号轮廓不同，键里少了字号会把 21pt 画成 10.5pt）。缓存**不是全局可变状态**：
  按「一次导出一个实例」以 `&mut` 传进 `all_pages_to_svg_with` / `to_single_html_with` /
  `page_to_svg_with`，并发导出互不影响。两级：一级 `Vec<PathCmd>`（不 `clone`，返回借用），
  二级备忘已渲染的 `d` 属性（`to_svg_path` 每个坐标点要 `format!` + 在 `pt()` 里分配一个 `String`，
  单字形约 140 次小分配）。实测样张 3 页 / 4848 字形实例 / 593 对唯一键（重复率 8.18×）：
  **`glyph_path` 调用 4848 → 593（−87.8%）**，`to_svg_path` 4848 → 593；SVG 导出 **93.0 → 16.6 ms
  （−82.1%）**、HTML **134.3 → 16.7 ms（−87.6%）**；端到端 `matia typeset` 3 页密集
  **312.8 → 132.2 ms（−57.7%）**、22 页 deck **319.7 → 138.3 ms（−56.7%）**。
  保真：三种形态（pdf/html/svg）改前改后 **sha256 全等**（svg `4267c5…7ebf`、html `dec420…916f`）。
  证据：`crates/matia-core/tests/export_cache.rs`（`calls == 唯一对数`、`lookups == 实例数`、
  两个哈希金标、字号负控制、"渲染器不得直调 `glyph_path`/`to_svg_path`"源码守卫）。
  公开面新增 5 个 `pub fn` 已登记 `tools/api-surface.txt`（非契约，规格 §4.4 V7）
- **「行号 == 断点号」从隐式假设变成显式契约**（M4 拆分留下的债）：`layout/build.rs` 现在产出
  `BreakToLine`——断点号 ↔ 行号的**双向映射**（首项 0、末项 == 行数、逐项单调，由增量记账**构造保证**，
  不是断言出来的）。`layout/stack.rs` 的孤寡行判据不再把行号当断点号用：`total` 取自映射、
  分割点经 `split_point` 换算（行号 → 产出它的断点 → 该断点之前的行数，往返恒等）。
  旧的 `debug_assert_eq!(lines.len(), breaks.len())` 因此删除——零高度行/允许空行将来真出现时，
  判据仍落在正确的行位置，而不是 debug 版 panic、release 版静默错判。两处 `pub(crate)` 新入口
  `BreakToLine::{total_lines, split_point}` 已登记 `tools/api-surface.txt`（非契约）。
  证据：`tests/break_index_invariant.rs` 从公开 API 独立复算——3 份语料 **828 个块 / 2301 个断点**
  全部 `断点数 == 行数`（0 反例）；改前改后 `matia typeset` 的 PDF **逐字节相同**
  （lesson-3p / lesson / 压力语料三份 sha256 全等，见下一条的哈希）
- **布局拆两 pass**（开发文档 §23，纯重构/零行为变化）：`layout.rs` 一个函数干完的
  "断行 + 行内定位 + 分页"拆成 `layout/build.rs`（pass 1：文本 → 盒子，唯一碰字体）与
  `layout/stack.rs`（pass 2：盒子 → 页，分页/孤寡行/基线网格，不碰字体）。
  两处 `pub(crate)` 新入口 `build_blocks` / `stack_blocks` 已登记 `tools/api-surface.txt`（非契约）。
  验收：拆分前后 `make sample` 的 PDF/SVG/HTML **逐字节相同**
  （pdf `499407…633c` / svg `4267c5…7ebf` / html `f1039f…ce7c`），
  `cargo test --workspace` 全绿。表格/浮动体（S4）从此只需改 pass 2
- **两端对齐落地**（STD-T19）：`layout` 的行内定位改成 item 驱动，非末行把缺口按
  `Break.ratio_permille` 精确摊到每个胶上（累计取整，望远镜式收和）；末行 parfillskip 不拉伸，
  单字行无可伸量不拉伸。G6 实测行宽误差 **0‰**（阈值 5‰）
- **行高改用字体度量**（STD-T16）：新增 `outline::vertical_metrics(font, size)`（hhea，
  量化为 1/1000pt）与 `layout::{line_pitch, first_baseline}`；行距 =
  `max(line_height_permille×size, ascent+descent)`，首基线含行距上半份，分页判据改为
  `baseline + descent ≤ 版心高`
- **基线网格**（STD-T17）：`page::Grid { pitch, origin }` 与 `snap_up/baseline/lines_for/is_on_grid`；
  `Page` 新增 `grid` 字段，页内所有基线落在 `origin + k·pitch`，步长取正文/标题行距的 gcd
  （A4：15750/27000 → 2250，正文 7 行、标题 12 行）
- **统一 tokenizer**（STD-T18）：`line::tokenize_items(text, em, available, &mut measure)`
  → `(Vec<Item>, Vec<Token>)`；禁则在 token 层落地（行首禁则前、行尾禁则后放 `Penalty{INF}`），
  中西文之间插 `between_gap`；`layout` 自建的 40 行 item 构造与 `prefix_glyphs` 映射已删除
- `layout::Page` 结构变更（新增 `grid`）：构造点只在 `layout` 内部，外部只读
- `panic` 策略：`abort` → `unwind` + 分离调试符号（ADR-0009）
- FFI 帧协议：全局静态量 → 按 handle 隔离（ADR-0010）
- 命令表从"每次调用泄漏"改为 `OnceLock` 单次初始化
- **公开面收窄第一批**（开发文档 §32 R1）：8 个既不在 §26 契约表、又无 crate 外调用者的
  `pub fn` 降为 `pub(crate) fn`——`line::{is_han,is_latin_or_digit,between_gap}`、
  `layout::layout_blocks_at`、`outline::{to_svg_path,to_pdf_ops}`、
  `error::{Code::category_key,MatiaError::new}`。判据是编译器而非人工数数：
  先把所有 core `pub fn` 一次性降级，`cargo build` 的 `E0603`/`E0624` 报错位置就是
  "仍有 crate 外调用者"的完整清单，`dead_code` 报错位置就是"谁都不引用"的清单
- **新增门面 `facade`**（§32 R1/R2）：`LayoutEngine` / `DocumentCodec` 两个 `Send + Sync`
  trait，方法**全部带默认实现**（新增方法不破坏实现者），默认实现与现有自由函数同源
  （`test_facade_default_impl_equals_free_function` 钉死）；迁移步骤与两个 minor 的
  废弃窗口见 `docs/dev/api-narrowing-plan.md`

### Deprecated
- （空）自由函数的 `#[deprecated]` 从计划的 S3 阶段起按 §30 的两 minor 窗口逐项打标

### Fixed
- zip 解析器在畸形输入上 panic（20 处裸索引）
- 文档反序列化静默丢字段（父下标非法时变根节点）
- `undo` 语义错误（弹出后又压回，等于没有撤销）
- PDF 输出含非 ASCII 字节且每次导出字节不同（破坏确定性）

## [0.1.0] - 2026-12-11

### Added
- 仓库骨架：5 个 crate + 55 个测试 + 8 道质量门 + 5 个 CI 工作流
