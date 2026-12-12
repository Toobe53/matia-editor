# STD-D · 文档规范

> 族前缀 `STD-D`。权威来源：`Matia-产品开发文档-v1.1.md` §11（格式与版本治理）、§28（错误码表）、
> §30（版本矩阵与废弃策略）、§33 A（ADR 模板），`docs/adr/`（16 条已接受 ADR），`docs/tech-debt.md`（TD-01..TD-05）。
> 本文件由 `tools/check-standards.py`（G2c）解析：表格格式固定，检查方式只能取 `00-index.md` §2 的标记。

## 1. 适用范围

仓库里所有 `.md`：单一事实源、ADR、版本矩阵、废弃流程、台账编号、以及"文档里说的话是否真的成立"。

## 2. 规则表

| 编号 | 等级 | 规则 | 检查方式 | 违反示例 |
|---|---|---|---|---|
| STD-D01 | MUST | 同一事实只有一个权威文件，其余只写引用链接；不得两处各写一遍数值 | DOC 索引↔族文件双向校验 | 页边距在 `PageSetup::a4_default()` 是 25.4mm，`dual-layout.md` 与 PRD 各写一个数 |
| STD-D02 | MUST | 每条 ADR 必须具备五段：背景 / 选项 / 决定 / 后果 / 推翻条件（§33 A 模板） | DOC `docs/adr/*.md` 五段校验 | `## 1. 背景` 下一行直接接 `## 3. 决定：换字体`（缺 选项 / 后果 / 推翻条件 段） |
| STD-D03 | MUST | `.mta` 可读范围 = 当前 −2（v3 读 3/2/1），权威常量只有 `doc::SUPPORTED_FORMAT` 一处（§30） | G4 test_doc_migration_supported_range | `if version >= 2 { parse() } else { Err(()) }`（只读 2/3，v1 文档全打不开） |
| STD-D04 | MUST | 版本门边界正确：高 1 版拒绝（MT-1003）、低 2 版可读、更低拒绝 | G4 test_robust_version_gate | `if v != EXPECTED { return Err(...) }`（把"当前−2"实现成"必须相等"） |
| STD-D05 | MUST | 废弃三步缺一不可：① CHANGELOG `Deprecated` 段写何时删/替代品 ② `#[deprecated(since=…)]` ③ 满 2 个 minor 才删（§30） | REVIEW | 直接删掉 `pub fn layout_slides_v1()` 且 CHANGELOG 无 `Deprecated` 行 |
| STD-D06 | MUST | 改 `format_version` 或可读范围前，`test_contract_format_version_range` 必须先绿，且 CHANGELOG 有对应行 | G4 test_contract_format_version_range | 先升 `format_version = 4` 再补测试，v3 文档静默拒读 |
| STD-D07 | MUST | 文档里写的测试名与文件路径必须真实存在；禁止"文档说有测试" | G2c 引用核对 | 清单写 `test_line_width_tolerance`，代码里已改名为 `test_line_width_ok` |
| STD-D08 | MUST | `00-index.md` 的总览表由六个族文件生成（`--bless`），不得手改；不一致即红 | G2c 生成结果比对 | 手工在索引里加一行 `STD-A99`，族文件里没有 → 规则无主 |
| STD-D09 | MUST | §28 错误码表与 `crates/matia-core/src/error.rs` 的类别/编号一致（`MT-<类别><三位>`） | G4 test_error_category_keys | 文档写 `3xxx 字体`，代码把 `FontGlyphMissing` 放进 2xxx |
| STD-D10 | MUST | 台账编号只增不删：收敛一条划掉一行，不删号、不复用号（TD-01..TD-05） | DOC `docs/tech-debt.md` 编号连续性 | 修完 TD-03 后把 `## TD-03` 整节删掉，新债又用 TD-03 |
| STD-D11 | MUST | 文件改名/移动必须同步改所有引用它的 md 路径（`docs/dev/**` 引用必须可解析） | DOC 路径引用存在性 | `Matia-ADR-合集.md` 仍在引用 `docs/dev/oracle-env.md`（已改名） |
| STD-D12 | MUST | `CHANGELOG.md` 常驻 `Unreleased` 段；删除任何公开项前先在该段写 `Deprecated` | DOC `CHANGELOG.md` 段校验 | 删除 `Exporter::export_batch` 却不留 `Deprecated` 记录，用户升级后编译失败且查不到原因 |

## 3. 版本矩阵（§30，唯一权威表）

