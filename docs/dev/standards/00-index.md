# Matia 开发规范（规范性文档集）

> 本目录是**强制规范**。每条规则都有编号与检查方式，没写编号的"要求"不算规范。
> 用语按 RFC 2119：**MUST**（必须）/ **MUST NOT**（禁止）/ **SHOULD**（应当，偏离需说明）/ **MAY**（可以）。

## 1. 规范族与编号

| 族 | 前缀 | 管什么 | 文件 |
|---|---|---|---|
| API 设计 | `STD-A` | 类型、trait、错误、可见性 | `01-api.md` |
| 排版正确性 | `STD-T` | 断行、度量、坐标、输出保真 | `02-typography.md` |
| 平台与 FFI | `STD-P` | C ABI、并发、鸿蒙、内存 | `03-platform.md` |
| 质量与测试 | `STD-Q` | 门禁、测试层级、可测性 | `04-quality.md` |
| 文档 | `STD-D` | 单一事实源、ADR、版本 | `05-docs.md` |
| 交付 | `STD-R` | 切片、关键路径、范围 | `06-delivery.md` |

## 2. 检查方式（每条规则必须落到其中一种）

| 标记 | 含义 | 实际执行者 |
|---|---|---|
| `[G1]` | 格式 | `cargo fmt --all --check` |
| `[G2]` | lint | `cargo clippy --workspace --all-targets -- -D warnings` |
| `[G2b]` | 静态规则脚本 | `bash tools/check-code-rules.sh`（规则号 R1…R6） |
| `[G2c]` | 规范集自检 | `python3 tools/check-standards.py`（**本目录自身**） |
| `[G2d]` | 死代码门 | `python3 tools/check-dead-code.py` |
| `[G4]` | 单元/集成测试 | `cargo test --workspace`，测试名经 `cargo test --list` 核对 |
| `[G4b]` | 断言强度门 | `python3 tools/check-assert-strength.py` |
| `[G5]` | 必须验证清单 | `bash tools/check-verify-list.sh` + `docs/verify/` |
| `[G5b]` | 清单锁（条目只增不删） | `bash tools/check-verify-manifest.sh` + `tools/verify-manifest.lock` |
| `[G8]` | 性能预算 | `make bench`（`matia-cli bench`，§29 五项绝对上限） |
| `[REVIEW]` | 人工评审 | `.github/pull_request_template.md` 的勾选项 |
| `[DOC]` | 文档对齐检查 | `tools/check-standards.py` 的文档段（ADR 五段 / 台账编号 / 路径引用 / 切片表 / PR 模板） |

**三条自检铁律**（`[G2c]` 强制，缺一条即红）：

1. 本索引里列出的 `0N-*.md` **必须真实存在**；目录里存在的族文件**必须**在本索引里被声明（双向）；
2. 每条 `[G2b]` 规则点名的 `R<n>`，必须在 `tools/check-code-rules.py` 里有发射实现（`f"R<n> …"`）；
3. 每条 `[G4]`/`[G5]` 规则点名的测试名，必须在 `cargo test --list` 里存在；`[G4]` 必须至少点名一个测试。

**规则**：凡标 `[REVIEW]` 的，必须在 `.github/pull_request_template.md` 里有一条对应的勾选项，
且勾选文案与族文件 §"PR 模板勾选文案"逐字一致，否则视为"说了但没法检查"，**不得进入本规范集**。

## 3. 现有规则总览（自动生成，勿手改）

> 本表由 `python3 tools/check-standards.py --bless` 从六个族文件生成；手改即被 `[G2c]` 判红。

