# Matia 架构图（Mermaid + ASCII 双份）

> 约定：每张图给两份——**Mermaid 源码**（GitHub / IDE / Typora 可直接渲染）+ **ASCII 盒图**（Word、记事本、打印都能看）。
> 理由：图好看不好看不重要，**十年后还能打开**才重要。本机没有 graphviz / mermaid-cli，也不打算装。

---

## 图 1 · 全局分层（L0）

**Mermaid**

```mermaid
graph TD
    U["用户"] --> S1["shell-desktop<br/>mac/win/linux"]
    U --> S2["shell-ohos<br/>ArkTS + XComponent"]
    U --> S3["shell-android / ios"]

    S1 --> P["matia-presenter<br/>闭源 · 命令/工作区/撤销/AI"]
    S2 --> P
    S3 --> P

    P --> C["matia-core<br/>开源 Apache-2.0"]
    C --> F["font: 自研 shaping"]
    C --> L["line: 断行"]
    C --> PG["page: 分页/浮动体"]
    C --> D["doc: 语义树/.mta"]
    C --> R["render: PDF/SVG/tex"]
```

**ASCII**

```
                    ┌──────────────┐
                    │     用户      │
                    └──────┬───────┘
        ┌──────────────────┼──────────────────┐
        ▼                  ▼                  ▼
┌───────────────┐  ┌───────────────┐  ┌───────────────┐
│ shell-desktop │  │  shell-ohos   │  │ android / ios │
│ mac/win/linux │  │ ArkTS+XComp   │  │               │
└───────┬───────┘  └───────┬───────┘  └───────┬───────┘
        └──────────────────┼──────────────────┘
                           ▼
                ┌──────────────────────┐
                │   matia-presenter    │  ← 所有功能只写这里
                │ 命令210/撤销/AI patch │     （ADR-0006）
                └──────────┬───────────┘
                           ▼
                ┌──────────────────────┐
                │     matia-core       │  ← 开源
                └──┬────┬────┬────┬────┘
                   ▼    ▼    ▼    ▼
                font  line page  doc/render
```

---

## 图 2 · crate 依赖 DAG（禁止反向依赖）

**Mermaid**

```mermaid
graph LR
    CLI["matia-cli"] --> CORE["matia-core"]
    FFI["matia-ffi"] --> PRES["matia-presenter"]
    PRES --> CORE
    I18N["matia-i18n"] --> PRES
    SD["shell-desktop"] --> FFI
    SO["shell-ohos"] --> FFI
    SA["shell-android"] --> FFI
    SI["shell-ios"] --> FFI
    CORE -.禁止.-> PRES
    CORE -.禁止.-> SD
```

**ASCII**

```
   matia-cli ──────────────► matia-core
   matia-ffi ──► matia-presenter ──► matia-core
   matia-i18n ──► matia-presenter
   shell-* ────► matia-ffi（只经 C ABI / NAPI）

   禁止：core → presenter / core → shell / presenter → eframe 具体类型
```

**读法**：箭头只能朝右。`core` 不知道上面有谁；`presenter` 不知道下面是哪个壳。这就是"换平台只写壳"的结构保证。

---

## 图 3 · 数据流：从 `.mta` 到 PDF / 屏幕

**Mermaid**

```mermaid
flowchart LR
    A[".mta (zip)"] --> B["doc: 语义树<br/>content.json"]
    B --> C["样式解析<br/>styles.json + 模板"]
    C --> D["line: 断行<br/>每段断在哪"]
    D --> E["page: 分页<br/>每页装什么"]
    E --> F["LayoutResult<br/>每页: 栏/行/字形/浮动体"]
    F --> G1["render: PDF"]
    F --> G2["render: SVG"]
    F --> G3["render: tex"]
    F --> G4["presenter: mesh"]
    G4 --> H["GPU 屏幕"]
```

**ASCII**

```
.mta(zip)
   │ 解压
   ▼
语义树 content.json ──┐
                      ├─► 样式解析 ──► 断行(line) ──► 分页(page) ──► LayoutResult
styles.json + 模板 ───┘                                              │
                                        ┌────────────┬────────────┼────────────┐
                                        ▼            ▼            ▼            ▼
                                     PDF render   SVG render   tex render   presenter→mesh→GPU
```

