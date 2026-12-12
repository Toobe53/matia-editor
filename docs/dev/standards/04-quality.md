# STD-Q · 质量与测试规范

> 族前缀 `STD-Q`。权威来源：`Matia-产品开发文档-v1.1.md` §6（测试策略）、§7（9 道质量门）、§24（契约测试）、
> §29（性能预算），`docs/dev/architecture-review-2026-12.md` §七（门禁从 5 道扩到 9 道），
> `Matia-开发规范.md` §7，ADR-0013（必须验证清单）、ADR-0012（差分/不变量门）。
> 本文件由 `tools/check-standards.py`（G2c）解析：表格格式固定，检查方式只能取 `00-index.md` §2 的标记。

## 1. 适用范围

`make gates` 的 9 道门、`crates/**/tests/` 与 `#[cfg(test)]` 内的一切测试、`docs/verify/*.verify.md` 清单条目，
以及"一个新行为怎样才能被证明存在"的判定方式。

## 2. 规则表

| 编号 | 等级 | 规则 | 检查方式 | 违反示例 |
|---|---|---|---|---|
| STD-Q01 | MUST | 清单条目 = 已实现测试，零缺口：`docs/verify/` 里每个测试名必须在 `cargo test --list` 里存在（ADR-0013） | G5 tools/check-verify-list.sh | 清单写 `- [ ] 行宽误差 ≤0.5%（test_line_width_tolerance）` 但测试被删 |
| STD-Q02 | MUST | 改 `PageSetup`/`format_version`/`Break`/`page_point` 任一契约前，对应契约测试必须先绿（§24） | G4 test_contract_page_setup_fields | 先改 `PageSetup.margin` 单位再补测试，另外 3 处断言静默失效 |
| STD-Q03 | MUST | 性能超预算按 bug 处理，不得改阈值了事；阈值与 PRD §23.1 一致（§29） | G8 + G4 test_budget_limits_match_prd | 把 `b1-100p-total` 从 3000ms 调到 5000ms 让 CI 过 |
| STD-Q04 | MUST | 清单条目只增不删；删条或改文件名必须同时改锁文件并过 review（G5 曾自洽地绿） | G5b tools/check-verify-manifest.sh | 同 PR 删两处：`- [ ] …（test_line_width_tolerance）` 与 `fn test_line_width_tolerance()` |
| STD-Q05 | MUST | 断言必须能抓到内容错误：不得只比数量/阈值/块类型（`assert!(glyphs > 100)` 不算测试） | G4b tools/check-assert-strength.py | `assert_eq!(glyphs.len(), expected_len);`（正文换成等长「啊」也能过） |
| STD-Q06 | MUST | `pub fn` 必须有生产代码调用者；没有就是"功能不存在"，接上或写进 `tools/dead-code-allowlist.txt` 附 TD 编号 | G2d tools/check-dead-code.py | `page/` 6 个 pub fn、6 条测试全绿、零调用者（TD-01） |
| STD-Q07 | MUST | 规范集自身必须可检查：族文件存在、每条规则有检查方式、`[G2b]`/`[G4]` 引用的实现与测试真实存在 | G2c tools/check-standards.py | 索引声明 6 个族文件，目录里只有 `00-index.md`，自检仍报"✅ 全部可检查" |
| STD-Q08 | MUST | 预算边界必须钉死：恰好等于上限算通过还是超预算，要有测试而不是靠注释 | G4 test_budget_verdict_boundary | `if ms > limit { BudgetVerdict::Over } else { Ok }` 与文档写的 `>=` 相反 |
| STD-Q09 | MUST | 每个切片至少一条成品级 e2e（三形态同源/页数/坐标），不许只有零件测试 | G4 test_e2e_three_outputs_share_one_layout | 只有 `test_geom_pt_mm_conversion` 这类零件测试，交付时才发现 PDF 打不开 |
| STD-Q10 | MUST | 解析器与 FFI 边界：任意畸形/截断/随机输入不得 panic，且成功解析后必须可往返 | G4 test_robust_canonical_random_input_never_panics | `let n = buf[0] as usize; &buf[1..=n]`（越界 panic，用户给个坏文件就崩） |
| STD-Q11 | MUST NOT | 不得为了过门而修改断言、清单条目或基线（最危险的"自己改答案"） | REVIEW | 把 `assert_eq!(lines.len(), 3)` 改成 `assert!(lines.len() >= 1)` 让失败转绿 |
| STD-Q12 | MUST | 提交前 `fmt` 与 `clippy -D warnings` 必须绿；门禁失败先修代码，不许在 CI 里吞掉退出码 | G1 + G2 | `#[allow(clippy::all)]` 盖住全部警告后再提交 |
| STD-Q13 | MUST | 新增测试必须可测：不得依赖系统字体、本地时区/locale、网络、当前时间 | REVIEW | `let ttf = std::fs::read("/System/Library/Fonts/PingFang.ttc").unwrap();` |

