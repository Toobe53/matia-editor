# 插件 UI 扩展点规格（声明式 v1）

> 版本：2026-12-13　状态：**[实现中] 第一阶段已落地**：presenter 侧描述符类型、严格校验器与
> 主题合并已在 `crates/matia-presenter/src/ui_desc.rs`（T-V2 前置，commit `0c3f27b`，11 条测试）；
> **第一阶段**：presenter `ui_desc.rs`（`0c3f27b`，11 条测试）+ `matia-plugin` manifest `[ui]` 段/`PluginBundle::load`（`28e777c`，11 条测试）。
> **第三阶段**：桌面渲染第一阶段（插件主题应用/命令面板接入，`93125b1`）与安装流程（`PluginStore`+CLI，`b2e8f04`）。
> **第四阶段**：桌面 `[ui]` 菜单渲染 + 插件启用/禁用热更新 + 重新加载（`bf4b24c`）。
> **第五阶段**：工具栏按钮渲染 + 菜单 slot 锚点/order 稳定排序（`8499b49`）。
> **第六阶段**：`when` 谓词求值 + 菜单隐藏/工具栏灰显（`bba7e32`）。
> **仍未实现**：ArkTS 渲染器、tools/help 宿主菜单、icon 渲染、命令面板按命令级 `when` 过滤。
> 上游决策：[ADR-0022](../adr/0022-plugin-ui-extension.md)（声明式优先、宿主渲染、H4 边界、权限语义）
> 复用（不重复定义）：[`plugin-spec.md`](plugin-spec.md) §8.1（插件命令表）、§8.2（面板描述符 10 widget / ≤64 KiB）、
> §8.3（双端消费 + ABI v3）、§8.4（刷新协议）、§9.2（manifest 校验）、§3.15（Tier B 三约束）
> 权限单一真源：[`plugin-security.md`](plugin-security.md) §2.1；**代码现状**：`crates/matia-plugin/src/permission.rs` 的 7 个权限
> 口径纪律：**"已决定" ≠ "已支持"**——本文每一段都是**规格要求**，不是现状描述；现状逐条标在 §0 表里。

---

## 0. 一页速查

| 项 | v1 结论 | 依据 |
|---|---|---|
| 允许的 UI 贡献 | **菜单项 / 工具栏按钮 / 命令（既有） / 面板（既有） / 主题 token 覆盖**，全部是 JSON 数据 | ADR-0022 §3.1 |
| 渲染方 | **宿主**：桌面 egui 与鸿蒙 ArkTS 各一个渲染器，消费**同一份 JSON** | ADR-0022 §3.2；`plugin-spec.md` §8.3 |
| 插件能不能自绘 | **不能**。canvas / HTML / 自定义 widget / 内联脚本一律拒收 | ADR-0022 §2/§6；PRD §13.2 |
| 权限 | v1 唯一 UI 权限 = **`ui.menu`**（覆盖菜单/工具栏/命令注册/面板注册）；主题**不新增权限**、随安装授权 | ADR-0022 §3.3 |
| 描述符上限 | 单份 **64 KiB**（复用 §8.2）；菜单 ≤ 20 项/插件、工具栏 ≤ 12 项/插件、主题 ≤ 4 套/插件 | 本文 §2.3 |
| `when` 条件 | 只允许 **3 种声明式单谓词**（复用 T-064 解析器，**同一实现**） | 本文 §2.2；`plugin-spec.md` §8.1 |
| 未知字段/未知 token/未知 icon/未知命令 | **一律拒绝该条贡献**（严格解析；"忽略未知"= 白送能力，与权限同一条纪律） | 本文 §2.1 |
| 主题 token 数 | **12 个语义色**（12 个名字见 §1.3；最终值由设计交付物定） | D-20；本文 §1.3 |
| 明确不做 | 自绘 UI、布局拖拽换位、主题改字号/字体/控件结构、外部图片/字体 | 本文 §7；S-17 的"拖拽换位 M2" |

**现状对照（别把"已裁决"读成"已实现"）**：

| 本规格的部件 | 今天在哪 | 状态 |
|---|---|---|
| 描述符类型（`MenuItem`/`ToolbarButton`/`ThemeContribution`） | **不存在** | [待实现]（R-09 下沉 + ADR-0022 §5） |
| 校验器（id/字段/长度/`when`） | **不存在** | [待实现] |
| manifest 的 `[ui.*]` / `[[themes]]` 段解析 | **不存在**（`manifest.rs` 无 UI 段） | [待实现] |
| 插件命令表 `plugin_cmds.rs` | **不存在** | [待实现] T-064 |
| 双端渲染器 + ABI v3 | **不存在** | [待实现] `plugin-spec.md` §10.1 "新增 B" |
| 主题系统（内置亮/暗 + token 化） | **不存在**（壳里只有占位色常量） | [待实现] 桌面壳 UI 线（S-16 已裁决） |

