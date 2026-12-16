# 素材库与素材属性规范（asset-library-spec）

> **这份文件解决什么**：插件如何声明可复用素材（素材库）、素材带哪些类型化属性、以及"烧杯只能装液体、
> 不能穿模"这类**行业约束**怎么表达、由谁校验、违规怎么报。
> **依据**：ADR-0026（内核五域）、ADR-0027（插件能力模型）、D-23.4（用户裁决，2026-12-14）。
> **状态**：H-24 已实现内测切片（独立素材库 JSON、整数包围盒约束与 MT-86xx 诊断）。
> 完整穿模、排版与保存接线、插件注册及 P3 固定素材库待后续实现。
> **G 类待拍板**：§8 内容哈希计算所用的规范化字节及内嵌 `hash` 字段处理方式。
> 内测校验 SHA-256 字符串格式，并在调用方提供预期哈希时拒绝声明值不符的素材库。

---

## 1. 一句话

**素材库 = 一组可复用、带类型化属性和约束的排版对象**；插件负责"定义行业里有什么素材、它们要满足什么规则"，
**宿主负责校验**（确定性、可测试、插件代码不参与校验路径）。

## 2. 设计原则

1. **素材是排版对象，不是插件私货**：进入文档后就是普通节点（图形/图像/组合），排版、导出、版本迁移照常。
2. **属性对排版可见**：题注、图注、筛选、诊断都能读素材属性；插件私有数据放 `x-*` 扩展键。
3. **约束由宿主解释**：约束是声明式 DSL，内核校验器是唯一实现；插件不得绕过，也不得自定义校验代码。
4. **违规是排版错误，不是崩溃**：进诊断面板，可定位、可忽略（带原因）、可修复。
5. **确定性**：同文档 + 同素材库 + 同版本 → 同诊断（顺序、文案、错误码稳定）。

## 3. 文件格式：`asset_library.json`（v1）

```json
{
  "format": "matia.asset-library/1",
  "id": "matia.plugin.chemistry.lab",
  "name": "化学实验器材",
  "version": "0.3.0",
  "hash": "sha256:…",
  "items": [
    {
      "id": "beaker",
      "name": "烧杯",
      "kind": "graphic",
      "geometry": { "figure": "InclinedPlane", "params": { "kind": "beaker", "capacity_ml": 250 } },
      "attrs": {
        "capacity": { "type": "measure", "unit": "ml", "value": 250 },
        "material": { "type": "enum", "values": ["glass"], "value": "glass" },
        "subject": { "type": "enum", "values": ["chemistry"], "value": "chemistry" }
      },
      "slots": [
        {
          "id": "content",
          "name": "容器内装物",
          "accepts": ["image", "caption"],
          "attrs": { "phase": { "type": "enum", "values": ["liquid"], "required": true } },
          "constraints": [
            { "op": "inside", "target": "content", "requires": { "phase": "liquid" } },
            { "op": "capacity", "slot": "content", "attr": "volume", "max": "attrs.capacity" }
          ]
        }
      ],
      "constraints": [
        {
          "op": "not_overlap_touch",
          "self": "self",
          "others": ["beaker", "flask", "test_tube"],
          "reason": "实验器皿不能穿模"
        }
      ]
    }
  ]
}
```

字段约定：

| 字段 | 必填 | 说明 |
|---|---|---|
| `format` | 是 | 固定 `matia.asset-library/1`；未知版本拒绝加载并提示 |
| `id` / `version` / `hash` | 是 | 库身份/语义版本/内容哈希；文档引用库时记录版本+哈希 |
| `items[].id` | 是 | 库内唯一；文档节点保存 `library_id + item_id + version` |
| `items[].kind` | 是 | `graphic` / `image` / `composite` |
| `items[].geometry` | 是 | 参数化图形引用（`figure`+`params`）或图像资源 id |
| `items[].attrs` | 否 | 类型化属性；键 `[a-z][a-z0-9_]*`，私有扩展用 `x-` 前缀 |
| `items[].slots[]` | 否 | 可替换占位（文本/图片/子素材） |
| `items[].constraints` / `slots[].constraints` | 否 | 约束声明（见 §5） |

**属性类型**：`enum`、`measure`（定点整数 + 单位）、`number`、`text`、`ref`（指向库内素材）、`list`。
**单位**：长度/容量一律定点整数（ADR-0002），容量用微升（µl）或毫升的整数倍；**禁止浮点**。

## 4. 校验时机

