# 贡献指南（Contributing）

感谢关注 Matia。**本仓库是混合许可**：`crates/matia-core` 为 Apache-2.0 开源，其余部分为商业代码。

## 可以贡献什么

| 路径 | 是否接受外部贡献 |
|---|---|
| `crates/matia-core/**` | ✅ 接受 |
| `docs/adr/**`、`docs/mta-spec.md` | ✅ 接受（文档修正、错别字也欢迎） |
| `bench/oracle/**`、`docs/verify/**` | ✅ 接受（新增测试语料尤其欢迎） |
| 其余（presenter / ffi / cli / shells / tools 的业务部分） | ❌ 不接受（商业代码） |

## DCO（Developer Certificate of Origin）

本项目**不使用 CLA**，但要求每个提交签署 DCO 1.1。做法是在提交信息末尾加一行：

```
Signed-off-by: 你的名字 <你的邮箱>
```

`git commit -s` 会自动加上。这一行表示你声明：

1. 该贡献是你创作的，或你有权以本项目的许可证提交；
2. 你同意该贡献以 `Apache-2.0` 发布（针对 `matia-core`）。

未签 DCO 的 PR 会被 CI 拦下（见 `.github/workflows/ci.yml` 的 dco 检查）。

## 提交前

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
bash tools/check-code-rules.sh     # 项目自有静态规则（禁 f64 / 禁 unwrap / 禁 unsafe）
cargo test --workspace
bash tools/check-verify-list.sh    # 必须验证清单
```

## 代码风格

见 `Matia-开发规范.md`。三条最容易踩的：

1. `matia-core` 里禁止 `unwrap/expect/panic!/println!`
2. `line/` 与 `page/` 目录禁止 `f32/f64`（长度一律 `Length(i32)`，单位 1/1000pt）
3. 对外 API 必须有 `///` 文档注释，数据结构的单位要写清

## 提 PR

- 一个 PR 一件事，≤ 3 天工作量
- PR 描述用 `.github/pull_request_template.md` 的模板，8 道门逐项勾
- 新增行为必须补测试，并在 `docs/verify/` 对应清单里加一条（清单条目只增不删）

## 安全漏洞

**不要开公开 issue**，见 `SECURITY.md`。
