# 桌面壳 UI 规格：主题 token + VS Code 式布局 + 命令面板

> **⚠️ 2026-12-14：本文件的"egui 实现"部分仅适用于已冻结的 v1 壳（`c989f26`）。**
> v2 的视觉与信息架构基准是 `design/matia-ui/`（7 屏可交互设计稿 + `tokens.css`）与
> `docs/dev/design-system-v3.md`；壳实现平台是 Flutter（ADR-0025，`flutter-shell-spec.md`）。
> 本文件继续有效的是：**五区/六区布局语义、12 个语义色 token 的命名、命令面板行为、快捷键表、
> 无障碍与可配置原则**——这些要在 Flutter 壳里逐条对齐，作为 v2 的回归基准。

> **状态**：规格 + **已实现**（T-V1：`0d24deb`/`86c783d`/`29eec43`，经 `2d01370` 进 main；
> `cargo test -p matia-desktop` 51 passed、`--smoke-test` PASS、样张三形态 sha 不变）。
> 上位决策：`Matia-开工决策台账.md` 的 **D-18**（参照 VS Code：简洁高效；多主题；自定义布局；
> 自定义工具包可经插件开发）与 **D-20**（24 条全按建议：内置亮/暗 2 套、~12 个语义色 token、
> VS Code 式五区、侧栏/底部可隐藏、布局存用户配置、命令面板 Ctrl/Cmd+Shift+P + 先做 20 条快捷键）。
> 相邻文档：`plugin-ui-extension.md`（插件贡献的**同一套** 12 token；v1 不做插件主题接线）、
> `docs/adr/0022-plugin-ui-extension.md`（声明式 UI 扩展的边界）。
>
> **本文件只定义 v1 = 宿主自身的主题/布局/命令面板**；插件贡献（`[ui]` 段、主题 JSON 合并、
> 菜单锚点）属于 T-V2，本轮不做。

## 1. 主题系统（S-16）

### 1.1 token 全集（12 个，与 `plugin-ui-extension.md` §1.3 逐字相同）

| token | 语义 | 亮色建议值 | 暗色建议值 |
|---|---|---|---|
| `ui.bg.window` | 窗口底色 | `#F3F3F3` | `#1E1E1E` |
| `ui.bg.panel` | 面板/侧栏底色 | `#F8F8F8` | `#252526` |
| `ui.bg.canvas` | 画布（纸张周围）底色 | `#E8E8E8` | `#2D2D30` |
| `ui.fg.primary` | 主文字（界面文案） | `#1F1F1F` | `#CCCCCC` |
| `ui.fg.secondary` | 次要文字 | `#6A6A6A` | `#9D9D9D` |
| `ui.fg.disabled` | 禁用态文字 | `#A0A0A0` | `#5A5A5A` |
| `ui.accent` | 强调色（品牌色；光标取它） | `#0E639C` | `#3794FF` |
| `ui.selection` | 选区底色（含 alpha；D-20 的 15% 强调色） | `#0E639C26` | `#3794FF26` |
| `ui.border` | 分隔线/边框 | `#D4D4D4` | `#3C3C3C` |
| `ui.focus` | 焦点环 | `#0E639C` | `#3794FF` |
| `ui.caret` | 光标颜色（默认 = accent） | `#0E639C` | `#3794FF` |
| `ui.status` | 状态栏文字/提示 | `#3C3C3C` | `#CCCCCC` |

- **`ui.caret` 与 `ui.selection` 必须接到 T-E5/T-E7a 的叠层**（目前是占位常量 `CARET_COLOR` /
  15% 强调色；改成从 Theme 取，值不变时画面逐像素相同——负控制：亮/暗切换必须只改界面 chrome，
  **不改纸张内文字像素**）。
- 颜色解析只认 `#RGB`/`#RRGGBB`/`#RRGGBBAA`（大小写均可）；非法/未知 token 一律拒绝该套。
- **主题只改色，不改字号/字体/圆角/间距/布局**（ADR-0022 §3.4）。

### 1.2 内置两套 + 持久化

- 内置 `light` / `dark` 两套（上表值即默认；以后可由设计交付物替换，**改值不需要 ADR**，改 token **名字**需要）。
- 用户配置：`~/.config/matia/ui.conf`（无新依赖，手写 key=value 解析；文件不存在/损坏 → 全默认，不报错）。
  ```text
  theme=light          # light|dark（未知 → light）
  sidebar=1            # 0|1
  bottom_panel=0       # 0|1
  ```
