# macOS 桌面壳人工验收清单（10 条）

> **用途**：外部审查 P0③ 的「真实窗口人工验收」。自动化冒烟（`--smoke-test`）只能证明排版/光栅化/导出
> 这条无头链路；**输入法、剪贴板、窗口交互、插件目录、崩溃恢复、语言切换必须在真窗口里过一遍**。
>
> **口径**：本清单只记录**真实窗口**里人工执行的结果。每条按 `PASS / FAIL / BLOCK` 记录：
> `PASS` = 所有步骤与预期一致；`FAIL` = 有步骤不符（必须附最小复现步骤 + 截图/日志）；
> `BLOCK` = 环境不具备（如没有中文输入法、无图形会话），附原因，**不算通过**。
>
> **关联**：构建脚本 `scripts/build-macos-app.sh`（`.app` 组装与 `--check-only` 体检）、
> `docs/dev/desktop-shell.md`（桌面壳 v0 架构与入口）、`docs/dev/plugin-spec.md` §9（插件包格式）、
> `docs/dev/plugin-ui-extension.md`（插件 UI 描述符）。壳的命令行入口见
> `crates/matia-desktop/src/main.rs`（`--open / --font / --smoke-test / --export` 等）。
>
> **状态**：本文件是**待执行**清单（每次发版前跑一遍，结果填回 §2 汇总表）。

---

## 0. 验收前准备

### 0.1 构建与自动冒烟（先过，再看窗口）

```bash
# 0) 逐项体检：工具链 / Info.plist 模板（含 .mta 关联字段与 CFBundleIconFile）/
#    字体（sha256）/ 样张 / 图标工具（python3+sips+iconutil）/ universal 可行性；不构建
bash scripts/build-macos-app.sh --check-only

# 1) release 构建 + 组装 out/Matia.app + 跑 .app 内启动器的冒烟（headless，不开窗）
bash scripts/build-macos-app.sh --smoke

# 2) 可选：通用二进制（arm64 + x86_64 各构建一次 + lipo 合并；
#    任一 target 装不上/构建失败/lipo 失败 → 明确打印降级原因并继续 arm64 单架构）
bash scripts/build-macos-app.sh --universal --smoke
```

预期：`--check-only` 全 ✅ 且结尾 `check-only 通过`；`--smoke` 打印 `SMOKE PASS`（exit 0）。

打包增强项（图标 / 文件关联 / 架构）的产物自检——真构建后贴进证据：

```bash
plutil -p out/Matia.app/Contents/Info.plist | grep -A8 CFBundleDocumentTypes  # .mta 关联字段
plutil -extract CFBundleIconFile raw out/Matia.app/Contents/Info.plist        # AppIcon
ls -l out/Matia.app/Contents/Resources/AppIcon.icns                           # 图标存在
lipo -archs out/Matia.app/Contents/Resources/matia-desktop-bin                # 默认 1 个架构；--universal 后 arm64 x86_64
```

参考实测（2026-12-14，macOS 26.3 / arm64）：产物 `out/Matia.app` 约 49 MB（真二进制 9.5 MB + 字体 39 MB），
冒烟 `pages=2 / glyphs=1573 / SMOKE PASS`。**数字仅供对照，以本次运行输出为准。**

打包收尾实测（2026-12-14，`bash scripts/build-macos-app.sh --universal --smoke`）：产物 `out/Matia.app` 约 59 MB
（通用二进制 20 MB + 字体 39 MB + 占位图标 0.12 MB）；`lipo -archs` = `x86_64 arm64`（`file` 认 2 个架构）；
两次 `--target` 构建 176 s（aarch64）+ 96 s（x86_64，复用依赖缓存）；冒烟 `pages=2 / glyphs=1573 / SMOKE PASS`。
**数字仅供对照，以本次运行输出为准。**

### 0.2 启动方式与启动器行为

