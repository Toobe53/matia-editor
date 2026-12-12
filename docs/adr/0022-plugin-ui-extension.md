# ADR-0022：插件 UI 扩展点——先声明式描述符 + 宿主渲染，自绘 UI 留 M2

- **日期 / Date**：2026-12-13
- **状态 / Status**：**已接受（Accepted）**——依据 D-18 / D-20 的老板裁决；本 ADR 只把边界、权限与"什么留到 M2"写死
- **决策人 / Decision owner**：**<待填：项目负责人（老板）>**　**评审人 / Reviewers**：**<待填：架构 / 桌面壳 owner>**
- **关联 / Related**：D-18、D-20（`Matia-开工决策台账.md`）；ADR-0019（插件引擎立项）；ADR-0021 §6（Tier B 三条硬约束）；
  `docs/dev/plugin-spec.md` §8（命令与 UI 扩展）/§9.2（manifest）/§3.15（Tier B 限制）；
  `docs/dev/plugin-security.md` §2.1（权限枚举单一真源）；`docs/dev/desktop-shell.md`（R1–R5）；
  `docs/dev/spec-gaps.md` S-16 / S-17 / S-18；`docs/dev/work-split.md` T-064；`docs/dev/worker-requests.md` R-09
- **落地 / Implementation**：数据形状与校验在 `docs/dev/plugin-ui-extension.md`（规格）；
  任务 = T-064（`presenter/plugin_cmds.rs` 动态命令表）+ R-09（描述符下沉，解 presenter → matia-plugin 的反向依赖）
  + `docs/dev/plugin-spec.md` §10.1 的"**新增 B：UI 描述符 + 双端渲染器 + ABI v3**"；
  manifest UI 段解析的任务号待 owner 分配（**不在这里编任务号**）

---

## 1. 背景 / Context

**D-18 的原始要求**：界面参照 VS Code——简洁高效、支持多主题、自定义布局、**自定义工具包（可通过插件开发）**。
**D-20 的落地裁决**：插件 UI **先做声明式**（菜单/命令/主题 JSON，宿主渲染）；**任意自绘 UI 留 M2**；
D-20 同时明确：这会动到 H4 边界，因此**需要一篇新 ADR**（即本篇）。D-18/D-20 同时把三条规格缺口标为已裁决：
S-16（主题系统：内置亮/暗 2 套 + 插件可加 JSON 主题；~12 个语义色 token；切换不重启）、
S-17（VS Code 式布局：活动栏/侧栏/画布/底部面板/状态栏；**拖拽换位 M2**）、
S-18（插件 UI 扩展点，即本篇）。

**为什么这不是插件引擎的附属功能**：`plugin-spec.md` 开头把插件定义为"把软件变成行业专用工具"的能力。
只给后端文档 API，插件只能"批量改文档"；给 UI 扩展点，插件才能长出自己的工作流（题目编号面板、
参考文献格式选择器、教辅工具包）。D-18 的"自定义工具包"四个字，本质上就是**插件能否贡献 UI**。

### 1.1 今天的事实（**"已决定 ≠ 已支持"，逐行给出处**）

