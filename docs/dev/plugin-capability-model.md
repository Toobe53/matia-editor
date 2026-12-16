# 插件能力模型（plugin-capability-model）：调用引擎全部能力 + 定义行业工作区

> **这份文件解决什么**：ADR-0027 落地成可执行规格——插件能调用哪些内核能力（五域）、三档运行时、
> 工作区描述符 schema、行业模板、宿主保证与验收。
> **基线**：ADR-0019（立项）、ADR-0021（三档运行时）、ADR-0022（UI 描述符）、ADR-0026（内核五域）、ADR-0027（本模型）。
> **口径**：今天 `matia-plugin` 只有骨架 + Mock 端口（真实运行时 S-20 未接）；本文是**目标规格**，不是"已支持"。

---

## 1. 一句话

**插件 = 内核五域的能力使用者 + 行业工作区的定义者**：它不改内核，但可以像内置工作区一样调用
排版/矢量/图像/动画/导出，定义自己的面板、命令与数据，把 Matia 变成某个行业的专用工具。

## 2. 能力矩阵（按内核五域 + 系统域）

权限名沿用 `crates/matia-plugin/src/permission.rs`（7 个既有），**扩展**如下（新权限需在 manifest 声明、安装时授权）：

> **2026-12-14 D-23.6 修订**：插件**全平台能力对等**。下表不再按平台分列能力；运行时实现（Tier A/B/C）
> 只影响**性能**与**系统策略**，不影响能力可用性（详见 §3）。

| 域 | 能力（插件 API） | 方法数 | 权限 | 全平台 |
|---|---|---|---|---|
| **doc** | `get_node/walk/children/get_text/get_props/set_props/set_text/insert/remove/move/selection/transaction` | 12 | `doc.read`/`doc.write` | ✅ |
| **layout** | `page_count/page_geom/block_geom/line_geom/outline/notes/diagnostics/request_relayout` | 8 | `layout.read` | ✅ |
| **graphics** | `figure_create/figure_update/path_build/path_transform/measure/snap_query/export_svg/export_tikz/asset_define/constraint_check` | 10 | `graphics.write` | ✅（素材约束由宿主校验） |
| **image** | `decode/metadata/thumbnail/crop/mask/resize/icc_convert/adjust/filter` | 9 | `image.read`/`image.write` | ✅ |
| **anim** | `timeline_create/track_add/keyframe_add/easing_set/trigger_set/sample/export_mdeck` | 7 | `anim.write` | ✅ |
| **export** | `export(fmt, opts)`、`read_layout_view`、`write_file`（自定义格式自己写） | 3 | `export.*`/`fs.write` | ✅（内置格式由内核；插件格式自己写文件） |
| **compute** | `sum/mean/median/std/matrix/mul/unit_convert/round/decimal` | 9 | 无（宿主沙箱） | ✅ |
| **ui** | `command_register/menu_register/toolbar_register/panel_register/status_register/theme_set/workspace_register` | 7 | `ui.menu`/`ui.workspace` | ✅（声明式） |
| **system** | `fs_read/fs_write/fs_list/net_get/exec`（受权限与平台策略） | 5 | `fs.*`/`net`/`exec` | ⚠️ 受系统策略（移动端 `exec` 默认禁；能力不阉割，但需声明并由宿主解释） |

**计数**：五域 + export + compute + ui 合计 **65 个方法**；system 另 5 个受平台策略约束。
**全平台同一能力面（目标）**：桌面、移动、鸿蒙都暴露这 65 个方法，只允许性能差异，不允许出现"桌面专用"能力。

**P1-a 进度：20/65 个 Rust 类型化宿主端口通过 Mock 验证**。这不代表插件运行时或五域真实后端已全面接入；未列方法不计入本批。

| 域 | 已验证端口 | 权限 | 状态 |
|---|---|---|---|
| doc（6） | `doc.get_node`、`doc.walk`、`doc.children`、`doc.get_text`、`doc.get_props`、`doc.selection` | `doc.read` | 复用 presenter 文档端口；v1 属性投影为空 |
| layout（2） | `layout.page_count`、`layout.page_geom` | `layout.read` | Mock 可测，真实后端待接 |
| export（1） | `export(fmt, opts)` | 按格式 `export.pdf` / `export.svg` / `export.html` | Mock 可测，真实后端待接；只返回字节，不写文件 |
| graphics（3） | `graphics.figure_create`、`graphics.path_build`、`graphics.measure` | `graphics.write` | Mock 可测，真实后端待接 |
| image（3） | `image.decode`、`image.metadata`、`image.thumbnail` | `image.read` | Mock 可测，真实后端待接 |
| anim（2） | `anim.timeline_create`、`anim.sample` | `anim.write` | Mock 可测，真实后端待接 |
| ui（2） | `ui.panel_register`、`ui.workspace_register` | 分别 `ui.menu` / `ui.workspace` | 声明校验和注册可测，真实 UI 待接 |
| compute（1） | `compute.sum` | 无（纯宿主计算） | 复用内核整数求和 |