| 时机 | 行为 |
|---|---|
| 放置素材 | 校验几何/槽位可满足；失败则拒绝放置并给 `MT-86xx` 草稿提示 |
| 排版（每次重排后） | 校验跨对象约束（穿模/距离/容量）；违规进入诊断，**不阻断排版** |
| 保存前 | 全量校验；违规写入文档诊断（随 `.mta` 持久化）；严重违规（数据损坏类）阻止保存 |
| 发布前 | 全量校验 + 素材库版本/哈希核对；有违规默认阻止发布，用户可"带诊断发布"（记录到发布清单） |
| 打开文档 | 校验素材库是否安装/版本是否匹配；缺失时降级为占位符 + 提示 |

## 5. 约束 DSL（v1，宿主解释）

所有约束是 JSON 对象，`op` 为白名单枚举；**不接受表达式字符串、不执行代码、不允许 URL**（H7）。

| `op` | 语义 | 参数 | 诊断 |
|---|---|---|---|
| `inside` | 槽位/对象必须位于指定宿主内（含嵌套） | `target`/`container`/`requires`（属性条件） | `MT-8601` 不在允许区域/类型不符 |
| `not_overlap` | 两个对象几何不得相交 | `self`/`others`/`min_gap`（可选） | `MT-8610` 穿模 |
| `not_overlap_touch` | 不得相交或贴边（器物类常用） | 同上 | `MT-8610` 穿模 |
| `capacity` | 槽位内容容量不得超过宿主容量 | `slot`/`attr`/`max` | `MT-8620` 容量超限 |
| `coupled` | 两对象距离在 `[min,max]` 内 | `a`/`b`/`min`/`max` | `MT-8630` 连接/距离不符 |
| `limits` | 属性数值范围 | `attr`/`min`/`max` | `MT-8640` 属性越界 |
| `requires_attr` | 对象必须带某属性/取值 | `attr`/`value` | `MT-8602` 属性缺失 |

**错误码段 `MT-86xx`**：素材库/约束域（与 `MT-200x` 排版、`MT-70xx` 插件、`MT-90xx` 导出分开）。
每条诊断必须有：`code`、`node`（NodeId）、`library`（id+version）、`item`、`op`、`message`（中文）、`fix`（建议）。

## 6. 插件 API 映射

| 能力 | 方法 | 权限 | Tier B 行为 |
|---|---|---|---|
| 定义素材库 | `graphics.asset_define(library_json) -> library_id` | `graphics.write` | 宿主解析/校验后登记；wasm 侧只发 JSON |
| 查询/校验 | `graphics.constraint_check(node) -> Diagnostic[]` | `graphics.write`（只读也算） | 宿主执行 |
| 读取素材属性 | `doc.get_attrs(node)` / 遍历视图 | `doc.read` | 宿主执行 |
| 素材库面板 | `ui.panel_register(kind="list"/"table"/"preview")` | `ui.menu` | 声明式 |

**禁止**：插件直接写素材库缓存、绕过 `asset_define` 注入素材、在约束里引用外部 URL、
用 `exec`/`net_get` 动态生成素材（素材必须来自已声明的库或用户本地资源）。

## 7. UI 形态（v2 图像工作区）

- 左栏「素材库」：库下拉 + 分类 + 搜索 + 网格；`<600dp` 预览态只读（不显示拖放）。
- 拖入画布 = 放置素材（带默认属性）；选中后右栏「属性」区显示 attrs 与槽位；违规时同屏显示诊断。
- 素材库面板不执行代码：所有交互经命令表（`ui.command_register` 的声明式项）。

## 8. 验收判据

1. **格式**：合法/非法库各有样例；未知 `format` 版本拒绝并提示；哈希不匹配拒绝加载。
2. **属性**：类型化属性往返（文档保存→打开）值不变；`x-` 扩展键保留。
3. **约束**：六类约束各有正/反测试；穿模诊断可定位到两个节点与几何；容量超限可定位到槽位。
4. **确定性**：同输入跑两次诊断列表逐字节一致（顺序/文案/错误码）。
5. **性能**：1000 素材库加载 ≤50 ms；单页 50 对象约束校验 ≤2 ms（release）。
6. **安全**：约束含表达式/URL/代码片段时拒绝加载；插件不能绕过校验写诊断。

## 9. 非目标

- 物理仿真（重力/碰撞响应）、自由手绘素材、AI 生成素材、插件自定义校验代码、跨库约束继承、素材市场分发（后续版本）。
