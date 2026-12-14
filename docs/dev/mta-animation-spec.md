# MTA 动画与交互开放规范（mta-animation-spec）

> **这份文件解决什么**：一份 `.mta` 里的动画/交互数据长什么样、怎么被播放器消费、第三方如何实现播放器与交互器。
> **定位**：这是**公开规范**（PRD 铁律 5：格式规范公开；内核开源，任何人可开发 MTA 动画播放与交互器）。
> **依据**：ADR-0015（动画 = 布局在时间上的采样）、ADR-0016（`.mdeck` 是单向发布包）、ADR-0026（动画域）、
> D-23.5（用户裁决：动画引擎完备且强大、与矢量结合、导出元数据、默认浏览器播放包、类似 Flash 的开放规范）。
> **状态**：目标规范 v1（未实装）；落地任务：K3（内核）+ D-1（规范定稿 + 参考播放器 + 一致性测试集）。
> **口径**：今天内核没有动画代码；本文是"要建成什么样"，不得写成"已支持"。

---

## 0. 一页速读

| 项 | 结论 |
|---|---|
| 动画本质 | **布局在时间轴上的采样**（ADR-0015）；PDF 导出 = `render(∞)`，忽略时间轴 |
| 数据存放 | 源数据在 `.mta` 内（`anim/source.json`）；**发布物是元数据**（`anim.json`） |
| 默认发布 | `.mdeck` 浏览器播放包（`source.json` / `layout.bin` / `timeline.json` / `interactions.json` / `fonts/` / `player.html`，ADR-0016） |
| 编辑器 | v2 演示工作区（03-motion）；插件可提供便捷工具 |
| 播放器 | 官方参考播放器 `web/player`；第三方可独立实现，靠一致性测试集认证 |
| 脚本 | **不允许任意脚本逐帧**；交互是声明式触发器与条件，能表达"答对后反馈"但不可执行任意代码 |
| 版本 | `matia.anim/1`；只增不删，未知字段保留、未知 op 拒绝按规范降级 |

## 1. 术语与模型

```
Document（.mta）
└─ Pages[]（演示页；每页有 layout 引用）
   └─ Scenes[]（场景；页的视觉分组）
      └─ Layers[]（图层：背景/内容/覆盖/交互）
         └─ Items[]（SceneItem：text | vector | image | group | symbol_instance）
Timeline（全局一条；可跨页）
└─ Tracks[]（每轨道绑定一个 item 或一个 group）
   └─ Keyframes[]（时间 + 属性值 + 缓动 + 可选运动路径/蒙版）
Symbols[]（可复用动画单元：symbol 定义 + 实例）
Interactions[]（触发器：enter/click/timer/selector → action）
```

- **时间单位**：1/1000 秒（整数 tick，`u32`），避免浮点漂移；`duration`/`start` 都是 tick。
- **坐标**：页内坐标使用 `Length`（1/1000pt，ADR-0002）；播放器按页面尺寸缩放。
- **确定性**：`sample(t)` 对同文档同版本必须逐字段一致（无随机、无系统时间、无字体差异依赖）。
- **符号（symbol）**：类似 Flash 的影片剪辑/元件；实例可嵌套，属性在实例层覆盖（不复制定义）。

## 2. 源数据（`.mta` 内 `anim/source.json`）

```json
{
  "format": "matia.anim/1",
  "document": "sha256:…",
  "duration": 12000,
  "page_size": { "w": 96000, "h": 54000 },
  "symbols": [
    {
      "id": "s_title",
      "name": "标题出现",
      "duration": 800,
      "layers": [
        {
          "id": "l_text",
          "items": [{ "id": "i_title", "kind": "text", "bind": "page.title" }]
        }
      ],
      "tracks": [
        {
          "target": "i_title",
          "keyframes": [
            { "t": 0, "props": { "opacity": 0, "y": 12 }, "easing": "ease_out" },
            { "t": 800, "props": { "opacity": 1, "y": 0 }, "easing": "ease_out" }
          ]
        }
      ]
    }
  ],
  "scenes": [
    {
      "id": "sc_1",
      "page": 0,
      "layers": [
        { "id": "bg", "items": [{ "kind": "vector", "asset": "library:matia.base.icons/grid" }] },
        { "id": "content", "items": [{ "kind": "text", "bind": "page.body", "id": "body" }] },
        { "id": "overlay", "items": [{ "kind": "symbol_instance", "symbol": "s_title" }] }
      ]
    }
  ],
  "timeline": [
    { "target": "body", "keyframes": [ { "t": 800, "props": { "opacity": 0 } }, { "t": 1400, "props": { "opacity": 1 } } ] }
  ],
  "interactions": [
    { "id": "i_quiz", "trigger": { "type": "click", "target": "body" }, "action": { "type": "show", "target": "overlay", "until": "next" } }
  ]
}
```