**红线**：H4 不碰文档内存；一次调用 = 一个事务 = 一个 `Patch`；插件不许注册内置 `Exporter`；
三产物（PDF/SVG/HTML）不受插件影响；Tier B 不许把整篇文档搬进 Python（≤128 节点/钩子，超 `MT-7034`）。

## 3. 三档运行时（D-23.6 修订：能力对等，性能分级）

> **用户裁决（2026-12-14，Q6）**：插件**全平台支持（含移动端）**，**必须有调用 Matia 内核所有功能的能力**。
> 因此三档只决定"用什么运行时跑"，**不决定插件能调多少能力**：三档都暴露同样的 65 个方法。

| 档 | 运行时 | 能力面 | 典型性能 | 交付物 |
|---|---|---|---|---|
| **Tier A** | 桌面 CPython（pyo3，S-20）worker 进程；可装 C 扩展/numpy 等 | **全 65 方法**（含图形/图像/动画编辑） | 原生；钩子预算 200 ms | Python 包 `plugin.toml` + `__init__.py` |
| **Tier B** | 移动/鸿蒙 wasmi（pure-Python-on-wasm） | **全 65 方法**；图形/图像/动画等重活**宿主 RPC 代理执行**，wasm 侧只做规则与调度 | 单次钩子预算 2000 ms；无 C 扩展 | Python 纯包 + 声明 |
| **Tier C** | 无代码（宿主执行） | 声明式：命令别名/菜单/面板/工作区/主题/导出模板/素材库/动画转换模板 | 全平台一致；无运行时代码 | JSON（`workspace.json` + 规则） |

**判定与提示口径**：
- manifest `[plugin] tier = "a" | "b" | "c"` 只声明最低运行时要求；宿主按平台选**可用且最高**的档；
- **允许**出现"桌面用 Tier A、移动用 Tier B"的同一插件，**不允许**出现"移动端少一半能力"；
- 若某方法在 Tier B 由宿主代理，行为与 Tier A **必须逐字节一致**（同一 Rust 实现），只有耗时不同；
- 旧字段 `requires_tier_a` **废弃**（保留解析但忽略并告警），旧"Tier B 能力子集表"（`docs/dev/plugin-spec.md` §3.15）
  已被本节取代，实施时删除或标注。

## 4. 工作区描述符（插件定义行业工作区）

### 4.1 manifest 声明

```toml
[plugin]
id = "quizbank"
name = "教辅题库"
api_version = "2.0"
tier = "a"

[workspace]
id = "quizbank"
label = "题库"
default = false
panels = "workspace.json"      # 描述符（可内联或独立文件）
commands = ["quizbank.new", "quizbank.import", "quizbank.paper", "quizbank.answers", "quizbank.check"]
```

### 4.2 描述符 schema（`workspace.json`，v1）

```json
{
  "schema": "matia.workspace/1",
  "id": "quizbank",
  "label": "题库",
  "layout": {
    "dir": "ltr",
    "columns": [
      { "width": 244, "panel": "groups" },
      { "width": "1fr", "panel": "editor" },
      { "width": 268, "panel": "inspector" }
    ]
  },
  "panels": {
    "groups": { "kind": "outline", "source": "quizbank.groups", "title": "题组" },
    "editor": { "kind": "form", "title": "题目", "children": [
      { "kind": "text", "bind": "q.stem", "label": "题干" },
      { "kind": "list", "bind": "q.options", "label": "选项" },
      { "kind": "button", "label": "保存到文档", "command": "quizbank.apply" }
    ]},
    "inspector": { "kind": "props", "source": "quizbank.meta" }
  },
  "menus": [
    { "menu": "工具", "label": "生成试卷…", "command": "quizbank.paper" }
  ],
  "keybindings": [ { "key": "CmdOrCtrl+Shift+Q", "command": "quizbank.paper" } ],
  "data": [ { "id": "bank", "uri": "plugin://quizbank/bank.csv", "mode": "read" } ]
}
```