---

## 1. 描述符数据形状（最小 JSON）

三份 JSON **各自独立**、各自有 `schema`；都放在插件包的静态声明里（manifest 引用，见 §1.4），
**不是**运行期插件"画界面"的接口。字符串一律 UTF-8；颜色一律 sRGB hex；顺序字段一律整数。

### 1.1 菜单项 `matia.ui/1`（`menus`）

```json
{
  "schema": "matia.ui/1",
  "menus": [
    {
      "id": "plugin.com.example.jiaofu.menu.renumber",
      "title": {"zh-Hans": "重编号题目", "en": "Renumber exercises"},
      "command": "plugin.com.example.jiaofu.renumber",
      "slot": "tools",
      "order": 30,
      "icon": "wrench",
      "when": "doc.has_kind(\"Exercise\")"
    }
  ]
}
```

| 字段 | 类型 | 必填 | 规格 | 校验失败 |
|---|---|---|---|---|
| `schema` | string | 是 | 必须逐字等于 `"matia.ui/1"` | 整份拒收（`MT-7001`） |
| `menus` | array | 是 | 1–20 项 | 0 项允许（= 无菜单贡献）；>20 整份拒收（`MT-7025`） |
| `menus[].id` | string | 是 | `plugin.<plugin_id>.<name>`；`<name>` 匹配 `^[a-z][a-z0-9_.-]{0,47}$`；全局唯一 | 拒该条（`MT-7001`） |
| `menus[].title` | object<locale,string> | 是 | 至少含 `"*"` 或 `"en"` 之一；每个值 1–64 个**字符**（按 Unicode 标量计） | 拒该条（`MT-7001`） |
| `menus[].command` | string | 是 | **必须是已注册命令 id**：内置 230 条之一，或 `plugin.<id>.<name>`（同插件或已装插件均可） | 拒该条（`MT-7001`） |
| `menus[].slot` | string | 是 | 枚举：`tools` / `view` / `help` 三选一（宿主锚点，见 §4.1） | 拒该条（`MT-7001`） |
| `menus[].order` | integer | 否 | `-1000..=1000`，默认 `100`；同 `order` 按 `plugin_id` 字典序（确定性，STD-T02） | 拒该条（`MT-7001`） |
| `menus[].icon` | string | 否 | **内置 icon 白名单**里的名字（见 §2.4），不接受路径/URL/data URI | 拒该条（`MT-7001`） |
| `menus[].when` | string | 否 | 声明式单谓词，语法见 §2.2；≤ 256 字节 | 拒该条（`MT-7001`） |

### 1.2 工具栏按钮 `matia.ui/1`（`toolbar`）

```json
{
  "schema": "matia.ui/1",
  "toolbar": [
    {
      "id": "plugin.com.example.jiaofu.toolbar.renumber",
      "command": "plugin.com.example.jiaofu.renumber",
      "title": {"zh-Hans": "重编号", "en": "Renumber"},
      "icon": "numbering",
      "order": 40,
      "when": "selection.kind == \"Exercise\"",
      "label": "icon"
    }
  ]
}
```

| 字段 | 类型 | 必填 | 规格 | 校验失败 |
|---|---|---|---|---|
| `schema` | string | 是 | 逐字等于 `"matia.ui/1"` | 整份拒收 |
| `toolbar` | array | 是 | 1–12 项 | >12 整份拒收（`MT-7025`） |
| `toolbar[].id` | string | 是 | 同 §1.1 的 id 形状与唯一性 | 拒该条 |
| `toolbar[].command` | string | 是 | 同 §1.1（已注册命令 id） | 拒该条 |
| `toolbar[].title` | object<locale,string> | 是 | 1–64 字符；也是悬停 tooltip 的标题行 | 拒该条 |
| `toolbar[].icon` | string | 是 | 内置 icon 白名单名字（**工具栏必须给 icon**） | 拒该条 |
| `toolbar[].order` | integer | 否 | 同 §1.1 的排序规则（默认 100） | 拒该条 |
| `toolbar[].when` | string | 否 | 同 §1.1（≤256 字节） | 拒该条 |
| `toolbar[].label` | string | 否 | 枚举 `icon` / `icon_text`，默认 `icon`；`icon_text` 时显示 `title` 的主语言短文案（≤12 字符） | 拒该条 |

### 1.3 主题 `matia.theme/1`（`themes`）

