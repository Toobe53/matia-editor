# Worker 跨区需求登记

> 协议见 `UNATTENDED-PROTOCOL.md` §2 必须做第 6 条。
> **你不许改别人的文件**——写在这里，由那个区的 owner 接。

| # | 提出者 | 目标文件/区 | 要什么（签名级） | 为什么（卡住哪个任务） | 状态 |
|---|---|---|---|---|---|
| R-01 | lead | `matia-core::container` | `.mta` 容器层公开：`MtaArchive::open/manifest/canonical` | 桌面壳抄了 120 行 zip 解析 | **已接**（J2，5e499c3） |
| R-02 | lead | `LayoutEngine` trait | `layout_tree(&Tree)` + `paragraphs_indexed` | 桌面壳抄了 4 条过滤规则 | **已接**（J2，5e499c3） |
| R-03 | lead | `doc::Node` | `props`（字号/行距/缩进/标题级别） | 块级属性、大纲层级、竖排全卡它 | **已接**（S1，D-11，91d56a1） |
| R-04 | lead | `matia-i18n` | 状态栏 4 个键（页码/字数/耗时/预算） | 桌面壳状态栏暂用中文字面量 | 待接 |
| R-05 | s2-notdef | `crates/matia-core/src/render/cff.rs` | `subset_cff_plan` 的 gid 过滤放开 `gid == 0` 的别名（去掉该分支里的 gid==0 条件） | D-13：同一 PDF 里第 2 个及以后的缺字是空白（PDF 引用了子集里不存在的别名 CID `<FFFF>`/`<FFFE>`）；一行修法已在独立树实测，3 个缺字全部出方框且 `pdftotext` 保留原字符 | **已接**（810b307） |
| R-06 | lead（integrator，本轮实测） | `tools/fixtures/r2-unwrap/run.sh` · `tools/fixtures/r3-continuation/run.sh` · `scripts/precommit.sh:217` 注释 | 两处 source 路径 `../..` → `../../..`（r2/r3 从 `tools/fixtures/<name>/` 出发，`../..` 只到 `tools/fixtures/`，拼出的锁脚本路径不存在）；`precommit.sh` 的 `--lock-helper` 注释与实现不符（`case` 只认 `--install/--hook`，source 会走 `*)` 分支 `exit 2`） | 本轮日志实测：r2/r3 出现 `tools/scripts/gate-lock.sh: No such file`，说明这两个负控制**从未真正加锁**（并发 gate 时会互相假红）；改 `tools/` 门禁脚本必须配负控制（AGENTS.md） | 待接 |
| R-07 | lead（T-005） | `crates/matia-core/src/render/registry.rs`（D-R 渲染 owner） | ① 注释"产物里没有 `/TrimBox`"已过期（T-005 已写 `/TrimBox`），改注释即可；② 若要 `/BleedBox`：`ExportOpts` 需加出血开关（产品值 3mm），加字段前先做契约评估 | T-005 只写了 TrimBox；出血框缺公开开关；verify 里"启用裁切框时有 3mm 出血"的旧断言现在是空转 | 待接 |
| R-08 | lead（T-063/T-065 实测） | `tools/check-code-rules.py`（D-GATE owner） | 两处口径缺陷：① `--gen-api-surface` 对**同文件同名 pub fn 去重**，而 R8 比的是多重集（`postscript_name` 双行惯例）→ 任何人重生成基线都会把手工登记的重复行变红；② R8 把 `pub(crate) fn` 也计入"公开面"（与 `tools/api-surface.txt` 文件头注释不符），T-065/T-009 均被此规则要求登记 → 修生成器/扫描口径并配负控制 | 每次新增 `pub(crate)` 或同名 fn 都要手工补行；生成器与检查器不自洽 | 待接 |
| R-12 | lead（T-065 实测，T-066 接线清单） | `crates/matia-presenter/src/undo.rs` + `plugin_api.rs`（T-066 owner） | T-066 接线前需处理：① 删除 T-065 新增独立 impl 块上的 `#[allow(dead_code)]`（接线后由宿主真实调用）；② 补 `peek_last_any`（现在只有破坏性的 `undo_last_any`，调用方"先 peek 再决定"做不到）；③ `undo_scope = "global" \| "isolated"`（plugin-spec §5.9）未实现；④ 撤销栈预算仍是"每桶独立 64 MiB"，全局总量口径未定 | T-065 的 API 目前只有测试消费者；不处理会成为隐藏死代码/语义缺口 | 待接 |
| R-09 | lead（T-063/T-064 架构缺口） | `crates/matia-presenter` + `crates/matia-core`（D-PR/D-A owner） | T-064 的 `presenter/plugin_cmds.rs` **不得依赖 `matia-plugin`**（ADR-0006 依赖方向：presenter 不能被插件运行时拖住），但命令/UI 描述符类型现在住在 `matia-plugin`。需要把描述符下沉成 core/presenter 的共享数据形状（plugin-spec §8.3"一份描述符，两个渲染器"） | 不处理则 T-064 必然出现反向依赖，CLI/FFI 会被迫背插件运行时 | **已接**（tp6，`a97f12d`：描述符下沉 presenter，matia-plugin 单向依赖 presenter） |
| R-10 | lead（T-064 实测） | `docs/dev/plugin-spec.md`（D-DOC/spec owner） | 两处规格与代码冲突：① §9.2 示例权限 `ui.command` 不在代码 7 权限清单里（照抄会 MT-7001 拒装）；② 命令 id 正则首段 `[a-z][a-z0-9_]{1,31}`（2–32 字符）与 plugin_id 反向域名（如 `a.b`）冲突，合法域名插件会安装即拒。需规格 owner 裁定并改示例/正则 | 插件作者照抄示例必失败；域名命名的插件无法注册命令 | 待接 |
| R-11 | lead（T-008 实测） | `crates/matia-core/src/render/**`（D-R owner） | `PageItem` 已进 `Page.items`，但渲染器仍只读 `blocks`：若将来先产非空 `items` 而渲染器未改，表格/图会**静默丢失**。需要 render 侧门禁：导出时 `items` 含非 `Text` 变体 → 返回 `MT-4001`（或明确的能力错误），在 T-015/T-017 接线前补 | 通道先于消费者存在时的静默丢内容风险 | 待接 |