| 方式 | 命令 | 说明 |
|---|---|---|
| Finder 双击 | 右键 `out/Matia.app` → **打开** | 未签名/未公证，首次会被 Gatekeeper 拦一次（属预期，见 §3） |
| 终端 Fn | `open out/Matia.app` | 等价于双击（经 LaunchServices） |
| 直接执行 | `out/Matia.app/Contents/MacOS/matia-desktop [参数]` | 启动器（wrapper），参数与产品二进制一致 |
| 指定文档 | `out/Matia.app/Contents/MacOS/matia-desktop --open /abs/路径/book.mta` | 建议用**绝对路径** |
| 打开 .mta（argv） | `out/Matia.app/Contents/MacOS/matia-desktop /abs/路径/book.mta` | 启动器把**首个位置（文件）参数**转成 `--open <绝对路径>`（argv 带路径的入口可用；Finder 双击走 Apple Event，见 §0.5） |

启动器行为（设计见构建脚本头注释）：

| 项 | 行为 |
|---|---|
| 默认文档 | 未给 `--open` 时打开工作目录里的样张副本 `bench/a10-minimal/book.mta` |
| 默认字体 | 未给 `--font` 时用 `Resources/assets/fonts/SourceHanSerifSC-Regular.otf`（**绝对路径**注入） |
| 工作目录 | 切到 `~/Library/Application Support/Matia/run`（可用 `MATIA_APP_WORKDIR` 覆盖）；截图/导出/journal 都落在这里，**不写进 .app 包** |
| 相对路径参数 | 换算成相对**你当前 shell 目录**的绝对路径（cd 到工作目录前解析） |
| 首个文件参数 | 位置参数里第一个文件路径转成 `--open <绝对路径>`（`main.rs` 的 `Args::parse` 两种写法都认；Apple Event 入口未接，见 §0.5） |

### 0.3 环境记录（本次验收）

| 项 | 值 |
|---|---|
| 执行人 / 日期 | |
| macOS 版本 / 机型 / 架构 | |
| 应用版本（`CFBundleShortVersionString`） | |
| 构建 commit（`git rev-parse --short HEAD`） / 构建脚本输出 | |
| 打包方式与架构（默认单架构 / `--universal` 成功或降级原因） | |
| 图标 / `.mta` 关联自检（§0.1 的四条命令输出） | |
| 显示器缩放 / 是否有第二屏 | |
| 中文输入法（如「简体拼音」）版本 | |

### 0.4 记录约定与证据位置

- 每条的「记录」列填 `PASS` / `FAIL` / `BLOCK` + 一句话证据；FAIL 另起一行写**最小复现步骤**。
- 截图/日志统一放 `out/manual-acceptance/`（`out/` 在 `.gitignore` 里，不会污染仓库）；
  文件名建议 `A<编号>-<步骤>-<PASS或FAIL>.png`。
- 终端辅助日志：启动器输出、`ls -la`、`file`、`plutil -p` 等贴进对应条目的「证据」格。

### 0.5 打包现状（图标 / .mta 文件关联 / 通用二进制 / 未签名）

| 项 | 现状 | 说明 / 证据 |
|---|---|---|
| 应用图标 | **已做（占位设计）**：构建脚本用 `python3` 纯 stdlib（zlib）生成 1024×1024 PNG → `sips` 缩 10 档 iconset → `iconutil -c icns`，产物 `Contents/Resources/AppIcon.icns`，Info.plist 写 `CFBundleIconFile=AppIcon` | 缺 `python3`/`sips`/`iconutil` 或生成失败时**打印警告并优雅跳过**（不失败；应用显示系统默认图标）。图标是占位图，后续可换设计稿 |
| `.mta` 文件关联 | **部分**：Info.plist 已写 `CFBundleDocumentTypes`（`CFBundleTypeName=Matia Document`、`CFBundleTypeExtensions=["mta"]`、`CFBundleTypeRole=Editor`、`LSHandlerRank=Owner`），Finder 会把 Matia 列为 `.mta` 的候选打开方式 | **但壳没有 Apple Event（open-documents/odoc）入口**：Finder 双击 `.mta` 经 LaunchServices 发 Apple Event 而非 argv，会启动 Matia 但**不保证自动打开该文件**。请用「文件 → 打开」或 `--open`；argv 带路径的入口（直接执行启动器 / `open -a Matia --args x.mta`）已转 `--open`。真正双击打开需后续在 src 接 Apple Event（本轮不改 src，见 §3） |
| 通用二进制 | **可选**：默认构建本机单架构（Apple Silicon 上是 arm64）；`bash scripts/build-macos-app.sh --universal` 用 `rustup target add` + 两套 `cargo build --release --target {aarch64,x86_64}-apple-darwin` + `lipo -create` 合并，产物 `lipo -archs` 同时含 `arm64` 与 `x86_64` | target 不可安装 / 任一构建失败 / lipo 失败时**明确打印降级原因并继续 arm64 单架构**（不静默；`--check-only` 只看可行性不安装）。x86_64 slice 供 Intel / Rosetta；不需要外部 Python 包（图标生成只用 stdlib） |
| 代码签名 / 公证 | **未做**（v0 本机包）：未签名、未公证 | 首次打开：Finder 里 `out/Matia.app`（或 `.mta` 关联到的 Matia 图标）**右键 → 打开**，Gatekeeper 拦一次后放行（属预期，不是失败） |
| UTI 声明 | **未做**：只有扩展名关联（`CFBundleTypeExtensions`），未注册 `UTExportedTypeDeclarations`/`UTTypeIdentifier` | v1 范围外；扩展名关联已满足 Finder「打开方式」候选列出 Matia |