```json
{
  "schema": "matia.theme/1",
  "themes": [
    {
      "id": "plugin.com.example.jiaofu.theme.slate",
      "name": {"zh-Hans": "教辅·青灰", "en": "Jiaofu Slate"},
      "base": "light",
      "tokens": {
        "ui.bg.window": "#F5F5F2",
        "ui.bg.panel": "#ECECE8",
        "ui.bg.canvas": "#D8D8D2",
        "ui.fg.primary": "#1F2328",
        "ui.fg.secondary": "#57606A",
        "ui.fg.disabled": "#8C959F",
        "ui.accent": "#0969DA",
        "ui.selection": "#0969DA26",
        "ui.border": "#D0D7DE",
        "ui.focus": "#0969DA",
        "ui.caret": "#0969DA",
        "ui.status": "#57606A"
      }
    }
  ]
}
```

**12 个语义 token（v1 全集，名字与值均 [规格要求]；最终值由设计交付物定）**：

| token | 语义 | 备注 |
|---|---|---|
| `ui.bg.window` | 窗口底色 | — |
| `ui.bg.panel` | 面板/侧栏底色 | — |
| `ui.bg.canvas` | 画布（纸张周围）底色 | 纸张本身仍由引擎渲染，主题**不改**纸色 |
| `ui.fg.primary` | 主文字 | 界面文案，不是正文 |
| `ui.fg.secondary` | 次要文字（时间/计数） | — |
| `ui.fg.disabled` | 禁用态文字 | — |
| `ui.accent` | 强调色（品牌色） | D-20 的"光标 2px 品牌色"从这里取 |
| `ui.selection` | 选区底色（含 alpha） | D-20 的"选区 15% 透明强调色"= `#RRGGBB26` 量级 |
| `ui.border` | 分隔线/边框 | — |
| `ui.focus` | 焦点环 | — |
| `ui.caret` | 光标颜色 | 默认 = `ui.accent` |
| `ui.status` | 状态栏文字/提示 | — |

| 字段 | 类型 | 必填 | 规格 | 校验失败 |
|---|---|---|---|---|
| `schema` | string | 是 | 逐字等于 `"matia.theme/1"` | 整份拒收 |
| `themes` | array | 是 | 1–4 套/插件 | >4 整份拒收（`MT-7025`） |
| `themes[].id` | string | 是 | `plugin.<plugin_id>.<name>`，全局唯一 | 拒该套 |
| `themes[].name` | object<locale,string> | 是 | 1–40 字符；显示在"设置 → 外观 → 主题"列表 | 拒该套 |
| `themes[].base` | string | 是 | 枚举 `light` / `dark`（叠加在哪套内置基线之上） | 拒该套 |
| `themes[].tokens` | object | 是 | 至少 1 个；**只允许 §1.3 表的 12 个名字**；值形如 `#RGB`/`#RRGGBB`/`#RRGGBBAA`（十六进制，大小写均可） | 未知 token / 非法颜色 → **拒该套** |

> **主题不是样式表**：不允许字号、字体、圆角、间距、布局、控件结构、图标替换。
> 缺省 token 继承 `base` 内置主题；`tokens` 只做"覆盖"，不做"删除"。

### 1.4 放在 manifest 哪里（`plugin.toml` 增量，[规格要求]）

```toml
[ui]
menus = "ui/menus.json"          # 可选；相对插件包根，只读
toolbar = "ui/toolbar.json"      # 可选
themes = "ui/themes.json"        # 可选
```

| 规则 | 内容 |
|---|---|
| 加载时机 | 安装/加载时**一次性**读取并校验；运行期不重读（确定性，STD-T02） |
| 路径限制 | 必须是插件包内相对路径；不允许绝对路径、`..`、符号链接出包（与 `fs.*` 的路径校验同一条纪律，`plugin-security.md` §2.3） |
| 文件大小 | 每份 ≤ **64 KiB**（超限 `MT-7025 ui_descriptor_too_large`） |
| 未知小节/未知字段 | `[ui]` 之外的新小节不算错（宿主不认识的 manifest 小节按现有规则处理）；`[ui]` 内的未知字段 → **拒收整份 UI 段**（`MT-7001`） |
| 与既有 `[[commands]]` 的关系 | 菜单/工具栏只**引用**命令 id；命令声明仍在 `[[commands]]`（`plugin-spec.md` §9.2），不在这里重复定义 |

**为什么 v1 用静态声明而不是运行期 API**：`plugin-spec.md` §3.10 写了运行期的 `ui.menu(item)`/`ui.toolbar(btn)`，
本节把它们**降为 M2 的动态形态**。理由三条：① Tier B 只允许交静态数据（§3.15）；
② 静态声明能在**安装时**一次校验完（未知字段/未知命令/超限当场拒，不留到运行期）；
③ 静态声明的字节数固定，可做确定性测试（STD-T02）。运行期 API 将来若做，也只允许提交**同样的声明式条目**，
不得变成"插件传代码/传回调"（ADR-0022 的推翻条件 1）。