| 项 | 今天的真相 | 出处 |
|---|---|---|
| 插件引擎骨架 | **已落地**（T-063：manifest/权限/生命周期 + Mock 运行时端口；`crates/matia-plugin` 存在，真 Tier A/B 后端未接） | `crates/matia-plugin/`、AGENTS.md 地基表 |
| 插件命令独立表 | **规格有、代码没有**：`presenter/plugin_cmds.rs` **不存在**，T-064 未做 | `plugin-spec.md` §8.1；`work-split.md` T-064 |
| 面板描述符 | **规格有**：10 种 widget 白名单、≤64 KiB、禁自绘 canvas/脚本 | `plugin-spec.md` §8.2 |
| 菜单项 / 工具栏按钮 | **只有方法名**：`ui.menu(item: MenuSpec)` / `ui.toolbar(btn: ToolbarSpec)`，`MenuSpec`/`ToolbarSpec` 的字段**一个都没定义** | `plugin-spec.md` §3.10 |
| 主题 | **0 行代码、0 行规格**：D-20 只给方向（亮/暗内置 + 插件 JSON 主题 + ~12 语义 token）；桌面壳只有零散占位色常量 | `spec-gaps.md` S-16；`crates/matia-desktop/src/edit_view.rs` 的 `CARET_COLOR` 注释（占位） |
| manifest 的 UI 段 | **没有**：`crates/matia-plugin/src/manifest.rs` 只解析 `[plugin]/[hooks]/[[commands]]/[limits]/[wasm]/[undo]`，无 `[ui.*]`/`[themes]` | `crates/matia-plugin/src/manifest.rs` |
| 权限 | **代码里 7 个**：`doc.read`/`doc.write`/`ui.menu`/`fs.read`/`fs.write`/`net`/`exec`；UI 相关只有 `ui.menu`（注释把范围写成"注册菜单/面板等 UI 扩展"） | `crates/matia-plugin/src/permission.rs` |
| 双端消费 | **规格有**：一份描述符、两个渲染器、ABI v3 增量 | `plugin-spec.md` §8.3 |
| H4 边界 | **已定**：插件不得直接碰文档内存；但 UI 是**新增面**，"描述符里能不能带数据/回调"没有裁决 | AGENTS.md H4；`docs/dev/standards/01-api.md` STD-A17 / §2.1 B-1 |
| Tier B | **已定三条硬约束**（禁数据加工 / 200ms·2000ms 预算 / fuel 第一道闸）；UI 不能变成绕过它们的后门 | `plugin-spec.md` §3.15；ADR-0021 §6 |

> 另有一处**已被取代的旧结论**：`docs/dev/product-boundary.md` §2.5 曾写"自定义主题 / skinnable UI：不做"。
> D-18/D-20 之后这句话**作废**（D-20 明确"内置亮/暗 + 插件可加 JSON 主题"）；本文以台账为准。
> 该段是 `product-boundary.md` 的历史记录，**不改它**（那是它的 owner 的事），但引用时必须带上这条更正。

---

## 2. 选项 / Options

判据只有三条：**能不能四端一致**（STD-P08 / PRD §13.2"同一断点下不同设备必须长得一样"）、
**会不会破坏 H4**（插件拿不到宿主内存/上下文）、**今天有没有真实需求驱动**（没有案例就不为"以后可能"付复杂度）。

| 方案 | 能做到什么 | 代价 | 风险 | 结论 |
|---|---|---|---|---|
| **A 声明式描述符 + 宿主渲染** | 菜单项、工具栏按钮、命令、面板（既有 10 widget）、主题 token 覆盖；插件只交 **JSON 数据**，egui 与 ArkTS 各渲染一份 | 表达力有上限：任意图表/自由画布/复杂交互做不到；两端各写一个渲染器 | 描述符校验不严 → 插件可借 UI 通道夹带数据（需规格写死 + 测试） | **采用（v1）** |
| **B 插件自绘 UI** | 任意界面：可嵌入 egui 上下文或 ArkTS 组件树，插件自己画 | 插件要写两套 UI 代码（egui + ArkTS），或引入"壳层解释器"；渲染在宿主 UI 线程/进程里，崩溃即界面崩溃 | 正面违反 PRD §13.2"不允许写脚本"；两端不可能长得一样；H4 出现新缺口（插件拿到 UI 上下文/文档内存） | **不做（M2 前）** |
| **C 混合（声明式为主 + 自绘槽位）** | A 的表达力 + 有限的 B（例如"图表槽位"只收数据、宿主画图） | 两套路径、两倍测试矩阵；每一类槽位都要单独定协议 | 槽位会不断被要求扩大，最终等于 B 的后门 | **M2 后按需再评估**，届时须新 ADR |