- **面板类型白名单（12 种）**：`outline` / `canvas`（只读视图 + 覆盖层）/ `props` / `list` / `table` / `form` /
  `log` / `preview`（页面预览）/ `timeline`（只读）/ `answer-sheet` / `stats` / `webview`（M3）。
- 未知字段/未知类型：忽略 + 日志 + UI 提示"插件需要更新"，**不崩溃**；
- 描述符限制：≤64 KiB、深度 ≤8、面板数 ≤32、字符串 ≤256 字符（超出拒绝并报 `MT-7xxx`）；
- 工作区入口自动出现在顶栏工作区切换器；用户可在设置里隐藏/排序/设为默认；卸载插件即移除；
- **插件不得注入可执行 UI**：Dart 渲染器只按白名单 kind 渲染，不执行描述符里的代码/URL（`webview` 仅 M3 白名单域名）。

### 4.3 三端一致判据

同一描述符在三端必须渲染出同一**语义树**（面板数量/类型/绑定/命令）；列宽按断点自适应（compact 变抽屉）。
golden 测试按"结构快照"比对，不比对设备像素密度。

## 5. 行业模板（能力 → 场景映射）

| 行业 | 关键能力 | 典型插件 | 工作区形态 |
|---|---|---|---|
| 教辅出版 | doc 编号 + layout 目录 + compute 统计 + ui 工作区 | 题库/讲义/答案册 | 左题组 / 中题目编辑 / 右统计 |
| 学术论文 | doc props + layout 引用 + export | GB/T 7714、APA、IEEE 格式切换 | 左大纲 / 中正文 / 右参考文献 |
| 工程制图 | graphics 参数化图 + image 裁剪 + export SVG/TikZ | 物理图库/流程图/标注 | 左图库 / 中画布 / 右参数 |
| 法律文书 | doc 条款编号 + layout 校验 + export | 合同模板、条款引用检查 | 左条款树 / 中正文 / 右合规检查 |
| 企业报告 | image 批处理 + anim 模板 + export | 月报/年报生成器 | 左数据源 / 中报告 / 右发布 |
| 教学演示 | anim 时间轴 + ui 工作区 | 课件动效包 | 左页列表 / 中舞台 / 下时间轴 |

## 6. 宿主保证（插件作者可依赖）

1. **事务**：每次调用一个事务，宿主算 diff；失败/超时/崩溃 → 全量回滚，文档与撤销栈不变；
2. **隔离**：Tier A 进程外（崩溃不影响宿主）；Tier B wasm 沙箱（fuel + deadline）；
3. **预算**：单钩子 200 ms（桌面）/2000 ms（鸿蒙）；Tier B 单钩子搬运 ≤128 节点；超时中止 + 用户提示；
4. **权限**：安装时展示、首次授权可记住、升级权限变多须重授权；`fs.write` 限插件专属目录；
5. **命名空间**：命令 `plugin.<id>.<name>`；撤销独立桶；主题/工作区/快捷键互不覆盖（冲突按安装顺序 + 用户选择）；
6. **确定性**：插件版本进缓存 key；插件不得引入非确定性（时间/随机数须用宿主 API 种子）；
7. **开发**：`matia plugin run <dir>` 热加载 + 日志；`matia plugin check` 静态校验（权限/描述符/预算/兼容性）。

## 7. 验收（每个能力面都要有测试）

| 判据 | 测试 |
|---|---|
| 五域 API 各有 e2e | `plugin_capabilities_*.rs`：编号/参考文献/题库/图形/图像/动画各 1 个示例插件 |
| H4 | `grep` 插件 API 公开签名无 `Tree/Node` 指针；崩溃回滚测试 |
| 三端一致 | Tier A 与 Tier B 对同一文档跑同一规则，输出字节一致（能力子集内） |
| 工作区描述符 | 12 种面板渲染 golden（三端结构快照）；非法描述符拒绝测试 |
| 预算 | 超时/超节点/超内存 → 中止 + 回滚 + 提示 |
| 性能 | 编号 200 题 ≤1 s（桌面）/≤5 s（鸿蒙）；不得拖慢排版 >10% |

## 8. Q6/Q7/Q9 已拍板（2026-12-14 D-23）