---

## 2. 校验规则（加载期，全部在宿主完成）

### 2.1 三条总则

1. **严格解析**：出现未知字段、未知枚举值、未知 token、未知 icon、未知命令 id → **拒绝该条贡献**
   （菜单项/按钮）或**该套主题**；并记一条结构化日志（`plugin_id`、文件、条目 id、原因）。
   不做"尽力忽略"——忽略未知字段等于给插件白送一个宿主不认识的能力面（与 `permission.rs` 的"未知权限必须拒绝"同一条纪律）。
2. **整份 vs 单条**：`schema` 错、超上限、非 UTF-8/非 JSON → **整份拒收**（该插件 UI 段整体禁用，其它功能不受影响）；
   单条字段错 → 只拒该条。
3. **i18n 回落**：`title`/`name` 的查找顺序沿用 `plugin-spec.md` §8.1 的命令标题规则：
   `locale → 语言主标签 → en → "*" → id`。缺 `en` 与 `"*"` → 安装时警告（不拒绝，但用户可能看到 id）。

### 2.2 `when` 谓词（**复用 T-064 的声明式解析器，不许第二套实现**）

v1 **只允许**下面 3 种单谓词（与 `plugin-spec.md` §8.1 完全一致）：

| 形式 | 示例 | 含义 |
|---|---|---|
| `selection.kind == "<Kind>"` | `selection.kind == "Exercise"` | 当前选区（或光标所在块）的节点类型等于 Kind |
| `doc.has_kind("<Kind>")` | `doc.has_kind("Table")` | 文档里存在该类型的节点 |
| `export.format == "<format>"` | `export.format == "pdf"` | 当前导出目标格式 |

- **不支持** `&&`/`||`/`!`、函数调用、比较、算术、正则——出现即拒该条（`MT-7001`）。
- 解析器**唯一实现在** `crates/matia-presenter/src/plugin_cmds.rs`（T-064 待建）；UI 校验器**调用同一函数**，
  测试要钉"同一个谓词在命令与 UI 两条路径上求值结果相同"。
- 求值失败（例如当前没有导出任务）按 `false` 处理，不 panic、不报错。

### 2.3 长度与数量上限（汇总）

| 项 | 上限 | 超限行为 |
|---|---|---|
| 单份描述符 | **64 KiB** | 整份拒收（`MT-7025`） |
| 菜单项 | 20 项/插件 | 整份拒收（`MT-7025`） |
| 工具栏按钮 | 12 项/插件 | 整份拒收（`MT-7025`） |
| 主题 | 4 套/插件 | 整份拒收（`MT-7025`） |
| `title`/`name` 单词条 | 64 / 40 字符 | 拒该条 |
| `tooltip`（= `title` 行） | 64 字符 | 拒该条 |
| `when` | 256 字节 | 拒该条 |
| `icon` 名 | 32 字符 + 白名单 | 拒该条 |
| `id` | 见 §1.1 正则 | 拒该条 |

### 2.4 icon 白名单

- `icon` 是**内置 icon 表的名字**，不是路径/URL/data URI/emoji 拼接。
- v1 白名单是 presenter 里的一个常量数组（建议首批：`wrench`/`numbering`/`table`/`book`/`check`/`export`/`list`/`tag`/`link`/`theme`/`run`/`info`；
  **最终名单由桌面壳 UI 线定稿**）。未知名字 → 拒该条（`MT-7001`）。
- 不允许插件自带位图/矢量图标（外部资源 = 新权限面，见 §7）。

### 2.5 错误码（不新增编号）

| 场景 | 错误码 | 出处 |
|---|---|---|
| manifest/UI 段结构非法、未知字段/未知命令/未知 icon/`when` 解析失败 | `MT-7001`（插件清单非法） | `plugin-spec.md` §9.2；`engine-capability-spec.md` §9.5 |
| 超限（64 KiB / 条数） | `MT-7025`（`ui_descriptor_too_large`） | `plugin-spec.md` §8.2 |
| 无 `ui.menu` 授权却注册 UI | `MT-7003`（权限未授予） | `plugin-security.md` §2.2 |
| 插件被禁用/隔离后仍有渲染请求 | 该贡献已移除；请求记 `MT-7003` | 本文 §3.3 |

> **登记状态（诚实）**：`engine-capability-spec.md` §9.5 今天只登记到 `MT-7006`；`MT-7025`/`MT-7034` 的补登记
> 是 `plugin-spec.md` §10.3 列的待办（owner 是 D-C 错误码 owner）。本规格**不新增**错误码编号。