---

## 1. 十项验收清单

### A1 打开文档

| # | 步骤 | 预期 | 记录（PASS/FAIL/BLOCK + 证据） |
|---|---|---|---|
| 1 | 右键 `out/Matia.app` → 打开（或 `open out/Matia.app`） | 窗口出现；标题为「A-10 验收样张（只用段落与标题，故意不使用任何未支持特性） - Matia」；状态栏含「第 1/2 页」「字形 1573」「正文 10.5 pt」「预算内」 | |
| 2 | 使用缺少 `headers` 行的 `ui.conf`，观察画布 | A4 白纸、标题、两段正文、页眉及页脚页码。无豆腐块或错误弹窗。状态栏显示「页眉页脚」 | |
| 3 | 菜单栏「文件 → 打开」或活动栏「打开」按钮 | 弹出「打开 .mta」对话框；输入框提示「路径（相对仓根或绝对路径）」（`.app` 里“仓根”= §0.2 的工作目录，**建议直接贴绝对路径**） | |
| 4 | 先 `cp bench/a10-minimal/book.mta /tmp/matia-accept/book.mta`，在对话框输入 `/tmp/matia-accept/book.mta` → 打开 | 状态栏提示「已打开 /tmp/…/book.mta」；页码回到 1；标题更新为该文档 title | |
| 5 | 输入一个不存在的路径 → 打开 | 状态栏给出 `MT-…` 错误（读不到文档），**旧文档仍在、应用不崩溃** | |
| 6 | 关闭再重开应用 | 每次都能正常启动到默认样张（启动器定位字体/样张稳定，不依赖终端 cwd） | |

### A2 输入法打中文

| # | 步骤 | 预期 | 记录（PASS/FAIL/BLOCK + 证据） |
|---|---|---|---|
| 1 | 点击画布正文区域（第一段文字附近） | 插入点（光标）出现、可拖选；应用窗口获得键盘焦点 | |
| 2 | 切换 macOS 输入法到「简体拼音」（Ctrl+Space 或菜单栏输入法） | 输入法生效，菜单栏显示中文输入法状态 | |
| 3 | 输入拼音 `zhongwen`，观察候选窗 | 候选窗出现在**插入点附近**（IME 锚点=光标矩形），不在窗口左上角 | |
| 4 | 选「中文」上屏，再输入「验收」并上屏 | 汉字插入插入点；行内文字重排；状态栏「字形」数增加；窗口标题出现 `*`，状态栏出现「未保存（Ctrl/Cmd+S 保存）」 | |
| 5 | `Cmd+Z` 撤销 / `Cmd+Shift+Z` 重做 | 撤销回退刚才的输入（不跨文档、不崩溃）；重做恢复 | |
| 6 | `Cmd+S` 保存 | 状态栏「已保存 /路径（N 条 / N 字节）」；标题 `*` 消失 | |
| 7 | 重新打开刚保存的文档 | 输入的中文仍在（IME → 编辑 → 保存 → 重开一致） | |

