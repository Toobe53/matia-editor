# W-EX 文件租约登记

> 协议见 `docs/dev/UNATTENDED-PROTOCOL.md` §3。
> **规则**：改 `module-ownership.md` 里标 W-EX 的 14 个文件之一前，在这里登记。
> 完工改成 `done`。离开忘改 = 下一个 worker 会等你。

| worker | 文件 | 开始 (ISO8601) | 预计完成 | 任务号 | 状态 |
|---|---|---|---|---|---|
| te1 | `crates/matia-core/src/layout.rs` · `layout/build.rs` · `layout/stack.rs` | 2026-12-13T01:28+08:00 | — | T-E1 | **done**（99f2bb2，经 2c75349 进 main） |
| te3 | `crates/matia-core/src/lib.rs`（+1 行 `pub mod edit;`） | 2026-12-13T01:28+08:00 | — | T-E3 | **done**（5007284，经 2c75349 进 main） |
| tb8 | `crates/matia-core/src/line/mod.rs` | 2026-12-13T03:05+08:00 | — | T-044/T-047 | **done**（fb27162，经 b073a9f 进 main） |
| t008 | `crates/matia-core/src/layout.rs` · `layout/build.rs` · `layout/stack.rs` | 2026-12-13T03:25+08:00 | — | T-008 | **done**（918a1a2，经 1b70425 进 main） |
| t009 | `crates/matia-core/src/layout.rs` · `layout/stack.rs` | 2026-12-13T03:55+08:00 | — | T-009 | **done**（99500e7，经 b2f838a 进 main） |
| te7 | `crates/matia-core/src/layout.rs` · `layout/stack.rs` | 2026-12-13T04:20+08:00 | 2026-12-13T07:00+08:00 | T-E7 | **done**（a13659d，经 6fa3cf2 进 main） |
| tp68 | `crates/matia-core/src/lib.rs`（+1 行 `pub mod compute;`） | 2026-12-13T04:45+08:00 | — | T-068 | **done**（32ec241，经 d91559e 进 main） |
| tgate | `crates/matia-cli/src/main.rs` | 2026-12-13T04:45+08:00 | — | T-032/T-E9 | **done**（14f70e5 + 97ee6ee，经 97ee6ee/2d01370 进 main） |
| ttab | `crates/matia-core/src/layout.rs` · `crates/matia-core/src/doc/mod.rs` | 2026-12-13T05:15+08:00 | — | T-015 | **done**（caeb30d + 677dade，经 c0756bb 进 main） |
| ttoc | `crates/matia-core/src/layout.rs` | 2026-12-13T05:45+08:00 | — | T-019 | **done**（41fef1e，经 e27a73a 进 main） |
| tpdf | `crates/matia-core/src/render/pdf.rs` | 2026-12-13T05:45+08:00 | — | R-07/R-11 | **done**（6ca25d8，经 6ca25d8/0cd9799 进 main） |
| tnote | `crates/matia-core/src/layout.rs` | 2026-12-13T06:15+08:00 | — | T-016 | **done**（cd2c145，经 1b3fdfd 进 main） |
| tinstall | `crates/matia-cli/src/main.rs` | 2026-12-13T06:15+08:00 | — | 插件安装 | **done**（b2e8f04，经 297fbdc 进 main） |
| trender | `crates/matia-core/src/render/{pdf,svg,html}.rs` | 2026-12-13T06:40+08:00 | — | R-11 渲染通道 | **done**（47751b3，经 de9e1c5 进 main） |
| tnum | `crates/matia-core/src/layout.rs` | 2026-12-13T06:40+08:00 | — | T-071 | **done**（cafa3f7，经 1a711ae 进 main） |
| trule | `crates/matia-core/src/layout.rs` · `crates/matia-core/src/doc/mod.rs` | 2026-12-13T11:10+08:00 | — | R-17 三线表 | **done**（0fab1d0，经 44d755a 进 main） |
| tpng | `crates/matia-core/src/layout.rs` · `doc/mod.rs` · `render/{pdf,svg,html}.rs` | 2026-12-13T12:05+08:00 | — | T-075 图像管线 | **done**（99528fb，经 ea554a5 进 main） |
| tnumber | `crates/matia-core/src/layout.rs` · `crates/matia-core/src/render/pdf.rs` | 2026-12-13T13:10+08:00 | — | T-072/T-073 | **done**（80e14a9，经 557a7c3 进 main） |
| tblocktext | `crates/matia-core/src/layout.rs` | 2026-12-13T13:45+08:00 | — | R-33 | **done**（8efbf26，经 07bd902 进 main） |
| tfigure | `crates/matia-core/src/layout.rs` | 2026-12-13T14:10+08:00 | — | T-017 | **done**（c989d07，经 075334a 进 main） |
| theader | `layout.rs` · `render/{pdf,svg,html}.rs` | 2026-12-13T19:50+08:00 | — | T-077 页眉页脚 | **done**（e77dacc，经 c8f48e3 进 main） |
| tfigwire | `crates/matia-cli/src/main.rs` | 2026-12-13T19:50+08:00 | — | V-1 图接线 | **done**（f1e38f3，经 f1e38f3 进 main） |
| tfooterwire | `crates/matia-cli/src/main.rs` | 2026-12-13T20:45+08:00 | — | V-2 接线/R-38 | **done**（38d78eb，经 d71424d 进 main） |
| tcaption | `crates/matia-core/src/layout.rs` | 2026-12-13T20:45+08:00 | — | T-079 | **done**（9d31f9a，经 baccbe6 进 main） |
| tformat | `crates/matia-core/src/doc/mod.rs` | 2026-12-13T20:45+08:00 | — | R-38 | **done**（ad5260a，经 ad5260a 进 main） |
| tmerge | `crates/matia-core/src/layout.rs` · `crates/matia-cli/src/main.rs` | 2026-12-13T21:30+08:00 | — | R-39 入口合并 | **done**（1a944f1，经 1a944f1 进 main） |
| tsep | `layout.rs` · `render/{pdf,svg,html}.rs` · `raster.rs` | 2026-12-13T22:00+08:00 | — | 注区分隔线 | **done**（030198e，经 15dd02f 进 main） |
| tcache | `crates/matia-core/src/edit/layout_cache.rs` | 2026-12-13T22:00+08:00 | — | R-41③ | **done**（d898cdb，经 3840e19 进 main） |
| tcache（窄域例外） | `crates/matia-core/src/layout.rs` **仅**两个 pub(crate) 包装 | 2026-12-13T22:20+08:00 | — | R-41③ | **done**（d898cdb 含 45 行，已核对仅两处包装） |
| tfiginc | `layout/stack.rs` · `layout.rs` · `edit/layout_cache.rs` | 2026-12-13T22:50+08:00 | — | R-43② | **done**（5685e4a，经 5685e4a 进 main） |
| treadlimit | `crates/matia-core/src/container.rs` | 2026-12-13T22:50+08:00 | — | 聚合上限 | **done**（7f44beb，经 ae08a42 进 main） |
| tsave | `container.rs` · `cli/main.rs` · `desktop/{app,engine,mtafile}.rs` | 2026-12-13T23:40+08:00 | — | V-5 保存闭环 | **done**（449e237，经 01c674a 进 main） |
| tbugcap | `crates/matia-core/src/layout.rs` | 2026-12-13T23:40+08:00 | — | R-45①/V-6 | **done**（f404f6c，经 1c0ef05 进 main） |
| tsaverest | `desktop/{app,engine}.rs` + 批准例外 `palette.rs`（3 处）、`core/mtafile.rs`、`tools/api-surface.txt`(+7) | 2026-12-14T00:40+08:00 | — | R-50 | **done**（8dd303f，经 e46a00a 进 main；例外经 integrator 批准） |
| tsplit | `layout.rs` → `layout/`（纯移动）+ 批准例外 `tools/api-surface.txt`（路径迁移 55 行） | 2026-12-14T00:40+08:00 | — | R-52① | **done**（f37dabe，经 56d8beb 进 main；MATIA_ALLOW_MIXED 批准） |
| tg5cache | `tools/check-verify-list.sh` + 新 `tools/fixtures/g5-cache-negative.sh` | 2026-12-14T00:40+08:00 | — | R-52② | **done**（fb09438，经 7cef50e 进 main） |
| tsplit2 | `layout/mod.rs` + 新 `layout/{paragraphs,furniture,flow}.rs` + 批准例外 `tools/api-surface.txt`（路径迁移） | 2026-12-14T01:05+08:00 | — | R-53① | **done**（2d18c00，经 0d74dce 进 main） |
| tuidiag | `desktop/{app,engine}.rs` | 2026-12-14T01:05+08:00 | — | R-48 | **done**（d400ec1，经 e786c7b 进 main） |
| tprof | `Cargo.toml` + 批准例外 `docs/dev/ai-velocity-guide.md`（§10/§3.1） | 2026-12-14T01:05+08:00 | — | R-52③ | **done**（faf86e3/bccb493，经 67733cc 进 main） |
| tsplit3 | `layout/mod.rs` + 新 `layout/{flows,toc,entries}.rs` + 批准例外 api-surface 路径迁移 | 2026-12-14T01:20+08:00 | — | R-53 第三步 | **done**（59b7717，经 9c73ca3 进 main） |
| tguidiag2 | `desktop/{app,engine}.rs` + api-surface 追加 2 行（批准例外） | 2026-12-14T01:20+08:00 | — | R-54 | **done**（6897f8a，经 96979cd 进 main） |
| tinteg | `scripts/integrate.sh` | 2026-12-14T01:20+08:00 | — | R-52 收尾 | **done**（5867230，经 d95a77e 进 main） |
| tinteg2 | `scripts/integrate.sh` | 2026-12-14T01:45+08:00 | — | R-55 | **done**（26aa9ac，经 ab4dcc0 进 main） |
| taccept | `bench/v1-acceptance/**`（新） | 2026-12-14T01:45+08:00 | — | v1 验收文档 | **done**（326be4a，经 1a95985 进 main；verifier 口径修复 8823521） |
| tpack | `scripts/build-macos-app.sh`（新）· `docs/dev/manual-acceptance.md`（新） | 2026-12-14T01:45+08:00 | — | 打包/手验 | **done**（e1ef7b1，经 547b0e9 进 main） |
| tpagefix | `desktop/{app,engine}.rs` | 2026-12-14T02:15+08:00 | — | R-57① | **done**（5adcd1b，经 eff8280 进 main） |
| tfeatures | `core/doc/mod.rs` + 例外 `tests/table_split.rs`（负控制实例有据更新，单独 commit） | 2026-12-14T02:15+08:00 | — | R-56① | **done**（62716f2/def60af，经 62cde72 进 main） |
| tcli | `cli/main.rs` + 新 `tests/e2e_formats.rs` | 2026-12-14T02:15+08:00 | — | R-56② | **done**（2be9e10，经 e5d0c93 进 main） |
| tfinal | `docs/v1-final-acceptance.md`（新） | 2026-12-14T02:45+08:00 | — | 最终验收报告 | **done**（ac116d4，经 371cbad 进 main；e62daa6 收口） |
| tpack2 | `scripts/build-macos-app.sh` · `docs/dev/manual-acceptance.md` | 2026-12-14T02:45+08:00 | — | 打包收尾 | **done**（63687c4/f3425b7，经 d5bfa5a 进 main） |
| tdevtools | `tools/devtools-check.sh`（新）· 负控制夹具 · `docs/dev/devtools.md`（新） | 2026-12-14T02:45+08:00 | — | R-52 收尾 | **done**（3bed805，经 d258ef1 进 main） |
| s1-props | `crates/matia-core/src/doc/mod.rs` | 2026-12-13T00:30+08:00 | — | D-11 | **done**（91d56a1） |
| s1-props | `crates/matia-core/src/layout.rs` | 2026-12-13T00:30+08:00 | — | D-11 | **done**（91d56a1） |
| s2-notdef | `crates/matia-core/src/line/mod.rs` | 2026-12-13T00:30+08:00 | 2026-12-13T02:00+08:00 | D-13 | done |
| docpivot | `docs/adr/{0025,0026,0027}*.md` · `docs/dev/{flutter-shell-spec,kernel-architecture,plugin-capability-model,design-system-v3}.md` · `AGENTS.md` · PRD/PDD · ADR-0003/0006 状态 · `work-split.md` · 决策台账 · `progress/待你拍板-*` | 2026-12-14T11:00+08:00 | — | 第二批转向文档 | **done（工作树，待本批提交）** |
| k0 | `crates/matia-kernel/**`（新，含 `lib.rs` 门面/`scene.rs`/`session.rs`/`frame.rs`） | 2026-12-14T11:50+08:00 | — | K0（见 work-split §2.11） | **reserved（下一批开工）** |
| mig0 | `crates/matia-abi/**`（新）· `abi/v3/functions.txt`（新）· `flutter/**`（新）· 绑定生成脚本（新） | 2026-12-14T11:50+08:00 | — | MIG-0（见 work-split §2.10） | **reserved（下一批开工，可与 K0 并行）** |
| d23spec | `docs/dev/asset-library-spec.md`（新）· `docs/dev/mta-animation-spec.md`（新） | 2026-12-14T12:00+08:00 | — | D-23.4/D-23.5（规范冻结） | **done**（2026-12-14，单写者已释放） |
| d23docs | `Matia-产品需求文档-v2.0.md` · `Matia-产品开发文档-v1.1.md` · `AGENTS.md` · `docs/dev/{spec-gaps,work-split,active-leases}.md` | 2026-12-14T12:00+08:00 | — | D-23 回填（文档同步） | **done**（2026-12-14，单写者已释放） |