---

## 3. 权限映射

### 3.1 权限从哪来（单一真源 + 代码现状）

- **规格**单一真源：`plugin-security.md` §2.1（19 个权限名，逐项拦截点）。
- **代码现状**：`crates/matia-plugin/src/permission.rs` 只有 **7 个**：`doc.read`/`doc.write`/`ui.menu`/`fs.read`/`fs.write`/`net`/`exec`。
- v1 的 UI 扩展**按代码现状落地**：只用 `ui.menu`，**不发明** `ui.command`/`ui.toolbar`/`ui.panel`/`ui.theme`
  ——权限集属于被签名内容（`plugin-security.md` §2.1 硬规则 2），加一个名字就让所有已装插件重签。

### 3.2 逐贡献映射（v1）

| UI 贡献 | v1 权限名（`plugin.toml` 的 `permissions`） | 用户授权文案（zh-Hans，[规格要求]） | 拒绝行为 |
|---|---|---|---|
| 菜单项 | `ui.menu` | "在菜单里增加条目" | 无该权限 → 整份 `menus` 拒收 |
| 工具栏按钮 | `ui.menu` | "在工具栏增加按钮" | 无该权限 → 整份 `toolbar` 拒收 |
| 命令注册（菜单/工具栏/面板/命令面板的点击目标） | `ui.menu` | "注册可执行命令（可出现在菜单/命令面板）" | 无该权限 → `[[commands]]` 不注册，引用它的条目全部拒收 |
| 面板注册 | `ui.menu` | "在侧栏增加面板" | 无该权限 → 面板不注册 |
| 主题 | **不需要权限**（随插件安装授权，见 §3.3） | 安装授权清单里固定一行："会添加主题（只改界面配色）" | 未授权安装 → 插件不可用，主题自然不可选 |

> **与 spec 示例的已知漂移（记录在案）**：`plugin-spec.md` §9.2 的示例写 `permissions = ["doc.read","doc.write","ui.menu","ui.command"]`，
> 但 `ui.command` 不在今天的 7 个权限里，照抄会被"未知权限拒绝"打回。v1 口径：**示例里的 `ui.command` 一律改用 `ui.menu`**；
> 示例文本修正属 `plugin-spec.md` 的 owner（ADR-0022 §6 已记）。将来若拆细，先改 `plugin-security.md` §2.1。

### 3.3 主题的授权语义（保守方案，写死）

1. **主题随插件安装授权**：主题描述符在安装时已可静态校验（纯数据、不改结构），**不单列权限**。
2. 安装/授权界面的权限清单里固定列一行"**会添加主题（只改界面配色）**"，让用户知情；
   插件详情页列出它提供的主题名。
3. **主题的启用是用户的显式操作**：在"设置 → 外观 → 主题"里选择；插件**不能**自动切换当前主题、不能改别人的主题。
4. **禁用/卸载即消失**：插件被禁用/隔离/卸载 → 它贡献的主题从列表移除；若当前正用着 → 自动回退到 `base` 内置主题（亮/暗）。
5. **升级**：同一个 `ui.menu` 权限 + 主题是纯数据 → 不触发"权限变多须重授权"；
   一旦未来主题引入外部资源（图片/字体），必须升级为独立权限并重授权（ADR-0022 §3.3 / 推翻条件 3）。

### 3.4 授权生命周期对照

| 事件 | 菜单/工具栏/命令/面板 | 主题 |
|---|---|---|
| 安装但未授权 `ui.menu` | 不注册；插件状态 `VALIDATED`（`plugin-spec.md` §9.3） | 不可选 |
| 授权后 | 注册并渲染；`when` 实时求值 | 出现在主题列表 |
| 用户降权（取消 `ui.menu`） | 下一次 UI 刷新前移除；快捷键释放；命令面板不再出现 | 不受影响（主题不依赖 `ui.menu`） |
| 插件升级（权限集不变） | 重新校验描述符后替换 | 重新校验后替换 |
| 插件升级（若未来拆出 UI 细粒度权限且变多） | **必须重授权**（S-13 已裁决口径） | 同左 |
| 禁用 / 隔离 / 卸载 | 全部移除，菜单/工具栏回到内置形态 | 全部移除，回退内置亮/暗 |

---

## 4. 宿主渲染规则

### 4.1 位置（菜单锚点 / 工具栏区）