- 切换主题/显示隐藏面板后**立即写回**；写失败只在状态栏提示，不 panic（H1 精神）。
- 测试：`test_theme_tokens_light_dark_differ`（12 token 逐项不等/相等关系）、
  `test_theme_persist_roundtrip`（写→读→逐字段相等；损坏文件 → 默认值且不 panic）。

## 2. 布局（S-17）

### 2.1 区域（v1，6 区）

```text
┌────────────────────────────────────────────────┐
│ 菜单栏（已有 R1：文件/编辑/视图）                │  region 0
├──┬──────────────┬──────────────────────────────┤
│活│ 侧栏（大纲，   │                              │
│动│ 可折叠 Ctrl+B）│ 画布（引擎纹理 + 编辑叠层）    │  region 2/3
│栏│              │                              │
│  │              ├──────────────────────────────┤
│  │              │ 底部面板（可折叠 Ctrl+J，默认隐藏）│ region 4
├──┴──────────────┴──────────────────────────────┤
│ 状态栏（已有 R5：页码/字数/耗时/预算）            │  region 5
└────────────────────────────────────────────────┘
```

| region | 内容 | 默认 |
|---|---|---|
| 0 | 菜单栏 | 显示 |
| 1 | 活动栏（左，4 个图标按钮：打开、导出、主题切换、命令面板） | 显示 |
| 2 | 侧栏（现有大纲；可 Ctrl+B 折叠；折叠后画布变宽） | 显示 |
| 3 | 画布 | 显示 |
| 4 | 底部面板（显示状态文案/日志一行；Ctrl+J 折叠；v1 不可拖高） | **隐藏** |
| 5 | 状态栏 | 显示 |

- 区域可见性/折叠状态写进 `ui.conf`（sidebar/bottom_panel 已列；活动栏/状态栏 v1 不可隐藏）。
- **拖拽换位/自定义区域大小不做**（M2，S-17 已裁决）。
- 测试：`test_layout_regions_visibility`（默认 6 区状态；Ctrl+B/Ctrl+J 翻转后逐字段相等）、
  `test_activity_bar_buttons_dispatch`（4 个按钮各自的动作可被无头调用并改变状态）。

### 2.2 状态栏

- 保留现有 5 项（页码/字数/耗时/预算 + 版本）；主题切换后颜色取 `ui.status`。

## 3. 命令面板（D-20 第 4 条）

- 快捷键：**Ctrl/Cmd+Shift+P** 打开/关闭；**Esc** 关闭。
- 内容：对 `matia_presenter::commands::registry()` 的 230 条命令按 `id` + 本地化标题做
  **大小写不敏感子串过滤**（无新依赖，不做模糊打分）；最多显示 12 条；空输入显示前 12 条。
- 执行：Enter 执行当前高亮项；鼠标点击同样执行。
  - 已实现的命令（今天只有 `file.open` / `file.export.pdf` 两个按钮动作）→ 执行对应动作；
  - 其余占位命令 → 面板关闭 + 状态栏/底部面板提示"未实现（占位命令）"，**不静默失败**。
- 主题：面板底色 `ui.bg.panel`、文字 `ui.fg.primary`、高亮行 `ui.accent`、边框 `ui.border`。
- 不做：面板内嵌套菜单、自定义快捷键编辑、命令参数补全（M2）。
- 测试：`test_command_palette_filter_and_escape`（过滤结果内容等式 + Esc 关闭）、
  `test_command_palette_execute_implemented_only`（已实现动作被调用；占位命令不执行且给出提示）、
  `test_command_palette_shortcut_registered`（快捷键映射存在）。

## 4. 兼容与验收

- **现有 41 条 desktop 测试**：布局区从 5 区改 6 区后，`regions_drawn` 断言与截图 smoke 需要
  有据更新（提交信息逐条列明"有意变更"）；`--smoke-test` 必须仍 PASS。
- 主题切换的**负控制**：亮/暗切换后纸张内文字像素不变（重光栅化产物 `tex_key`/墨像素数不变），
  只有界面 chrome 颜色变。
- 不新增外部依赖（不引 serde/ron/egui 的 persistence feature）；文件 IO 只用 `std::fs`。
- 性能：主题/布局切换不触发重排/重光栅化；命令面板打开关闭不重排。

## 5. 复核命令（实现后照抄）

```bash
cargo test -p matia-desktop            # 主题/布局/面板测试
cargo run -p matia-desktop -- --smoke-test   # exit 0
bash scripts/sample.sh                 # 三形态 sha 不变（UI 改动不碰导��）
```

*本文件是 S-16/S-17 的实现契约；插件贡献主题/菜单见 `plugin-ui-extension.md`（T-V2）。*