**允许动画的属性**（v1）：`opacity`、`x`/`y`、`scale`、`rotate`、`skew`、`clip`（裁剪矩形/路径）、
`mask`（遮罩引用）、`color`（矢量填充/描边）、`dash_offset`（描边流动）、`z`（层级，离散）。
**不允许**：改排版结果的属性（字号断行、分页、网格位置）——那是"布局采样点"，由 layout 重跑（ADR-0015）。
**运动路径**：`{ "path": "M … C …", "offset_distance": 0.0–1.0, "orient": true }`；路径用公开 SVG path 子集。
**缓动**：

| 名称 | 语义 |
|---|---|
| `linear` | 线性 |
| `ease_in` / `ease_out` / `ease_in_out` | 标准三次曲线（参数固定，见 §3） |
| `cubic_bezier(x1,y1,x2,y2)` | 四控制点；采样用二分求 t，误差 ≤1e-4 |
| `step(n, position)` | 阶梯（`start`/`end`） |

## 3. 时间轴与布局采样（ADR-0015 的落地）

- 每个关键帧是一个**时间点**；进入/退出/强调/转场是**组合**，不是新概念；
- 布局采样点（如"逐段出现"）：在时间轴上标 `layout_sample: true`，播放器向内核请求 `layout(sample_index)`
  得到那一刻的 `LayoutResult`；**不允许**播放器自己猜排版；
- 预览：Flutter 壳调用 `anim.sample(t)` 得到 `SceneDelta` 并渲染；播放器与编辑器看到的是同一份采样结果；
- 发布：元数据里含每个 layout 采样点的 `layout.bin` 索引；播放包不携带编辑器。

## 4. `anim.json`（发布元数据）schema 要点

```json
{
  "format": "matia.anim/1",
  "engine": "matia-kernel 0.x",
  "document_hash": "sha256:…",
  "duration": 12000,
  "page_size": { "w": 96000, "h": 54000 },
  "layout_samples": [ { "index": 0, "layout": "layout.bin", "page": 0 } ],
  "scenes": [ …同源数据，去掉编辑器私有字段… ],
  "timeline": [ … ],
  "interactions": [ … ],
  "fonts": [ { "family": "…", "subset": "fonts/a.woff2", "sha256": "…" } ],
  "assets": [ { "id": "…", "file": "assets/a.png", "sha256": "…" } ]
}
```

- 元数据**自包含**：播放器不需要 `.mta`、不需要内核；
- 所有哈希用 sha256；未知字段保留并在播放器日志中提示（前向兼容）；
- 未知 `action.type` / `trigger.type`：播放器**拒绝该条交互**并继续播放动画（不崩溃、不执行猜测）。

## 5. 交互模型（声明式，不允许脚本）

| `trigger.type` | 参数 | 说明 |
|---|---|---|
| `enter` | `page` / `scene` / `time` | 进入页面/场景/到时间点 |
| `click` | `target` | 点击某 item（含无障碍键盘激活） |
| `timer` | `delay` | 定时 |
| `selector` | `expr` | 宿主选择器（如"第 3 题"），由编辑器生成 |
| `answer` | `item` | 交互作答（题库/表单）事件 |

| `action.type` | 参数 | 说明 |
|---|---|---|
| `play` / `pause` / `seek` | `target`, `time` | 播放控制 |
| `show` / `hide` | `target`, `until` | 显隐 |
| `goto` | `page` / `scene` | 跳转 |
| `highlight` | `target`, `style` | 高亮 |
| `answer_feedback` | `item`, `correct`, `wrong` | 作答反馈（内置样式） |
| `emit` | `event`, `payload` | 向宿主/外部播放器发事件（JSON） |