**否决 B 的核心理由（不是"太难"，是"方向错"）**：
PRD §13.2 对面板的规定是"面板内容由 `panel.id` 决定……**不允许写脚本**；同一断点下不同设备必须长得一样"。
`plugin-spec.md` §8.2 把这条继承给插件 UI：widget 白名单 10 种、禁 canvas/HTML/内联脚本。
如果允许插件自绘，等于让壳层变成**插件代码的解释器**——egui 与 ArkTS 必须各跑一套插件代码，
"两端一致"这条地基（ADR-0011 / STD-P08）当场失效。而且自绘要求插件在宿主 UI 线程里执行，
H4（插件不碰宿主内存）没有干净的表达方式。

**为什么 C 也先不做**：今天没有任何一个真实插件案例需要自绘（示例插件是"题目编号/参考文献/Excel 导入"，
全部是表单 + 按钮 + 表格）。等 M2 有 3 个以上"声明式确实表达不了"的案例，再按推翻条件 1 重评。

---

## 3. 决定 / Decision

**采用 A：v1 只做声明式 UI 扩展，全部由宿主渲染。**

### 3.1 允许的四类贡献（全部是数据，不是代码）

| 贡献 | 形态 | 渲染方 | 规格位置 |
|---|---|---|---|
| **菜单项** | JSON `MenuItem`（标题/命令 id/锚点/顺序/`when`/icon 名） | 宿主（egui `menu_button` / ArkTS 菜单） | `plugin-ui-extension.md` §1.1 |
| **工具栏按钮** | JSON `ToolbarButton`（同上的最小集） | 宿主 | `plugin-ui-extension.md` §1.2 |
| **命令** | 沿用 `plugin-spec.md` §8.1 的插件命令表（`plugin.<id>.<name>`，不进内置 230） | 命令面板 / 菜单 / 快捷键共用 | `plugin-spec.md` §8.1 |
| **主题 token 覆盖** | JSON `ThemeContribution`（对 ~12 个语义色的覆盖，不是样式表） | 宿主 | `plugin-ui-extension.md` §1.3 |

**面板**沿用 `plugin-spec.md` §8.2 的既有描述符（10 widget 白名单、≤64 KiB、刷新节流 100 ms），本 ADR 不重复定义，
只补一条：面板里的 `button.command` / `doc_link.node_id` 走**命令表与节点 id**，不直连插件函数（与 §8.2 一致）。

### 3.2 五条写死的规则

1. **插件只交数据**：UI 描述符里**只能**出现 JSON 值、i18n 文案 map、已注册的命令 id、`when` 声明式谓词、
   内置 icon 名、颜色值。**不允许**内联脚本/表达式/函数引用/外部图片 URL/data URI（PRD §13.2 同一条）。
2. **宿主渲染、两端同源**：桌面 egui 与鸿蒙 ArkTS 消费**同一个 JSON**，各自只做"读数据 → 画控件"，
   **不许各自解释一套**（判据复用 `plugin-spec.md` §8.3 的 `test_plugin_ui_manifest_identical_across_shells`）。
3. **失败隔离**：单条贡献校验失败（未知字段/未知命令/未知 token/超长）→ **只拒这一条**并记日志，
   插件其余功能不受影响；坏描述符不得让宿主 panic 或界面空白。整份 UI 段非法 → 整插件加载失败（`MT-7001`）。
4. **权限用现有 `ui.menu`，不新增权限名**（见 §3.3）。
5. **自绘 UI / 自定义布局拖拽**：明确不做，留 M2；M2 前要做必须再写 ADR 且先过"两端一致 + H4"两关。

### 3.3 权限语义：为什么 v1 只用 `ui.menu`、主题为什么不加权限