| 贡献 | 宿主锚点 | v1 规则 |
|---|---|---|
| 菜单项 `slot="tools"` | 顶栏新增的"**工具**"菜单 | 插件条目全部在"工具"菜单里；内置没有该菜单时，**有贡献才出现** |
| 菜单项 `slot="view"` | 内置"视图"菜单 | 追加在内置项之后，**前面加一条分隔线**；分组标题 = `<插件名>` |
| 菜单项 `slot="help"` | 内置"帮助"菜单 | 同上（"插件"分组） |
| 工具栏按钮 | 主工具栏**右侧扩展区** | 内置按钮之后、先强制一条分隔线；无贡献时该区不占位 |

**不允许**插件指定任意父菜单/任意位置（v1 没有 `parent` 字段）——锚点集合是宿主契约，
扩锚点要改本表并加测试（不是插件作者可自由发挥的字段）。

### 4.2 排序（确定性：同一份描述符两次渲染字节相同）

1. 先按 `order` 升序（默认 100）；
2. `order` 相同 → 按 `plugin_id` 字典序（**不是**安装顺序、**不是** HashMap 迭代序）；
3. 同一插件内部 order 相同 → 按 `id` 字典序；
4. 内置项永远在插件项之前；插件区与内置区之间强制分隔线。

### 4.3 可用态 / 禁用态 / 隐藏（写死区别）

| 情况 | 菜单项 | 工具栏按钮 |
|---|---|---|
| `when` 求值为 `false` | **隐藏**（不占位、不出现在命令面板的可用列表） | **灰显**（禁用，避免工具栏布局跳动；tooltip 写"当前上下文不可用"） |
| 命令已注册但 `can_execute` 为 `false`（宿主判定；`can_execute` 是 PRD §12.2 的字段，今天的 `Command` 还没有，属 T-050 要补的缺项） | 灰显 + tooltip 原因 | 灰显 + tooltip 原因 |
| 命令 handler 未实现（占位期） | 灰显 + tooltip "该命令尚未实现" | 同左 |
| 引用未注册命令 id | **加载期就拒该条**，不会进到渲染 | 同左 |
| 插件被禁用/隔离 | 移除 | 移除 |

**点击语义**：宿主把点击翻译成"执行该命令 id"，走命令表的统一入口（事务 / 撤销 / 权限检查都在宿主侧）；
**宿主不直接调用插件的任何函数**，插件也不收到 UI 事件对象。

### 4.4 面板与主题的渲染

- **面板**：完全沿用 `plugin-spec.md` §8.2/§8.4（10 widget 白名单、≤64 KiB、刷新节流 100 ms、不可见不推送）；
  本规格只补一条：`button.command` / `doc_link.node_id` 同样走命令表与节点 id，**不直连插件函数**。
- **主题**：合并顺序 = `内置 base（light/dark）` → `插件主题 tokens（覆盖）` → `宿主运行时态（禁用/焦点等）`。
  一个时刻只有**一套**插件主题生效；主题切换不重启、不重排版（只换 UI 色；正文仍走引擎像素）。

### 4.5 双端一致性（不可协商）

- egui 与 ArkTS 渲染器消费**同一份 JSON 字节**；判据复用 `plugin-spec.md` §8.3 的
  `test_plugin_ui_manifest_identical_across_shells`（N18，**[待实现]**）。
- 两端**不许**各自补默认值、各自解释一套排序/隐藏规则；默认值只在本规格写一次（§4.2/§4.3）。
- 鸿蒙端若某控件无法实现（例如 `icon_text`），**降级规则写进本规格**（降级为 icon-only），
  而不是"各端自由发挥"。

---

## 5. Tier B（鸿蒙 wasm）约束

> 依据：`plugin-spec.md` §3.15 与 ADR-0021 §6；**UI 不给 Tier B 任何豁免**。

| 约束 | UI 扩展点下的含义 |
|---|---|
| 只交静态数据 | 三份 JSON 在加载时一次交齐；**运行期不得**用 UI 通道反复推大块数据（面板刷新仍受 §8.4 的 100 ms 节流与 64 KiB 限制） |
| 禁止数据加工 | 描述符里不得夹带文档文本/整篇节点；菜单/工具栏 `when` 只做谓词求值（宿主侧），不在 Python 里遍历文档 |
| `TIER_B_NODE_LIMIT = 128` | 面板若要展示节点列表，单次钩子累计搬入节点数 ≤128；超限 `MT-7034 tier_b_bulk`（`plugin-spec.md` §3.15.1） |
| 钩子预算 | Tier B 的 UI 相关调用（如面板刷新触发的 `on_selection_change`）按 §3.15.3 的**更严**预算；打字路径上的钩子在 Tier B 判 unsupported |
| 主题 | 纯静态 → **Tier B 完全支持**（这也是"声明式优先"在鸿蒙上的收益：自绘 UI 在 wasm 上既慢又不可能两端一致） |
| 自绘 UI | 本来就不做 → Tier B 不因此少任何能力（与 Tier A 等价） |