- 条件：`when` 只支持宿主谓词（`answered(item) == true` / `score >= n` / `visited(page)`），**不支持任意表达式求值**；
- 交互状态默认保存在播放器内存；`.mdeck` 发布时可选择 `answers.json` 导出（PRD 交互层）；
- **不改变排版**：交互只改播放态（显隐/高亮/跳转），不回写文档、不触发重新排版。

## 6. `.mdeck` 播放包结构（ADR-0016）

```
book.mdeck (zip, STORE/DEFLATE, 只读)
├── manifest.json        # format/version/entry/hashes
├── source.json          # 可选：缩略信息（不可编辑）
├── anim.json            # 发布元数据（本规范 §4）
├── layout.bin           # 每个 layout 采样点的 LayoutResult（二进制，版本化）
├── timeline.json        # 时间轴（可由 anim.json 引用）
├── interactions.json    # 交互（可由 anim.json 引用）
├── fonts/…              # 字体子集（OFL/Apache 允许嵌入的）
├── assets/…             # 图像/矢量资源
└── player.html          # 默认浏览器播放器（官方参考实现）
```

**规则**：不可编辑、可校验（`manifest.hashes` 对每个条目 sha256）；打开时先校验再播放；
`player.html` 必须能离线运行（无 CDN 依赖）；播放包与编辑器解耦。

## 7. 播放器契约（第三方实现必须满足）

1. **时间**：`seek(t)` 确定；`play()` 按 60fps 采样（低端机允许 30fps，但时间语义不变）；
2. **采样**：`t` 时刻的可见性 = 该时刻所有 track/keyframe 求值结果；同 t 两次采样结果逐字段相同；
3. **布局**：按 `layout_samples` 取对应 `layout.bin`；禁止播放器自己排版；
4. **字体**：只使用包内字体子集；缺字回退规则见内核（宋→黑→系统），播放器不得替换字体风格；
5. **交互**：按 §5 执行；未知 trigger/action 跳过并告警；不得执行 `emit` 之外的代码；
6. **事件**：向宿主发 `loaded/started/paused/ended/page_changed/answer/emit` 事件（JSON）；
7. **无障碍**：键盘可播放/暂停/翻页；交互元素有语义标签；支持 `prefers-reduced-motion`（停止自动播放、直接显示终态）；
8. **一致性**：通过官方测试集（每类缓动/运动路径/蒙版/符号嵌套/交互各 ≥2 例）即认证。

## 8. 参考播放器与生态

- 官方参考播放器：`web/player/`（TypeScript，零依赖，含 `player.html` 模板）；MIT/Apache-2.0；
- 一致性测试集：`tests/anim-conformance/`（输入 `.mdeck` + 期望的 t 采样快照/事件序列）；
- 第三方播放器/交互器：按本规范实现即可，可自报"matia.anim/1 兼容"；不要求开源，但不得声称官方认证除非过测试集；
- 插件转换：读 `anim.json` → Lottie/AE/视频等（插件职责，见 `plugin-capability-model.md` §10）。

## 9. 版本兼容与扩展

- `format` 主版本：不兼容变更升主版本（如 `matia.anim/2`），旧播放器拒绝并提示升级；
- 次版本：只增字段/枚举值；未知字段保留，未知枚举值按"跳过并告警"处理；
- 扩展：第三方可用 `x-` 前缀加私有字段/动作；官方忽略 `x-` 字段，不影响一致性测试；
- 兼容矩阵：内核支持当前主版本 + 上一主版本读取（迁移器负责升级 `.mta` 内动画数据）。

## 10. 验收判据（D-1 任务出口）

1. 规范文档冻结（本文 + JSON Schema 文件 `spec/mta-anim-1.schema.json`）；
2. 参考播放器能播放 10 个样例（缓动/路径/蒙版/符号/交互各 2 个），事件序列与期望一致；
3. `anim.sample(t)` 与参考播放器在 100 个随机 t 上输出一致（结构 + 数值容差 0）；
4. `.mdeck` 往返：打包→解包→哈希一致；篡改任一条目必须校验失败；
5. 第三方最小播放器（≤500 行）按规范实现能通过测试集（证明规范可实现、不是纸面）；
6. 无障碍/离线/低端机 30fps 降级路径验证。

## 11. 非目标

- 任意脚本动画（`onFrame` 执行用户代码）、3D、视频合成/剪切、音频轨道（v2 不做，后续版本评估）、
  物理仿真、实时协作播放。