**现状**：`crates/matia-plugin/src/permission.rs` 的枚举是 **7 个**权限，UI 相关只有一个 `ui.menu`，
注释已经把它的范围写成"注册菜单/面板等 UI 扩展"。`plugin-spec.md` §9.2 示例里出现的 `ui.command`、
`plugin-security.md` §2.1 规划的 `ui.toolbar`/`ui.panel`/`ui.status`/`ui.dialog`/… **都还不在代码里**。

**决定**：

- v1 的四类声明式贡献（菜单/工具栏/命令注册/面板注册）**统一由 `ui.menu` 覆盖**。
  理由：菜单项与工具栏按钮是同一个东西的两种渲染位；再拆权限名要改枚举——而**权限集属于被签名内容**
  （`plugin-security.md` §2.1 硬规则 2），拆一次就要让**所有已装插件重签**。今天没有这个必要。
- **主题不新增权限**：主题贡献是"只改观感"的静态数据，不读文件、不出网、不碰文档；而且它在**安装时**
  就能被宿主静态校验完。保守方案：**主题随插件安装授权**——用户安装/授权该插件时，
  授权清单里明确列出"会添加主题"，选中插件主题是用户的显式操作（不是插件自动切换）。
  若未来主题允许引用外部图片/字体，则必须升级为独立权限项并重审（推翻条件 3）。
- **将来要拆细**（`ui.toolbar`/`ui.panel`/`ui.theme`）：先改 `plugin-security.md` §2.1（单一真源），
  再改 `permission.rs`，同版本做一次"升级后权限变多必须重授权"的迁移（与 S-13 的已裁决口径一致）。
  **本 ADR 不做这次拆分。**

### 3.4 主题的边界（写死，防止"主题"变成第二个布局引擎）

- 主题**只能覆盖语义色 token**（~12 个：背景/面板/画布/前景/次要前景/禁用前景/强调/选区/边框/焦点/光标/状态栏），
  **不能**改字号、字体、圆角、间距、控件结构、菜单顺序。
- "内置亮/暗 2 套"是基线；插件主题是**叠加在某个内置 base 上的覆盖**，不是从零定义整套 UI。
- 切换主题**不重启、不重排版**（只换 UI 颜色；正文仍走引擎像素，不受主题影响）。

---

## 4. H4 边界怎么套到 UI / H4 boundary applied to UI

**H4 原文**：插件**直接碰文档内存**（把 `&mut Tree` / `&mut Node` 交给插件、插件侧跨 FFI 持有节点指针）
是硬禁令，只许经文档 API。**UI 是新增面**，本节回答的是"UI 会不会成为绕开 H4 的后门"。

**答案：不会——只要坚持"插件只交数据、宿主渲染、点击经命令表"这三件事。** 逐条映射：

| UI 面 | 允许（H4 内） | 禁止（H4 外 / 越权） | 违反后的后果 |
|---|---|---|---|
| 菜单项 / 工具栏按钮 | JSON 描述符 + **已注册命令 id** + 声明式 `when` | 描述符里放表达式/脚本/闭包/回调地址；"点我时直接执行插件函数" | 等于把 UI 变成解释器（PRD §13.2）；且绕过事务/撤销/权限检查 |
| 面板内容 | `plugin-spec.md` §8.2 的 10 种 widget + 数据 | 自绘 canvas / HTML / 内联脚本 / 外部图片、字体 | 两端长得不一样；渲染在宿主进程里，崩溃即界面崩溃 |
| 主题 | 12 个语义 token 的颜色覆盖 | 改布局/字号/字体/控件树；引用外部资源 | 破坏"两端一致"+ 引入未审计的资源加载面 |
| 点击事件 | 命中 `command` → **宿主**执行 → 走事务/撤销/权限 | 插件直接改 UI 状态、直接改文档、直接开窗口 | H4 本体（文档内存）+ 撤销栈错乱（ADR-0019 独立撤销栈） |
| 描述符里的文档数据 | 只允许 **`NodeId` 字符串**（如 `doc_link.node_id`）；数据由宿主按需提供 | 插件把整篇文档的节点文本塞进 UI 描述符再"顺手处理" | 绕过 §3.15 的数据加工禁令（Tier B 上尤其致命） |
| 运行上下文 | 插件进程/worker 里没有 `egui::Context`、没有 `Tree` | `ui.*` 的参数里出现 `&Tree`/`&mut Node`/`*mut`；宿主导出 UI 绘制接口给插件 | 与 STD-A17 的公开面登记冲突，评审必打回 |

