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

| 域 | 能力（插件 API） | 方法数 | 权限 | Tier A | Tier B | Tier C |
|---|---|---|---|---|---|---|
| **doc** | `get_node/walk/children/get_text/get_props/set_props/set_text/insert/remove/move/selection/transaction` | 12 | `doc.read`/`doc.write` | ✅ | ✅（≤128 节点/钩子） | ❌ |
| **layout** | `page_count/page_geom/block_geom/line_geom/outline/notes/diagnostics/request_relayout` | 8 | `layout.read`（新） | ✅ | ✅（只读） | ❌ |
| **graphics** | `figure_create/figure_update/path_build/path_transform/measure/snap_query/export_svg/export_tikz` | 8 | `graphics.write`（新） | ✅ | ⚠️ 只读 + 声明式（Tier C 描述符） | 声明式 |
| **image** | `decode/metadata/thumbnail/crop/mask/resize/icc_convert` | 7 | `image.read`/`image.write`（新） | ✅ | ⚠️ 元数据/缩略图 | ❌ |
| **anim** | `timeline_create/track_add/keyframe_add/easing_set/trigger_set/sample/export_mdeck` | 7 | `anim.write`（新） | ✅ | ❌（鸿蒙只播放） | 声明式 |
| **export** | `export(fmt, opts)`、`read_layout_view`、`write_file`（自定义格式自己写） | 3 | `export.*`/`fs.write` | ✅ | ⚠️ 仅内置格式 | ❌ |
| **compute** | `sum/mean/median/std/matrix/mul/unit_convert/round/decimal` | 9 | 无（宿主沙箱） | ✅ | ✅（宿主算，替代 numpy） | ❌ |
| **ui** | `command_register/menu_register/toolbar_register/panel_register/status_register/theme_set/workspace_register` | 7 | `ui.menu`/`ui.workspace`（新） | ✅ | ✅（声明式） | ✅（JSON） |
| **system** | `fs_read/fs_write/fs_list/net_get/exec`（受权限） | 5 | `fs.*`/`net`/`exec` | ✅ | ⚠️ 网络可选、exec 禁止 | ❌ |

**计数**：插件 API 合计约 **61 个方法**（Tier A），Tier B 可用约 40 个（只读/规则/声明式），Tier C 全部为 JSON。
**红线**：H4 不碰文档内存；一次调用 = 一个事务 = 一个 `Patch`；插件不许注册内置 `Exporter`；
三产物（PDF/SVG/HTML）不受插件影响；Tier B 不许把整篇文档搬进 Python（≤128 节点/钩子，超 `MT-7034`）。

## 3. 三档运行时（继承 ADR-0021，扩能力面）

| 档 | 运行时 | 能力面 | 交付物 | 跨端一致性 |
|---|---|---|---|---|
| **Tier A** | 桌面 CPython（pyo3，S-20）worker 进程；可用 numpy 等第三方库 | 全 61 方法 | Python 包 `plugin.toml` + `__init__.py` | 桌面三平台一致 |
| **Tier B** | 鸿蒙 wasmi（pure-Python） | 规则级：doc 读写 + layout 只读 + compute + 声明式 UI；图形/图像/动画只读或禁止 | Python 纯包 + 声明 | 与 Tier A 结果一致的部分必须逐字节一致；不足处声明 `requires_tier_a` 并显式降级 |
| **Tier C** | 无代码（宿主执行） | 声明式：命令别名/菜单/面板/工作区/主题/导出模板 | JSON（`workspace.json` + 规则） | 全平台一致 |

判定：manifest `[plugin] tier = "a" | "b" | "c"`；宿主按平台实际能力选最高可用档，**不足时必须提示**：
"此插件需要桌面版完整能力（Tier A），当前鸿蒙版仅支持规则级"。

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

## 8. 待拍板

- Q6 插件能力深度（是否给 Tier B 开放 graphics 只读/anim 播放）
- Q7 工作区描述符范围（12 面板是否够；`webview` 是否进 v2）
- Q9 插件 SDK 形态（Python 优先 + JSON 声明式；C# 何时做）