### A3 选区 / 复制 / 粘贴

| # | 步骤 | 预期 | 记录（PASS/FAIL/BLOCK + 证据） |
|---|---|---|---|
| 1 | 鼠标从段落开头拖到若干字符（同一段内） | 选区高亮可见（主题 `ui.selection` 15% 强调色）；拖拽过程不崩 | |
| 2 | `Cmd+C` | 无报错；系统剪贴板拿到选中纯文本 | |
| 3 | 打开「文本编辑」粘贴，再切回 Matia | 粘贴内容 = 选中文字，**无多余节点标记/豆腐块**；Matia 窗口未因切走而丢内容 | |
| 4 | 在画布插入点处 `Cmd+V` | 文本插入、版面重排；状态栏字形数增加 | |
| 5 | `Cmd+Z` | 粘贴可整体撤销（与输入走同一条 Patch/撤销通道） | |
| 6 | 空选区时 `Cmd+C` / `Cmd+X` | 不崩溃、不写假剪贴板内容（复制可为空操作） | |

### A4 翻页

| # | 步骤 | 预期 | 记录（PASS/FAIL/BLOCK + 证据） |
|---|---|---|---|
| 1 | 按 `PageDown` / `PageUp` | 画布换页并重光栅化（短暂重绘）；状态栏**最前面**的「第 x/2 页」随之变化 | |
| 2 | 点菜单栏 `◀` / `▶` 按钮 | 同上；到第一页/最后一页继续翻时停在边界，不崩溃、不白屏 | |
| 3 | 鼠标滚轮上/下滚 | 触发上一页/下一页（阈值翻页） | |
| 4 | 在侧栏「大纲」点一条标题 | 跳到该标题所在页（大纲条目 `… · pN` 与跳转页一致） | |
| 5 | 注视状态栏 | 引擎摘要「页码 x/y」应随翻页更新（R-57① 已修，`5adcd1b` 起生效）；若摘要仍恒为 1 → 记 FAIL 并附状态栏文本 | |

### A5 调字号

| # | 步骤 | 预期 | 记录（PASS/FAIL/BLOCK + 证据） |
|---|---|---|---|
| 1 | 展开侧栏「页面参数」段 | 显示纸张 A4、页边距、正文、标题、行距控件；默认 正文 10.5 pt / 标题 18 pt / 页边距 25 pt / 行距 1500‰ | |
| 2 | 把「正文」改为 12 pt（拖动或双击输入） | 数值生效（不立即重排，需点按钮） | |
| 3 | 点「重新排版」 | 状态栏「已按新参数重排」；版面行高/行数变化、页数可能变化（记录实际页数）；页码回 1 | |
| 4 | 点「重置」→「重新排版」 | 参数与版面回到初始状态（与 A1 截图逐像素应一致） | |
| 5 | 把「页边距」拖到 120 pt（上限）→「重新排版」 | 要么成功重排，要么状态栏给出 `MT-…` 错误并**保留旧版面**；不崩溃、不白屏 | |
| 6 | `Cmd+S` 保存后重开 | 文档内容不变（**页面参数是本次工作区视图参数，不写入文档内容**；重开会回到默认版式） | |

### A6 导出 PDF

| # | 步骤 | 预期 | 记录（PASS/FAIL/BLOCK + 证据） |
|---|---|---|---|
| 1 | 点活动栏「导出」或菜单「文件 → 导出 PDF」 | 状态栏「已导出 "out/i1/<文档名>.pdf"（N 字节）」 | |
| 2 | 到工作目录找文件：`~/Library/Application Support/Matia/run/out/i1/book.pdf` | 文件存在、大小非 0（页数应等于打开时页数，样张 = 2） | |
| 3 | 用「预览」打开 PDF | 版面与窗口一致，含页眉和页脚页码。中文字形正常，正文可选中和搜索 | |
| 4 | 终端等价验证（可跳过窗口） | `out/Matia.app/Contents/MacOS/matia-desktop --smoke-test --export /tmp/matia-accept/export.pdf` → 输出 `export : … 页数 = 2（期望 2）` + `SMOKE PASS` | |
| 5 | 导出到不可写目录（如 `/System/x.pdf`） | 状态栏给 `MT-…` 写盘错误；应用不崩溃、当前文档不丢 | |
| 6 | 在 `~/.config/matia/ui.conf` 写入 `headers=0`，重启应用并再次导出 | 画布和 PDF 均关闭页眉页脚，页数及正文不变，状态栏省略「页眉页脚」。完成后可删除该行恢复默认配置 | |