**关键**：`LayoutResult` 是唯一真相。屏幕、PDF、SVG、tex 都是它的"不同投影"——所以才有"印出来和屏幕上一样"。

---

## 图 4 · 命令 → Patch → 撤销 / AI

**Mermaid**

```mermaid
sequenceDiagram
    participant UI as 壳/界面
    participant P as presenter
    participant M as matia-core
    participant U as UndoStack

    UI->>P: dispatch(command_id, args)
    P->>P: can_execute? 否 → 返回不可用
    P->>M: apply(ops) 生成新文档树
    M-->>P: 新树 + 受影响节点
    P->>M: layout(受影响范围)
    M-->>P: 新 LayoutResult
    P->>U: push(Patch{来源: Human/AI})
    P-->>UI: 新帧（mesh）

    Note over P,U: AI 走同一条路，但来源标记为 AI(model)<br/>且整体在事务内：validate 失败则 rollback
```

**ASCII**

```
UI ──dispatch(cmd)──► presenter ──can_execute?──否──► 返回不可用
                          │
                          ├─► core.apply(ops) ──► 新语义树
                          ├─► core.layout(受影响) ──► 新 LayoutResult
                          ├─► UndoStack.push(Patch{来源})
                          └─► 新帧 → UI
AI ──同样的 dispatch，仅来源标记不同；整体在 begin_txn/commit_txn 内，validate 失败即 rollback
```

---

## 图 5 · 三壳与鸿蒙 NAPI 边界

**Mermaid**

```mermaid
graph TB
    subgraph OHOS["shell-ohos（ArkTS）"]
        A1["EntryAbility 生命周期"]
        A2["XComponent (surface)"]
        A3["ImeProxy 不可见 TextInput"]
        A4["DocumentViewPicker"]
    end
    subgraph NAPI["NAPI 边界"]
        N1["matia_open / layout / input"]
        N2["acquire → present → release"]
    end
    subgraph RUST["Rust"]
        R1["matia-ffi"]
        R2["matia-presenter"]
        R3["matia-core"]
        R4["eframe-ohos 后端 (EGL/GLES)"]
    end
    A2 --> R4
    A3 --> N1
    A1 --> N1
    A4 --> N1
    N1 --> R1
    N2 --> R1
    R1 --> R2 --> R3
```

**ASCII**

```
┌──────────── shell-ohos (ArkTS) ────────────┐
│ EntryAbility │ XComponent(surface) │ ImeProxy │ Picker │
└──────┬───────────────┬──────────────────┬───┴────┬───┘
       │               │ EGL/GLES surface │        │
       │          ┌────▼─────────────┐    │        │
       │          │ eframe-ohos 后端  │    │        │
       │          └────┬─────────────┘    │        │
       ▼               ▼                  ▼        ▼
   ═══════════════ NAPI 边界（只传数据）════════════════
       │               │                  │        │
       └───────────────┴───────┬──────────┴────────┘
                               ▼
                        matia-ffi ──► presenter ──► core
```

**规则**：ArkTS 侧只做"事件采集 + 坐标换算 + 系统能力"，**不判断文档内容**（A1 铁律）。

---

## 图 6 · 帧双缓冲时序（防悬垂指针）

**Mermaid**

```mermaid
sequenceDiagram
    participant Shell as 壳（ArkTS/C）
    participant Rust as Rust 渲染线程
    Shell->>Rust: matia_acquire_frame()
    Rust-->>Shell: const FrameView* (A)
    Shell->>Shell: 绘制 A
    Shell->>Rust: matia_present()
    Rust->>Rust: 标记 A 已消费
    Shell->>Rust: matia_release_frame(A)
    Rust->>Rust: A 可被下一帧覆盖
    Rust->>Rust: 写 B ...
    Note over Shell,Rust: 未 release 就再 acquire → MT-6003，不阻塞
```

**ASCII**

```
壳                          Rust
 │ acquire ────────────────► │ 借出 A
 │ ◄──────────── FrameView* │
 │ 绘制 A                     │
 │ present ────────────────► │ 标记 A 已消费
 │ release(A) ─────────────► │ A 可重写
 │                           │ 写 B ...
 │ acquire（未 release 时）─► │ 返回 MT-6003，不写入
```