---

## 6. 实现时必须配的测试清单

> 全部 **[待实现]**：今天的 `crates/matia-plugin` 只有 T-063 骨架，presenter 侧没有 UI 类型。
> 测试名是**建议命名**（落地时可微调，但每条都要有）；断言方向写成"等式"以免出现"只测不崩"的假测试。

| # | 建议测试名 | 内容与等式断言方向 |
|---|---|---|
| 1 | `test_ui_menu_descriptor_roundtrip` | 合法 JSON → 解析 → 再序列化：**字段逐项相等**（`menus[i].id/command/slot/order/when` 全等），字节级稳定（两次序列化 `bytes == bytes`） |
| 2 | `test_ui_menu_unknown_field_rejected` | 在条目里加一个未知字段 → `Err(MT-7001)`；**断言合法条目数 = 0**（整份拒收） |
| 3 | `test_ui_menu_id_shape_is_namespaced` | 非法 id（无 `plugin.` 前缀 / 大写 / 超 64 字符）逐例 → 拒该条；合法 id 的 `plugin_id` 段 **==** manifest 的插件 id |
| 4 | `test_ui_menu_unknown_command_rejected` | `command` 指向未注册 id → 拒该条；指向内置真名（如 `file.open`）→ 通过 |
| 5 | `test_ui_menu_order_is_deterministic` | 两个插件同 `order` → 排序结果按 `plugin_id` 字典序；两次渲染的菜单 id 序列 **相等**（字节相等） |
| 6 | `test_ui_menu_when_is_declarative_only` | 3 种合法谓词全部解析通过；含 `&&`/`!`/函数调用/正则的表达式逐例 → 拒该条（`MT-7001`） |
| 7 | `test_ui_when_reuses_t064_parser` | 同一个谓词串在"命令表（T-064）"与"UI 校验器"两条路径求值结果 **相等**（同一实现，不是两套） |
| 8 | `test_ui_toolbar_requires_ui_menu_grant` | 无 `ui.menu` 授权 → 工具栏贡献数 **== 0**、菜单贡献数 **== 0**、命令注册数 **== 0**（逐项等式，不只测一条） |
| 9 | `test_ui_theme_token_whitelist` | 12 个 token 全给 → 全部生效（逐 token 相等）；任一未知 token → 拒该套；非法颜色（`red`/`#12`/`rgb(…)`）→ 拒该套 |
| 10 | `test_ui_theme_merge_order` | 内置亮色 + 插件主题覆盖 `ui.accent` → 生效值 **==** 插件值；未覆盖的 token **==** 内置值（逐 token 等式） |
| 11 | `test_ui_theme_requires_install_grant` | 插件未授权安装 → 主题不可选（列表数 == 0）；禁用插件 → 正在用的主题自动回退，回退后 `ui.accent` **==** 内置 base 值 |
| 12 | `test_ui_descriptor_limit_is_64kib` | 64 KiB 的合法 JSON 通过；+1 字节 → `MT-7025`（边界两侧各一条断言） |
| 13 | `test_ui_contribution_disappears_on_disable` | 禁用插件后：菜单项数、工具栏按钮数、命令数、主题数**全部 == 0**；重新启用后数量 **==** 禁用前的数量 |
| 14 | `test_ui_no_document_data_in_descriptor` | 属性测试：文档节点数从 1 增到 N，三份 JSON 的字节数**不变**（证明 UI 通道没搬文档数据进插件/描述符） |
| 15 | `test_ui_manifest_identical_across_shells` | 同一插件在 egui 与 ArkTS 两端取到的 UI JSON **字节相同**（复用 `plugin-spec.md` §8.3/N18；不重复实现） |
| 16 | `test_ui_panel_widget_whitelist_unchanged` | 面板描述符只认 §8.2 的 10 种 widget；加第 11 种 → 拒（防"v1 偷偷扩 widget"） |

**测试放置建议**：1–8 在 `crates/matia-presenter`（描述符与校验器落地处）；9–13 在 presenter/桌面壳交界；
14–16 在 `crates/matia-plugin` 或对拍矩阵（T-069。注意 T-069 的矩阵是运行时对拍，UI 一致性可并入 N18）。
**禁止**把"测试名"当成"实现了"——每条都带 `[待实现]` 标记，落地时逐个改状态。

---

## 7. 哪些明确不做（v1 边界 + M2 计划）