### A7 打印预览（**明确不支持**）

> v1 没有打印链路：**没有**打印菜单项，**没有**打印命令（详见 `docs/dev/desktop-shell.md` 的「没做」清单）。
> 本条验收目的是**确认“明确不支持”**，不是要求实现。判定记 `N/A（不支持，已确认）`，**不算失败**。

| # | 步骤 | 预期 | 记录（PASS/FAIL/BLOCK + 证据） |
|---|---|---|---|
| 1 | 逐项展开菜单栏「文件」 | 只有打开/保存/另存为/导出 PDF + 禁用态占位命令（悬停提示「占位命令，S-01 未补规格」）；**没有**「打印」「打印预览」 | |
| 2 | `Cmd+Shift+P` 打开命令面板，搜「打印」/`print` | 无匹配命令（命令面板只列已实现命令 + 插件命令） | |
| 3 | 结论 | v1 **不支持**打印预览/系统打印；替代路径 = A6 导出 PDF 后用「预览」打印 | |

### A8 装插件（v1 = 静态插件包：发现/启用/菜单渲染；运行时未接入）

> **口径**：插件**真实运行时**（Python/wasm）未接入（S-20），所以点击插件命令只会提示
> `插件运行时未接入（S-20）`——这是 v1 的**预期行为**，不是失败。本条验收的是：
> 插件包能被发现、校验、启用/禁用、贡献菜单/命令、坏包不拖垮启动。

| # | 步骤 | 预期 | 记录（PASS/FAIL/BLOCK + 证据） |
|---|---|---|---|
| 1 | 建插件目录与两个文件（见下方示例）：`~/.local/share/matia/plugins/com.example.accept/plugin.toml`、`ui/menus.json` | 目录结构就绪（`plugin.toml` ≤ 64 KiB；`[ui]` 路径必须在包内） | |
| 2 | 启动（或已运行则点「插件 → 重新加载插件」） | 状态栏「插件已重新加载（1 个插件）」（启动时不打 also 无错误） | |
| 3 | 打开「插件」菜单 →「已安装插件」子菜单 | 出现勾选项「验收示例插件」（默认勾选 = 启用）；「插件」菜单出现条目「验收：插入示例」 | |
| 4 | 点击「验收：插入示例」 | 状态栏逐字提示「插件运行时未接入（S-20）」；不弹错误框、不崩溃（**不假装执行成功**） | |
| 5 | 取消勾选「验收示例插件」 | 菜单条目**立即消失**（禁用热更新）；重新勾选 → 条目回来 | |
| 6 | 删掉该插件目录 →「重新加载插件」 | 状态栏「插件已重新加载（0 个插件）」；「插件 → 已安装插件」显示「（未发现插件）」 | |
| 7 | 坏包：把 `plugin.toml` 的 `[plugin]` 段删掉 → 重新加载 | 启动/加载不崩溃；状态栏「插件加载失败：<目录名>（MT-7001）」；其它功能正常 | |

**最小插件包示例（可直接抄）** —— `~/.local/share/matia/plugins/com.example.accept/plugin.toml`：

```toml
[plugin]
id = "com.example.accept"
name = "验收示例插件"
version = "1.0.0"
plugin_spec_version = 1
api_version = "1.0"
runtime = "python"
entry = "main.py"
permissions = ["doc.read", "ui.menu"]

[[commands]]
name = "insert_sample"
title = { "zh-Hans" = "验收：插入示例", "en" = "Acceptance: insert sample" }
group = "exercise"

[ui]
menus = "ui/menus.json"
```