| 对象 | 当前版本 | 可读/兼容范围 | 谁来管 | 升级路径 |
|---|---|---|---|---|
| `.mta` 文档 | `format_version = 3` | **3, 2, 1**（当前−2） | `doc::SUPPORTED_FORMAT` | v1→v2→v3 自动迁移，升级前写 `.mta.bak` |
| `.mdeck` 发布包 | `deck_format_version`（ADR-0016 未定值） | 当前−1 | `render` | 由 `.mta` 重建，不做就地升级 |
| 模板 `.mtat` | 待定（M2） | 当前−1 | presenter | 同上 |
| 公开 API（core） | 0.x 不承诺；1.0 起语义化 | 废弃后保留 **2 个 minor** | `CHANGELOG.md` | `#[deprecated(since=…)]` + 迁移说明 |

**废弃三步（缺一不可）**：

1. `CHANGELOG.md` 的 `Deprecated` 段写"何时删、替代品是什么"；
2. 代码打 `#[deprecated(since = "0.x.0", note = "用 … 替代")]`，编译期可见；
3. **两个 minor 之后**才可删除。

## 4. ADR 五段结构（§33 A，`docs/adr/NNNN-title.md`）

```markdown
# ADR-NNNN: <决策标题>

- 日期：YYYY-MM-DD
- 状态：提议 / 已接受 / 已废弃
- 关联：ADR-xxxx、相关文档

## 1. 背景 / Context      ← 不讲背景的 ADR 无法被推翻，只能被遗忘
## 2. 选项 / Options       ← 至少两个选项，各自写清代价（只写一个=没做决策）
## 3. 决定 / Decision      ← 一句话结论 + 落地约束（可执行，不是口号）
## 4. 后果 / Consequences  ← 正面/负面/需要监控的指标
## 5. 如果这条被推翻       ← 什么条件下重开（没有这一节的 ADR 视为未完成）
```

现有 16 条 ADR 全部满足五段；新 ADR 缺任一段即 G2c 红。

## 5. 反例与正例（代码/文本）

### D01 单一事实源

```rust
// ❌ 反例：同一个数在三处各写一遍，改一处另外两处静默过期
const A4_MARGIN_MM: u32 = 25;        // layout.rs
let margin = 25;                     // render/pdf.rs
// dual-layout.md: 四边边距 40mm（与代码不符）
```

```rust
// ✅ 正例：代码只认 PageSetup，文档只引用不重写数值
let margin = setup.margins.left;     // 唯一来源 PageSetup::a4_default()
// dual-layout.md: 讲义版边距见 PageSetup::a4_default()（本文件不重复数值）
```

### D03/D04 版本门

```rust
// ❌ 反例：把"当前−2"实现成"必须相等"，v1/v2 文档全打不开
if doc.version != SUPPORTED_FORMAT { return Err(Code::DocVersionUnsupported); }

// ✅ 正例：区间判断，下端也判（早于 当前−2 同样拒绝）—— 边界由测试钉死
if !(SUPPORTED_FORMAT.saturating_sub(2)..=SUPPORTED_FORMAT).contains(&doc.version) {
    return Err(Code::DocVersionUnsupported);
}
```

### D11 改名不同步

```text
# ❌ 反例：文件改名后引用还指着旧路径（引用点不在编译期，CI 也不查）
Matia-ADR-合集.md: 详见 docs/dev/oracle-env.md

# ✅ 正例：改名 PR 里同时改引用；G2c 扫 docs/dev/**/*.md 的路径引用是否可解析
Matia-ADR-合集.md: 详见 docs/dev/bench-machine.md
```

## 6. 检查方式落地

| 标记 | 实际执行 | 失败长什么样 |
|---|---|---|
| DOC | `tools/check-standards.py` 的文档对齐段：ADR 五段 / 台账编号连续 / `docs/dev/**` 路径引用 / `CHANGELOG` 段 | `❌ docs/adr/0003-rust-egui-ohos.md 缺少 ADR 必备段落：推翻` |
| G2c | 同一脚本，校验规则表本身：族文件存在、`[G2b]` 有实现、`[G4]` 测试存在、索引总览表与族文件一致 | `❌ STD-D07 引用的测试不存在：test_xxx` |
| G4 | `cargo test --workspace` 的 `test_doc_*` / `test_robust_version_gate` / `test_contract_format_version_range` | `test_robust_version_gate` 红 |
| REVIEW | PR 勾选项（§7） | 勾选项未勾 → G2c 报错 |

## 7. PR 模板勾选文案（与 `.github/pull_request_template.md` 逐字一致，G2c 比对）

- [ ] STD-D05 废弃走的是三步（CHANGELOG Deprecated → #[deprecated] → 满 2 个 minor 才删）