| # | 最终口径 |
|---|---|
| Q6 | 插件**全平台能力对等（65 方法）**，含移动/鸿蒙；取消能力阉割与 `requires_tier_a`；重活由宿主 RPC 代理，S-20 仍是唯一真实运行时前置 |
| Q7 | 工作区**12 面板白名单拼积木**，不执行描述符中的代码/URL（H7）；`webview` 仍按 M3 评估，v2 不启用 |
| Q9 | 测试四层 + 迁移期双基准；插件 SDK 维持 Python 优先 + JSON 声明式，C# 留到第二阶段 |

## 9. 素材库与素材属性（D-23.4，规范见 `docs/dev/asset-library-spec.md`）

> 用户原话（m02424）：「插件可以定义素材库，给不同的素材定义属性（比如定义了一个烧杯，设定烧杯图像里只能装
> 液体，符合一些实验属性，不能穿模（排版错误））」。

**三件事**：

1. **素材库**：插件用 `asset_library.json`（`matia.asset-library/1`）声明一组可复用素材——参数化图形实例、
   图片、组合体；素材可带 slots（可替换文本/图片位）与默认样式。
2. **素材属性**：每个素材带 typed attributes（如 `capacity=250ml`、`material=glass`、`subject=chemistry`），
   属性对排版可见（题注/图注/校验/筛选都能用），不是插件私有备注。
3. **约束**：插件声明约束，**宿主在放置/排版/保存前校验**（插件代码不参与校验路径）：
   - `inside(slot, [深色液体])`——烧杯只能装液体；
   - `not_overlap(self, others)`——两个烧杯不能叠放穿模；
   - `capacity(slot) ≥ volume(holder)`——液体体积不超过容器容量；
   - `coupled(a, b, min_gap)`——装置与支架的距离约束；
   - `limits(attr, min, max)`——通用数值范围。

**违规表现**：不是崩溃也不是静默修正，而是**排版错误**（`MT-8601` 穿模/`MT-8602` 容量超限/`MT-8603` 属性缺失/
`MT-8604` 素材版本不匹配……），带节点 id、几何、冲突对象与修复建议，进入诊断面板（见 06-settings 同款诊断区）。

**插件 API**：`graphics.asset_define(library_json)`、`graphics.constraint_check(node)`；素材库面板由
`ui.panel_register` 用 12 面板白名单里的 `list` + `table` + `preview` 组合。

**验收**：素材库加载/哈希校验；六种约束各有正反测试；穿模诊断可定位可修；确定性（同输入同诊断）。
**非目标**：物理仿真、自由手绘素材、插件执行任意校验代码。

## 10. 动画元数据与插件转换（D-23.5，规范见 `docs/dev/mta-animation-spec.md`）

> 用户原话（m02424）：「导出的是元数据，软件默认是浏览器播放包，通过插件可以转成各种动画文件（mta 需要一个
> 类似于 flash 那样的动画规范，由于内核开源，任何人都可以开发 mta 动画播放与交互器）」。

**内核职责**：
- `.mta` 内保存完整时间轴/关键帧/触发器（ADR-0015 已定：动画 = 布局在时间上的采样，PDF 忽略）；
- 发布时导出**元数据** `anim.json`（`matia.anim/1`）+ 默认 `.mdeck` 浏览器播放包（player.html 消费元数据）；
- `anim.sample(t)` 供预览/试验；`anim.export_mdeck` 打包；**内核不把动画烘成视频/GIF**。

**插件职责（运行期导出，不进内核 ExporterId）**：
- 读 `anim.json`，用 `fs.write` 写 Lottie/AE 脚本/MP4 等外部格式（格式由插件负责正确性）；
- 插件可在发布面板注册"转换目标"命令（`export` 权限 + `ui.command_register`）；
- 插件不得改写宿主导出的元数据内容（只读 `anim.sample`/`read_layout_view`）。

**开放生态**：规范公开且版本化，第三方可实现播放器/交互器；官方提供参考播放器（`web/player`）与一致性测试集。
**验收**：元数据 schema 往返哈希稳定；参考播放器在 t 时刻输出与 `anim.sample(t)` 一致；第三方按规范实现能过测试集。

## 11. 修订记录

- **2026-12-14（D-23.2/.3/.4/.5/.6）**：能力面 61→**65**（image.adjust/filter、graphics.asset_define/constraint_check）；
  三档改"能力对等、性能分级"；新增素材库/属性/约束（§9）与动画元数据/插件转换（§10）；小屏改为只读预览（见 flutter-shell-spec）。