| 不做 | 为什么 | 最早什么时候 |
|---|---|---|
| **自绘 UI**（canvas / 自定义 widget / HTML / Markdown 渲染 / 内联脚本） | 违反 PRD §13.2"不允许写脚本"；两端不可能一致；H4 没有干净表达 | **M2 前不做**；M2 后要做需新 ADR（ADR-0022 §2/§6） |
| **自定义布局的拖拽换位** | S-17 已裁决"布局存用户配置、**拖拽换位 M2**"；它是宿主布局功能，**不是插件 UI 扩展点** | M2（宿主侧任务，非插件） |
| 主题改字号 / 字体 / 圆角 / 间距 / 控件结构 / 布局 | 只允许 12 个语义 token 覆盖（ADR-0022 §3.4） | 永不做（要改先改 ADR-0022） |
| 插件自带图片/字体/图标位图 | 外部资源 = 新的安全面（加载/体积/许可） | 需新权限 + 新 ADR |
| 插件指定任意父菜单/任意 UI 位置 | 锚点集合是宿主契约（§4.1）；放开等于布局 SDK | M2 视需求，且必须先改本规格 |
| 主题自动切换 / 插件改别人的主题 | 用户显式选择，插件只"提供"主题（§3.3） | 永不做 |
| 运行期插件"画界面"的 RPC（`ui.register_*` 传代码） | 同"自绘 UI"；v1 只吃静态 JSON | M2 前不做 |

**与 S-17（自定义布局）的边界一句话**：插件**不能**改布局结构；宿主自己做的"侧栏/底部可隐藏、布局存用户配置"
是桌面壳 UI 线的任务（S-17 已裁决），**不占**本规格的任务与验收。

---

## 8. 待确认点（设计/产品拍板后才算定稿）

| # | 待确认 | 现状 | 本规格的默认 |
|---|---|---|---|
| Q1 | 12 个 token 的**最终名字与值** | D-20 只定"~12 个语义色 token"，没有名单 | §1.3 的 12 个名字为候选；值由设计交付物定 |
| Q2 | icon 白名单最终名单 | 今天没有图标表 | §2.4 建议首批 12 个；由桌面壳 UI 线定稿 |
| Q3 | 菜单锚点是否够用 | v1 只有 `tools`/`view`/`help` 三个 | 先三个；要加锚点先改 §4.1 并加测试 |
| Q4 | `when` 是否需要布尔组合 | v1 只有 3 种单谓词；复杂可见性用不上 | 不支持 `&&`/`||`/`!`；要扩与 T-064 一起改（同解析器） |
| Q5 | 主题是否要预览图/缩略图 | 插件包可带 `assets/`（`plugin-spec.md` §9.1），但 v1 UI 描述符不引用外部图片 | 不做缩略图（外部资源是权限面） |
| Q6 | 权限拆细（`ui.toolbar`/`ui.panel`/`ui.theme`） | 代码 7 个权限、`plugin-security.md` 规划 19 个；拆一次要全量重签 | v1 不拆（ADR-0022 §3.3）；要拆先改安全文档单一真源 |

---

## 9. 交叉引用索引（改一处必须回看的地方）

| 你在改 | 必须同时看 | 为什么 |
|---|---|---|
| 描述符字段/上限 | [`plugin-spec.md`](plugin-spec.md) §8.2（面板 64 KiB / 10 widget）、§8.4（刷新协议） | 复用而非重复定义；两处上限必须一致 |
| `when` 语法 | `plugin-spec.md` §8.1、`work-split.md` T-064 | 解析器唯一实现在 T-064；本规格只允许 3 种谓词 |
| 权限名 | [`plugin-security.md`](plugin-security.md) §2.1、`crates/matia-plugin/src/permission.rs` | 权限单一真源 vs 代码现状（7 个）的漂移，见 ADR-0022 §6 |
| manifest `[ui]` 段 | `plugin-spec.md` §9.2、`crates/matia-plugin/src/manifest.rs` | manifest 校验规则与未知字段处理要一致 |
| Tier B 行为 | `plugin-spec.md` §3.15、[`plugin-harmony-plan.md`](plugin-harmony-plan.md) | 128 节点上限 / 200ms·2000ms 预算 / fuel 闸 |
| H4 边界 | [`standards/01-api.md`](standards/01-api.md) §2.1 B-1、AGENTS.md H4、ADR-0022 §4 | UI 不得成为文档内存的新入口 |
| 内置命令/插件命令 | [`command-catalog-50.md`](command-catalog-50.md)、`plugin-spec.md` §8.1/§8.5 | 插件命令不进 230；菜单/工具栏只引用命令 id |
| 落地任务 | `work-split.md` T-064、[`worker-requests.md`](worker-requests.md) R-09、`plugin-spec.md` §10.1 "新增 B" | 描述符下沉是 T-064 的前置；双端渲染器是独立任务 |