## 3. 反例与正例（代码）

### Q05 断言强度（G4b 抓的正是这类）

```rust
// ❌ 反例：数量相等 ≠ 内容正确。把正文替换成等长「啊」，测试照样全绿
let glyphs = layout_glyphs(&doc);
assert!(glyphs.len() > 100);
assert_eq!(glyphs.len(), expected_len);

// ✅ 正例：比具体内容 / 内容哈希 / 与源文本逐字相等
let source: Vec<char> = doc.plain_text().chars().filter(|c| !c.is_whitespace()).collect();
let drawn: Vec<char> = glyphs.iter().map(|g| g.ch).collect();
assert_eq!(drawn, source, "排版字形序列必须等于源文本");
assert_eq!(block.content_hash(), fnv1a(doc.plain_text().as_bytes()), "块哈希必须等于源文本哈希");
```

### Q04 清单锁（G5 的自洽漏洞）

```text
# ❌ 反例：一个 PR 里两处同时删，自洽且门绿
- docs/verify/line.verify.md: - [ ] 行宽误差（test_line_width_tolerance）
- crates/matia-core/src/line/mod.rs: - fn test_line_width_tolerance()

# ✅ 正例：锁文件把条目名钉住；删条必须出现在 PR diff 里并附 ADR
tools/verify-manifest.lock:  test_line_width_tolerance	docs/verify/line.verify.md
```

### Q06 死代码（G2d）

```rust
// ❌ 反例：功能"已实现"（测试全绿）但没有任何非测试调用者
pub fn paginate(blocks: &[Block], setup: &PageSetup) -> Vec<Page> { /* … */ }
// 调用者：0（只在 #[cfg(test)] 里被调）

// ✅ 正例：接上调用链；短期接不上的，进台账并写清收敛条件
// tools/dead-code-allowlist.txt: paginate  TD-01 待两 pass 布局（§23）
```

### Q10 畸形输入

```rust
// ❌ 反例
let n = buf[0] as usize;
let body = &buf[1..=n];                       // 截断输入 → panic

// ✅ 正例：长度先校验，越界返回错误
let n = *buf.first().ok_or(DocumentError::Truncated)? as usize;
let body = buf.get(1..1 + n).ok_or(DocumentError::Truncated)?;
```

## 4. 检查方式落地

| 标记 | 实际执行 | 失败长什么样 |
|---|---|---|
| G1 | `cargo fmt --all --check` | diff 打印 + `make: *** [gates] Error 1` |
| G2 | `cargo clippy --workspace --all-targets -- -D warnings` | `error: this expression borrows a reference…` |
| G2c | `python3 tools/check-standards.py` | `❌ 索引声明 03-platform.md 不存在` / `❌ STD-A07 引用的测试不存在：test_xxx` |
| G2d | `python3 tools/check-dead-code.py` | `❌ crates/matia-core/src/page/mod.rs: pub fn balance_columns` |
| G4b | `python3 tools/check-assert-strength.py` | `❌ … test_line_width_tolerance 内容类测试只有 WEAK-THRESHOLD` |
| G5 | `bash tools/check-verify-list.sh`（92 条清单 ↔ `cargo test --list`） | `❌ 清单条目缺少对应测试：test_xxx` |
| G5b | `bash tools/check-verify-manifest.sh`（`tools/verify-manifest.lock`） | `❌ 清单条目被删除（G5 不允许，删条需 ADR）` |
| G8 | `make bench`（`matia-cli bench`，§29 五项预算） | 实测 ms 超上限 → 按 bug 处理（不许改阈值） |

## 5. PR 模板勾选文案（与 `.github/pull_request_template.md` 逐字一致，G2c 比对）

- [ ] STD-Q11 我没有修改任何断言/清单条目/基线来让门变绿
- [ ] STD-Q13 新增测试不依赖系统字体、时区、locale、网络或当前时间