**一句话版本**：**UI 描述符是"给宿主看的订单"，不是"插件操纵界面的手柄"**。
插件能决定"加一条菜单项、点了执行哪个已注册命令、用什么颜色"，不能决定"怎么画、谁的内存、什么时候执行"。

**Tier B 的额外要求**（与 §3.15 同一条纪律，不因 UI 放宽）：
- UI 描述符只能是**静态数据**（加载时一次性交齐），不得在渲染回调里做数据加工；
- 面板里若要列节点，节点数受 `TIER_B_NODE_LIMIT = 128` 与钩子预算约束（`plugin-spec.md` §3.15.1/§3.15.2）；
- 主题是纯静态 → Tier B 完全支持（这也是"声明式优先"在鸿蒙上的额外收益）；
- 自绘 UI 本来就不做 → Tier B 没有"因为做不了 UI 而功能缩水"的问题。

---

## 5. 宿主侧的数据形状放哪（落地前提，今天 0 行）

**R-09 的结**（`docs/dev/worker-requests.md`）：T-064 的 `presenter/plugin_cmds.rs` **不得依赖 `matia-plugin`**
（ADR-0006 的依赖方向：presenter 不能背插件运行时），但描述符类型现在**住在 matia-plugin**。
所以落地顺序必须是：**先把描述符下沉成 core/presenter 的共享数据形状**，再做 T-064 与双端渲染器；
否则 T-064 一写就反向依赖，CLI/FFI 会被迫背插件运行时。

| 数据 | 今天在哪 | 应该在哪（[规格要求]） |
|---|---|---|
| `MenuItem` / `ToolbarButton` / `ThemeContribution` / `Descriptor` | **不存在**（只有名字） | presenter（或 `matia-core` 的纯数据类型），**不含任何 `matia-plugin` 依赖** |
| 校验器（id 形状/未知字段/长度上限/`when` 解析） | 不存在 | presenter；`when` 解析器与 T-064 的 `plugin_cmds.rs` 共用**同一个实现**（不许两套） |
| manifest 的 `[ui.*]` / `[[themes]]` 解析 | 不存在（`manifest.rs` 无 UI 段） | `crates/matia-plugin/src/manifest.rs` 扩展 + 拒绝未知字段的校验 |
| 双端渲染器 | 不存在 | `matia-desktop` 的 egui 渲染器 + ArkTS 壳的对应渲染器（ABI v3 增量，`plugin-spec.md` §8.3） |

本 ADR 只裁决"它是数据、归宿主渲染、权限怎么算"；**字段表与校验规则不在本 ADR**，见
[`plugin-ui-extension.md`](../dev/plugin-ui-extension.md)。

---

## 6. 后果 / Consequences

**解锁**：

- 插件可以用**纯数据**长出菜单项、工具栏按钮、命令面板条目、主题——"自定义工具包"有了一条可实现的窄路。
- 四端一致有保证：同一份 JSON 两个渲染器消费，不需要插件写跨端 UI 代码（这也让 Tier B 不掉队）。
- 安全边界干净：UI 通道不新增文档内存访问面，H4 无需改写，只需在评审清单里加"描述符不得含脚本/数据加工"。
- 主题让"亮/暗 + 插件 JSON"在**同一套 token**上落地，不用为每个插件单独适配界面。

**代价（每一条都要有人做，**今天全是 0 行**）**：