> **2026-12-14 第二批转向新增的 W-EX 面**（迁移期先登记再动；新 crate 之间互不冲突，但门面单写者）：
> `crates/matia-kernel/src/lib.rs`（门面唯一写者）、`abi/v3/functions.txt`（ABI 单一真源）、
> `flutter/lib/ffi/matia_ffi.dart`（**生成物，禁止手改**）、`docs/dev/{kernel-architecture,flutter-shell-spec,plugin-capability-model}.md`（单写者）。
> 新 crate `matia-graphics` / `matia-image` / `matia-anim` 各自独立、互不重叠；K1–K3 并行时按 crate 分租约。


## 14 个 W-EX 文件（同一时间只许一个 worker）

> 2026-12-13 第二批（te2 / tp5 / tc1）**未触碰任何 W-EX 文件**：T-E2 改 `edit/`（新目录）、
> T-005 改 `render/pdf.rs`（W-DM 域内独占）、T-063 只建新 crate + 根 `Cargo.toml`；无需登记。

```
crates/matia-core/src/lib.rs
crates/matia-core/src/geom.rs
crates/matia-core/src/error.rs
crates/matia-core/src/budget.rs
crates/matia-core/src/doc/mod.rs
crates/matia-core/src/layout.rs
crates/matia-core/src/line/mod.rs
crates/matia-core/src/line/kp.rs
crates/matia-core/src/outline.rs
crates/matia-core/src/render/mod.rs
crates/matia-core/src/render/registry.rs
crates/matia-core/tests/contracts.rs
crates/matia-ffi/src/lib.rs
crates/matia-cli/src/main.rs
```
