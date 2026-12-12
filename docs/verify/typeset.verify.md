# typeset 必须验证清单（G6 排版熔断线）

> 规则：每条以括号标出的测试名，必须在 `cargo test --list` 中存在（G5）。**条目只增不删**，删条需 ADR。
> 本清单对应 `tools/gate-g6-typeset.sh`（`.github/workflows/ci.yml` 的 `g6` job）。
> 第四条判据（PDF 文本层）在字体子集落地前预期为红，因此该测试是 `#[ignore]`，
> 由 g6 job 显式 `--ignored` 运行；**不得**加 `|| true`。

- [ ] G6 四条判据同时成立：行宽误差 ≤ 0.5%、禁则违规 = 0、行数 ≥ 物理下界、PDF 有 /Font 与 /ToUnicode（test_gate_g6_typeset_invariants）