`~/.local/share/matia/plugins/com.example.accept/ui/menus.json`：

```json
{ "schema": "matia.ui/1", "menus": [
  { "id": "plugin.com.example.accept.menu.insert",
    "title": { "zh-Hans": "验收：插入示例", "en": "Acceptance: insert sample" },
    "command": "plugin.com.example.accept.insert_sample",
    "slot": "tools", "order": 10 }
] }
```

说明：`entry = "main.py"` 只登记、**不要求文件存在**（v1 不加载运行时代码，只读 `plugin.toml` 与
`[ui]` 声明的 JSON）。`slot = "tools"` 没有对应宿主菜单，按兜底规则收进顶层「插件」菜单。
`MATIA_PLUGIN_DIR` 只对**终端直接执行二进制**生效；双击 .app 请用上面的默认插件目录。

### A9 崩溃恢复（journal → 恢复/丢弃 → 保存）

| # | 步骤 | 预期 | 记录（PASS/FAIL/BLOCK + 证据） |
|---|---|---|---|
| 1 | 准备可写副本并用绝对路径打开：`mkdir -p /tmp/matia-accept && cp bench/a10-minimal/book.mta /tmp/matia-accept/book.mta`；`out/Matia.app/Contents/MacOS/matia-desktop --open /tmp/matia-accept/book.mta` | 文档打开；`/tmp/matia-accept/` 里只有 `book.mta` | |
| 2 | 点画布输入几个字（IME 中文或英文均可）；**30 秒内**做第 3 步（自动保存是 30s，超过会先写回原文件） | 输入成功；同目录出现隐藏文件 `.book.mta.matia-journal`（`ls -la /tmp/matia-accept`）；`.mta` 原文件**未被覆盖** | |
| 3 | 不保存，强制退出：终端 `pkill -9 -f matia-desktop-bin`（或活动监视器强制退出） | 进程被杀；journal 仍在 | |
| 4 | 重新启动，再次「文件 → 打开」同一绝对路径 | 状态栏「检测到崩溃前的未保存修改（journal：…）——可恢复或丢弃（原文件未改动）」；弹出窗口标题「发现未保存的修改（崩溃恢复）」+ 按钮「恢复未保存修改」「丢弃」 | |
| 5 | 点「恢复未保存修改」 | 步骤 2 输入的文字回来；标题 `*`、状态栏「未保存」；提示「已恢复崩溃前的未保存修改（N 个节点）；保存（Ctrl/Cmd+S）后写回原文件」 | |
| 6 | `Cmd+S` 保存 | 状态栏「已保存 …」；journal 文件消失；重开文档内容 = 恢复后的内容 | |
| 7 | 反向分支：再走一遍步骤 1–4，这次点「丢弃」 | 恢复窗口关闭；journal 被删；文档保持原内容（无未保存改动） | |
| 8 | 坏 journal：手工往 `.book.mta.matia-journal` 写一段垃圾字节后启动并打开该文档 | 启动不崩；状态栏「检测到损坏的崩溃恢复 journal …：…；已忽略，原文件未改动」；原 `.mta` 不动 | |

### A10 五语言切换

| # | 步骤 | 预期 | 记录（PASS/FAIL/BLOCK + 证据） |
|---|---|---|---|
| 1 | 看菜单栏右侧语言下拉（默认「简体中文」），依次切换到 English / 日本語 / 한국어 / العربية | 切换即时生效，无崩溃；界面不出现豆腐块（CJK 字形由思源字体提供） | |
| 2 | 切到 English 后核对 i18n 文案 | 活动栏/菜单按钮变英文，如「打开」→ `Open`、「导出 PDF」→ `Export PDF`；`Cmd+Shift+P` 命令面板中已实现命令标题为英文 | |
| 3 | 切到 日本語 / 한국어 / العربية 各点一次活动栏「打开」（恢复语言可再切回） | 按钮文案随语言变化；点击仍触发对应动作（对话框照常弹出）；不崩溃 | |
| 4 | 记录已知限制（**不算失败**） | ① 菜单栏「文件/编辑/插入/视图/插件」、侧栏「大纲/页面参数/重新排版/重置」、打开/另存为对话框等仍硬编码中文；② 阿拉伯语只切文案，**未做 RTL 镜像布局**；③ 语言选择**不持久化**（重启回简体中文，`ui.conf` 不存 lang） | |

