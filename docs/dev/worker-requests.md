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