---

## 图 7 · CI 流水线与 8 道门

**Mermaid**

```mermaid
flowchart TD
    PR["Pull Request"] --> G1["G1 fmt"]
    G1 --> G2["G2 clippy -D warnings"]
    G2 --> G3["G3 cargo-deny"]
    G3 --> G4["G4 test (3 OS matrix)"]
    G4 --> G5["G5 必须验证清单"]
    G5 --> G6["G6 差分测试 (xelatex oracle)"]
    G6 --> G7["G7 视觉基线 sha256 (Docker)"]
    G7 --> G8["G8 性能绝对阈值"]
    G8 --> M["合并到 main"]
    M --> N["夜构建: bench + fuzz + 趋势"]

    G5 -.红.-> X["阻断"]
    G6 -.红.-> X
    G7 -.红.-> X
```

**ASCII**

```
PR → G1 fmt → G2 clippy → G3 deny → G4 test(3OS) → G5 清单 → G6 差分 → G7 基线(Docker) → G8 性能 → 合并
                                                      │          │            │
                                                      └──────────┴────────────┴──► 任一红即阻断
合并后 → 夜构建（bench 趋势 + 每周 fuzz）
```

---

## 图 8 · 文档生命周期状态机

**Mermaid**

```mermaid
stateDiagram-v2
    [*] --> Closed
    Closed --> Opening: 双击 .mta / 新建
    Opening --> Editing: 解码 + 布局成功
    Opening --> Error: 版本过高 / 损坏
    Editing --> Dirty: 任意命令
    Dirty --> Autosaved: 30s 定时
    Autosaved --> Dirty: 继续编辑
    Dirty --> Saved: Ctrl/Cmd+S
    Saved --> Dirty: 继续编辑
    Editing --> Crashed: panic（unwind 捕获）
    Crashed --> Recovered: 重启读 autosave
    Recovered --> Editing
    Error --> [*]
    Saved --> Closed: 关闭窗口
    Dirty --> Closed: 询问保存
```

**ASCII**

```
[*] ──双击/新建──► Opening ──成功──► Editing ──命令──► Dirty
                     │                   ▲               │ 30s
                     └─失败──► Error      └──继续编辑── Autosaved
                                              │
Dirty ──Ctx+S──► Saved ──继续编辑──► Dirty      │
Editing ──panic(unwind)──► Crashed ──重启──► Recovered ──► Editing
Dirty ──关闭──► 询问保存 ──► Closed
```

---

## 图 9 · 质量门与"谁是真相"（替代追溯的机制图）

**Mermaid**

```mermaid
graph LR
    AI["AI 写代码"] --> G5["G5 必须验证清单<br/>（只能人加条目）"]
    AI --> G6["G6 差分测试<br/>（真相来自 xelatex）"]
    AI --> G7["G7 视觉基线<br/>（真相来自人工批准）"]
    G5 --> OK["可以合并"]
    G6 --> OK
    G7 --> OK
    HUMAN["人"] --> G5
    HUMAN --> G7
```

**ASCII**

```
             ┌─► G5 清单（条目只能人加）──┐
AI 写代码 ───┼─► G6 差分（真相=xelatex）──┼─► 全部绿才可合并
             └─► G7 基线（真相=人工批准）─┘
                    ▲                ▲
                    └──── 人 ───────┘
```

**读法**：AI 可以在三条路上跑，但**每条路的"真相"都不由 AI 决定**。这就是"不追溯"能成立的全部理由（ADR-0008）。

---

## 附录 · 图与文档的对应

| 图 | 对应章节 |
|---|---|
| 1 全局分层 | 入门篇 §3、开发文档 §10.1 |
| 2 crate DAG | 开发文档 §10.1 |
| 3 数据流 | 开发文档 §5、PRD §4–§5 |
| 4 命令与 patch | 开发文档 §12.2–§12.5 |
| 5 三壳与 NAPI | 开发文档 §18、PRD 附录 F |
| 6 帧双缓冲 | 开发文档 §18.3 |
| 7 CI 与质量门 | 开发文档 §5、§7 |
| 8 生命周期 | 开发文档 §14、§19.5 |
| 9 门与真相 | 开发文档 §7.1、ADR-0008 |