<!-- BEGIN rule-table -->
| 编号 | 等级 | 规则摘要 | 检查 |
|---|---|---|---|
| STD-A01 | MUST NOT | matia-core 的 line/、page/ 生产代码不得出现 f32/f64，长度一律… | G2b R1 |
| STD-A02 | MUST NOT | matia-core 非测试代码不得出现 unwrap() .expect( panic! … | G2b R2 |
| STD-A03 | MUST NOT | 除 matia-ffi 外不得出现 unsafe；FFI 内每块必须有 // SAFETY:… | G2b R3 |
| STD-A04 | MUST | 模块对外只承诺 §26 表内条目，其余一律 pub(crate)；新增公开项视为接口变更 | REVIEW |
| STD-A05 | MUST | 公开 API 变更（新增/改签名/改语义）必须写进 CHANGELOG.md 的 Chang… | REVIEW |
| STD-A06 | MUST NOT | 公开类型字段只增不删；删字段=破坏性变更，走 §30 三步（§32 R3） | REVIEW |
| STD-A07 | MUST | 错误码编号只增不改语义、全局唯一（Code 枚举显式判别值），test_error_code… | G4 test_error_codes_are_stable_and_unique |
| STD-A08 | MUST | Display 必须含编号与类别（MT-1001（error.cat.doc）），用户文案由… | G4 test_error_display_contains_code |
| STD-A09 | MUST | 新导出格式 = 实现 Exporter + Registry::with_builtin()… | G4 test_registry_has_three_builtin_exporters |
| STD-A10 | MUST | ExporterId 的字符串与枚举往返一致，且是注册表唯一键（大小写/别名不分叉） | G4 test_exporter_id_roundtrip |
| STD-A11 | MUST | capabilities() 必须如实声明"装不下什么"，缺口在导出前报错（§22 要求 2… | G4 test_capability_gap_is_reported_before_export |
| STD-A12 | MUST | 新增 trait 方法必须给默认实现，否则破坏既有实现者（§32 R2） | REVIEW |
| STD-A13 | MUST | 库 crate 的 lib.rs（matia-cli 为 main.rs）必须有 #![de… | G2b R5 |
| STD-A14 | MUST | Box::leak 必须同行或上一行有 LEAK-OK 标记，否则视为泄漏 | G2b R4 |
| STD-A15 | SHOULD | 错误 detail 只放路径/字段名/数值，不得含用户文档正文（§28 规则 2） | REVIEW |
| STD-A16 | MUST | HarfBuzz 边界只许整数换算（ADR-0018 第 1 项）：hb_position_… | G2b R1 |
| STD-A17 | MUST | 插件宿主 API 的每个 pub fn 必须登记公开面：matia-plugin 暴露给插件… | G2b R8 |
| STD-T01 | MUST | 渲染器只允许调 layout::page_point() 拿页面坐标；y 翻转只有 rend… | G2b R6 |
| STD-T02 | MUST | 同一输入两次生成必须字节相同：不得依赖时间戳、随机、HashMap 遍历序 | G4 test_e2e_deterministic_across_runs |
| STD-T03 | MUST | PDF/SVG/HTML 共享同一份 LayoutResult，字形数相同；不得各排一遍 | G4 test_e2e_three_outputs_share_one_layout |
| STD-T04 | MUST | 末行 parfillskip 豁免：末行过松不得因此碎行（§24 回归 3 之一） | G4 test_kp_simple_two_lines |
| STD-T05 | MUST | 非末行必须填满版心，行宽误差 ≤0.5%；判据用整数乘法 (a-b).abs()*200 <… | G4 test_line_width_tolerance |
| STD-T06 | MUST | 多档行宽下行首永不出现行首禁则字符（，。、）」等） | G4 test_line_kinsoku_not_at_line_start |
| STD-T07 | MUST | 同一字形在 PDF 文本层与 SVG 坐标经 page_point 换算后一致（容差 0.0… | G4 test_e2e_three_outputs_same_glyph_coordinates |
| STD-T08 | MUST | 轮廓坐标一律 1/1000pt 定点；SVG 输出保留三位小数 | G4 test_outline_coordinates_are_fixed_point |
| STD-T09 | MUST | 基线步长恒等于行高，不得额外加偏移 | G4 test_e2e_baselines_step_by_line_height |
| STD-T10 | MUST | 分页必须在块/行落地之前判版心；每页最后一行不得越过版心底（qa 实测过 8.6–31pt … | G4 test_e2e_pagination_fills_and_splits_long_document |
| STD-T11 | MUST | 双版一致性只承诺内容（块序列、字形序列）；行断点与坐标允许不同，两版各自重排 | G4 test_dual_layout_block_sequence_identical |
| STD-T12 | MUST | 增量重排三条失效键（块文本 / PageSetup / 字体哈希）任一变化必须重排该块；复用… | REVIEW |
| STD-T13 | MUST | 缺字形必须报错（MT-3003），不得静默替换 .notdef（否则导出件缺字无人知） | G4 test_font_missing_is_error |
| STD-T14 | MUST | 版面参数唯一来源是 PageSetup 预设；渲染器里不得出现写死的 mm/pt 常数 | G4 test_page_point_follows_contract |
| STD-T15 | MUST | 同一段落两次断行结果相同：断行函数不得持有全局/静态缓存 | G4 test_line_deterministic |
| STD-T16 | MUST | 行距 = max(line_height_permille×size, ascent+des… | G4 test_layout_line_height_not_less_than_ink |
| STD-T17 | MUST | 首基线含行距上半份；页内所有基线落在 origin + k·pitch 的网格上，标题占整数… | G4 test_layout_baselines_on_grid |
| STD-T18 | MUST | 禁则与中西文间距在 token 层落地：行首禁则字符前、行尾禁则字符后必须是禁止断点的惩罚；… | G4 test_line_tokenize_items_boxes_match_tokens_and_kinsoku |
| STD-T19 | MUST | 非末行必须精确撑满版心（末字右边缘 == 版心宽）：余量用累计取整摊到每个胶，不得逐胶取整 | G4 test_layout_justify_fills_measure |
| STD-P01 | MUST | 两个 handle 的帧状态互相隔离；帧缓冲不得是全局单例（§26 ffi 不变量：句柄隔离… | G4 test_ffi_handles_are_isolated |
| STD-P02 | MUST | 未 matia_release_frame() 前不得借出新帧；重复归还算错（MT-6003… | G4 test_ffi_frame_double_buffer |
| STD-P03 | MUST | 用别的 handle 归还帧必须被拒绝（不得按指针长度猜归属） | G4 test_ffi_release_wrong_pointer_rejected |
| STD-P04 | MUST | matia_version() 返回非空且可解析的语义化版本（壳层据此判兼容） | G4 test_ffi_version_not_empty |
| STD-P05 | MUST NOT | 除 matia-ffi 外任何 crate 不得出现 unsafe（§8 允许例外只有 FF… | G2b R3 |
| STD-P06 | MUST | matia-ffi 内每个 unsafe 块必须有 // SAFETY: 说明前置条件 + … | REVIEW |
| STD-P07 | MUST | 跨线程只传 Arc<T> + 不可变快照；禁止 Arc<Mutex<Document>>、s… | REVIEW |
| STD-P08 | MUST | 命令表总数钉死且三端一致：命令表不得含平台条件编译（§26 presenter 不变量） | G4 test_command_registry_is_platform_independent |
| STD-P09 | MUST | 命令 ID 全局唯一，不得复用已删命令的 ID | G4 test_command_ids_unique |
| STD-P10 | MUST | 三端一致性三比：块序列、字形序列相同（§18.4）；位置允许因版式不同 | G4 test_e2e_dual_layout_identical_glyph_sequence |
| STD-P11 | MUST | shaping 对同一输入结果确定：不得依赖系统字体、locale、环境变量（§26 fon… | G4 test_shape_deterministic |
| STD-P12 | MUST | run 切分必须覆盖全文且脚本标注正确（漏切 = 字形丢失） | G4 test_run_split_mixed |
| STD-P13 | MUST | 五语言 key 集合齐备且不重复；缺键在构建期失败，不允许运行期回退（§11） | G4 test_i18n_key_sets_equal |
| STD-P14 | MUST | 移动端内存有硬上限：字形图集预算与内存熔断必须可报数（§20.2/§20.3），超限降级而非… | REVIEW |
| STD-P15 | MUST | 平台壳只经 shells/<平台> 接入，core 内不得出现平台条件编译分支（§27 唯一… | REVIEW |
| STD-Q01 | MUST | 清单条目 = 已实现测试，零缺口：docs/verify/ 里每个测试名必须在 cargo … | G5 tools/check-verify-list.sh |
| STD-Q02 | MUST | 改 PageSetup/format_version/Break/page_point 任一… | G4 test_contract_page_setup_fields |
| STD-Q03 | MUST | 性能超预算按 bug 处理，不得改阈值了事；阈值与 PRD §23.1 一致（§29） | G8 + G4 test_budget_limits_match_prd |
| STD-Q04 | MUST | 清单条目只增不删；删条或改文件名必须同时改锁文件并过 review（G5 曾自洽地绿） | G5b tools/check-verify-manifest.sh |
| STD-Q05 | MUST | 断言必须能抓到内容错误：不得只比数量/阈值/块类型（assert!(glyphs > 100… | G4b tools/check-assert-strength.py |
| STD-Q06 | MUST | pub fn 必须有生产代码调用者；没有就是"功能不存在"，接上或写进 tools/dead… | G2d tools/check-dead-code.py |
| STD-Q07 | MUST | 规范集自身必须可检查：族文件存在、每条规则有检查方式、[G2b]/[G4] 引用的实现与测试… | G2c tools/check-standards.py |
| STD-Q08 | MUST | 预算边界必须钉死：恰好等于上限算通过还是超预算，要有测试而不是靠注释 | G4 test_budget_verdict_boundary |
| STD-Q09 | MUST | 每个切片至少一条成品级 e2e（三形态同源/页数/坐标），不许只有零件测试 | G4 test_e2e_three_outputs_share_one_layout |
| STD-Q10 | MUST | 解析器与 FFI 边界：任意畸形/截断/随机输入不得 panic，且成功解析后必须可往返 | G4 test_robust_canonical_random_input_never_panics |
| STD-Q11 | MUST NOT | 不得为了过门而修改断言、清单条目或基线（最危险的"自己改答案"） | REVIEW |
| STD-Q12 | MUST | 提交前 fmt 与 clippy -D warnings 必须绿；门禁失败先修代码，不许在 … | G1 + G2 |
| STD-Q13 | MUST | 新增测试必须可测：不得依赖系统字体、本地时区/locale、网络、当前时间 | REVIEW |
| STD-D01 | MUST | 同一事实只有一个权威文件，其余只写引用链接；不得两处各写一遍数值 | DOC 索引↔族文件双向校验 |
| STD-D02 | MUST | 每条 ADR 必须具备五段：背景 / 选项 / 决定 / 后果 / 推翻条件（§33 A 模… | DOC `docs/adr/*.md` 五段校验 |
| STD-D03 | MUST | .mta 可读范围 = 当前 −2（v3 读 3/2/1），权威常量只有 doc::SUPP… | G4 test_doc_migration_supported_range |
| STD-D04 | MUST | 版本门边界正确：高 1 版拒绝（MT-1003）、低 2 版可读、更低拒绝 | G4 test_robust_version_gate |
| STD-D05 | MUST | 废弃三步缺一不可：① CHANGELOG Deprecated 段写何时删/替代品 ② #[… | REVIEW |
| STD-D06 | MUST | 改 format_version 或可读范围前，test_contract_format_v… | G4 test_contract_format_version_range |
| STD-D07 | MUST | 文档里写的测试名与文件路径必须真实存在；禁止"文档说有测试" | G2c 引用核对 |
| STD-D08 | MUST | 00-index.md 的总览表由六个族文件生成（--bless），不得手改；不一致即红 | G2c 生成结果比对 |
| STD-D09 | MUST | §28 错误码表与 crates/matia-core/src/error.rs 的类别/编… | G4 test_error_category_keys |
| STD-D10 | MUST | 台账编号只增不删：收敛一条划掉一行，不删号、不复用号（TD-01..TD-05） | DOC `docs/tech-debt.md` 编号连续性 |
| STD-D11 | MUST | 文件改名/移动必须同步改所有引用它的 md 路径（docs/dev/ 引用必须可解析） | DOC 路径引用存在性 |
| STD-D12 | MUST | CHANGELOG.md 常驻 Unreleased 段；删除任何公开项前先在该段写 Dep… | DOC `CHANGELOG.md` 段校验 |
| STD-R01 | MUST | 每 2 周一个能给人看的可交付切片；PR ≤ 3 天工作量，超过就拆（§17.1 / §13… | REVIEW |
| STD-R02 | MUST NOT | M2（2028-12）前不得新增输出形态或文档节点类型；要加必须先砍一个并在 PRD §4 … | REVIEW |
| STD-R03 | MUST | 每个切片必须有"外部人做一次动作"的验收人与验收动作；没有外部动作的只是可演示状态 | DOC 本文件 §3 切片表校验（S1–S5 五行齐全且验收人/动作非空） |
| STD-R04 | MUST | 中间件不算交付物：S2 双版式合并进 S1 的一行验收，不单独发包 | DOC 本文件 §3 S2 行必须标注"不是交付物" |
| STD-R05 | MUST | 延期不得归零：任何一环延期，前面已交付的切片必须仍在手（不回滚、不回收） | REVIEW |
| STD-R06 | MUST | S1 的阻塞项（字体子集嵌入 + PDF 文本层）优先于任何新功能：47 页 31.7MB … | G4 test_render_font_embed_required |
| STD-R07 | MUST | 切片验收判据必须可机器判定（页数、逐格差异、行宽误差），不接受"看起来好了" | G4 test_e2e_pdf_page_count_matches_layout |
| STD-R08 | MUST | 交付件必须断网可用（.mdeck/HTML 资源全内联，不请求外部 CDN） | G4 test_e2e_html_is_self_contained |
| STD-R09 | MUST | 演示版一块一屏；只有块高超过版心时才允许拆到多屏并告警 | G4 test_slide_one_block_per_page |
| STD-R10 | MUST | 五个幻灯片预设尺寸必须与 docs/dev/dual-layout.md §2 表一致（16… | G4 test_slide_preset_sizes |
| STD-R11 | MUST | PR 描述必须用模板回答"五个必答"并逐项勾 8 道门（§13.3 / §33 C） | DOC `.github/pull_request_template.md` 必答与门禁段校验 |
<!-- END rule-table -->

## 4. 2026-12-12 转向后的适用性澄清（非规则，不进总览表）

> 本节**不新增规则**，只澄清两条既有规则在 ADR-0018 / ADR-0019 之后的**适用范围**。
> 加在这里而不是改 `03-platform.md` / `06-delivery.md`：本轮是文档重写，族文件条文只动 `01-api.md`；
> 等 T-30…T-34 落地时再把下面三条升成正式条文（届时同步改族文件 + PR 模板勾选项）。

| 既有规则 | 原文（节选） | 转向后怎么理解 |
|---|---|---|
| **STD-P08** | "命令表总数钉死且三端一致：命令表不得含平台条件编译" | **只约束内置命令表**（`COMMAND_COUNT = 230`）。插件命令走独立命名空间 `plugin.<plugin_id>.<name>`，**不进** `COMMAND_COUNT`、**不进** `registry()`。`test_command_registry_is_platform_independent` 的断言（`len() == 230`）保持不变——它是"插件没污染内置表"的证据 |
| **STD-R02** | "M2（2028-12）前不得新增输出形态或文档节点类型" | **只约束内置输出形态**（`Registry` 里的 `Exporter`）与**文档模型节点类型**。插件运行期导出（自有格式、自有文件写出）不算新增输出形态；但插件**不得**给 `.mta` 引入新节点类型（那会破格式兼容） |
| **STD-A09** | "新导出格式 = 实现 `Exporter` + 注册一行" | 见 `01-api.md` 的同名澄清：插件导出不走 `Registry`，也不算"第 4 种内置形态" |

**新增条文的落点**（本轮已写进 `01-api.md`）：

| 编号 | 一句话 | 为什么能机械化 |
|---|---|---|
| **STD-A16** | HarfBuzz 26.6 定点换算只许整数、且必须落在 `G2b R1` 扫描范围内 | `R1` 扫 `line/`/`page/`；`shape/` 纳入扫描是 T-21 的前置条件 |
| **STD-A17** | 插件宿主 API 的 `pub fn` 必须登记公开面；签名里不得出现 `Tree`/`Node`/`*mut` | `R8` 会强制每个新 `pub fn` 出现在 `tools/api-surface.txt` |

**尚未机械化的三条边界**（`01-api.md` §2.1 的 B-1/B-2/B-3）：插件内存边界、依赖方向、`shape/` 不接管排版。
它们的机械化任务号是 **T-33**；在此之前**靠评审**，不许写成"已有门禁"。