---

## 2. 汇总表（执行后填写）

| 编号 | 验收项 | 结论（PASS/FAIL/BLOCK/N/A） | 证据（截图/日志） | 备注 |
|---|---|---|---|---|
| A1 | 打开文档 | | | |
| A2 | 输入法打中文 | | | |
| A3 | 选区 / 复制 / 粘贴 | | | |
| A4 | 翻页 | | | |
| A5 | 调字号 | | | |
| A6 | 导出 PDF | | | |
| A7 | 打印预览（明确不支持） | | | 预期 N/A |
| A8 | 装插件（静态包 + 运行时未接入） | | | |
| A9 | 崩溃恢复 | | | |
| A10 | 五语言切换 | | | |

---

## 3. 已知不支持 / 范围外（明确不算失败）

| 项 | 状态 | 依据 |
|---|---|---|
| 打印预览 / 系统打印 | **v1 不支持**（只导出 PDF；A7 只做确认） | `docs/dev/desktop-shell.md`「没做」清单；命令表无打印项 |
| 插件真实运行时（Python/wasm 执行） | **未接入**（S-20）：包能装/能启用/能渲染菜单，命令点击只提示「插件运行时未接入（S-20）」 | ADR-0019 / `docs/dev/plugin-spec.md`；AGENTS.md 口径纪律 |
| 阿拉伯语 RTL 布局镜像 | 未做（T-41 范围）；只切换文案 | A10 步骤 4；AGENTS.md 口径 |
| 语言选择持久化 | 未做（`ui.conf` 只存主题/侧栏/底部面板/页眉页脚/禁用插件） | `crates/matia-desktop/src/ui_theme.rs` 的 `UiConfig` |
| `.mta` 文件关联（Finder「用 Matia 打开」） | **部分**：Info.plist `CFBundleDocumentTypes` 已注册（`Matia Document` / `.mta` / `Editor` / `Owner`）→ Finder 的「打开方式」会把 Matia 列出来；**但壳未接 Apple Event（odoc）**，双击会启动 Matia 而不保证自动打开文件。请用「文件 → 打开」或 `--open` | `scripts/build-macos-app.sh` 的「文件关联现状」；§0.5 |
| app 图标 | **已做占位图**：脚本生成 `Contents/Resources/AppIcon.icns` + `CFBundleIconFile=AppIcon`；工具缺失时优雅跳过 | §0.5；`scripts/build-macos-app.sh` 的组装输出 |
| 通用二进制（universal） | **可选、默认不做**：默认本机单架构；`--universal` 构建 arm64+x86_64 并用 lipo 合并，失败明确降级为 arm64（不静默） | §0.5；构建脚本输出 |
| 代码签名 / 公证 | 未做：v0 本机包，首次 Finder 右键 → 打开（Gatekeeper 拦一次，属预期） | `scripts/build-macos-app.sh` 的非目标说明 |
| 230 条内置命令 | 只有 `file.open` / `file.save` / `file.save_as` / `file.export.pdf` 真正实现，其余是禁用占位（点击提示「未实现（占位命令）」） | `crates/matia-presenter/src/commands.rs` 的 `GROUPS`/`COMMAND_COUNT` |
| 状态栏引擎摘要「页码 x/y」 | 已修复（R-57①，`5adcd1b`）：与「第 x/y 页」同帧更新、越界夹取、空文档 1/0；测试 `test_status_text_page_follows_navigation` / `test_status_text_updates_after_page_navigation` | `engine.rs::status_text(page)` |

---

## 4. 验收结论

| 项 | 值 |
|---|---|
| 通过 / 失败 / 阻塞 / N/A | __ / __ / __ / __ |
| 判定 | ☐ 可进入发布流程　☐ 需修复后复验（FAIL 项：____） |
| 未通过项的最小复现步骤 | （逐条列出） |
| 执行人 / 日期 / 签名 | |