| 代价 | 谁做 | 判据 |
|---|---|---|
| 描述符类型下沉 + 校验器（解 R-09 反向依赖） | D-PR（presenter） | 新测试：`grep -rn 'matia_plugin' crates/matia-presenter/` 为 0；`cargo tree -p matia-presenter` 无 matia-plugin |
| 动态命令表 + `when` 解析器（T-064） | D-PR | `test_plugin_command_id_prefixed` 等（`plugin-spec.md` §10.2 N1/N2） |
| manifest UI 段解析 + 拒绝未知字段 | D-PR / matia-plugin owner | 新测试：未知字段 → `MT-7001`；任务号待分配 |
| 双端渲染器（egui / ArkTS）+ 一致性测试 | 桌面壳 + 鸿蒙壳 | `test_plugin_ui_manifest_identical_across_shells`（N18，`[待实现]`） |
| 主题系统本身（内置亮/暗 + token 化） | 桌面壳 UI 线（S-16 已裁决） | 本 ADR 只定"插件主题怎么贡献"；token 的**最终名字与值**由设计交付物定 |
| `ui.menu` 的授权文案与安装 UI | 插件引擎 + 安全 owner | 授权清单要列出"添加菜单/工具栏/面板/主题" |
| Tier B 侧：只在加载时收静态描述符 | matia-plugin（wasm 侧） | 描述符字节数在两次运行间一致（确定性） |

**不做（明确写出来，免得被读成"以后顺手就做"）**：

- 插件自绘 UI（canvas / 自定义 widget / HTML 渲染）——**M2 前不做**，M2 后要做需新 ADR。
- 自定义布局的拖拽换位——属宿主功能（S-17 已裁决"拖拽换位 M2"），**不是**插件 UI 扩展点。
- 主题改字号/字体/布局/控件形状——永不做（只允许 token 覆盖）。
- 插件在描述符里执行代码、访问外部资源——永不做（PRD §13.2）。
- 新增 `ui.toolbar` / `ui.theme` 等细粒度权限——**本次不做**（见 §3.3 的重签成本）。

**已知漂移（记录在案，交 owner 处理）**：

1. `plugin-spec.md` §9.2 的 manifest 示例用了 `ui.command`，但 `permission.rs` 的 7 个权限里没有它
   → 拿该示例做 manifest 会被"未知权限拒绝"打回。v1 口径：**UI 相关统一写 `ui.menu`**；
   示例文本的修正属 `plugin-spec.md` 的 owner。
2. `plugin-spec.md` §9.2 有 `[ui.panel]` 段，但 `manifest.rs` 还没有 UI 段解析 → 落地任务（见上表）。
3. `plugin-security.md` §2.1 的 19 个权限名是**规格**，代码是 7 个 → 本文按**代码现状**（7 个）写权限映射，
   不按规格的将来时写。

---

## 7. 推翻条件 / Reversal conditions

1. **若出现 ≥3 个真实付费插件案例，声明式确实表达不了**（例如必须画交互式图表/自由画布）：
   重新评估方案 C；**自绘 UI 仍必须在沙箱里、仍要过"两端一致 + H4"两关**，且需要新 ADR。
2. **若 ArkTS 端无法用同一份 JSON 渲染出与桌面一致的界面**（一致性测试连续两批失败）：
   退为"桌面端支持 UI 扩展、鸿蒙端在 manifest 里判 unsupported"（功能降级写进 `platforms`），
   而不是让两端各解释一套。
3. **若主题需要引用外部图片/字体/资源**：主题从"随安装授权"升级为独立权限项，走安全文档的权限流程与重签。
4. **若单靠 `ui.menu` 无法表达风险**（例如"菜单项能一键触发 `exec`"）：按 `plugin-security.md` §2.1 拆细权限，
   一次性重签并做"权限变多须重授权"的迁移。
5. **若 UI 描述符被用来夹带文档数据**（违反 §4 表格最后一行，实测超体积/超预算）：
   限制描述符只能引用命令 id 与 `NodeId`，并把"描述符字节数与文档规模无关"升级为门禁测试。
