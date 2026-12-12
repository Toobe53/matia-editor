# 磁盘预算与并行度（2026-12-12 两次实测事故后立的规矩）

## 事故记录

**2026-12-12 下午**：6 个 worker 各自 `CARGO_TARGET_DIR=target/<name>`，每个 1–3 GB，
把 460 GB 的盘吃到**只剩 117 MB**。结果：M1（HarfBuzz spike）在编译中途被杀
（它活干完了但报告丢了）；随后多轮 `cargo` 报 `No space left on device`。

**2026-12-12 晚**：同样的模式重演（剩 3.5 GB），清掉 7 个已完工的目录后回到 12 GB。

## 实测占用

| 目录 | 大小 |
|---|---|
| `target/debug`（主树） | **6.3 GB** |
| 单个 worker target | **1–3 GB** |
| 全部 worker（历史峰值） | **约 20 GB** |

## 规矩

1. **worker 完工即删自己的 target**：`rm -rf target/<你的名字>`
   （AGENTS.md R1 允许这条，它不是 `git clean`）
2. **并行上限 4 个需要编译的 worker**（不是 7）。AGENTS.md 说 7 是"协作上限"，
   但磁盘约束下**能编译的是 4**。
3. **超过 4 个并行前先装 `sccache`**（`brew install sccache` + `RUSTC_WRAPPER=sccache`），
   共享编译缓存，能把 4 份 target 压到 1.5 份。
4. **integrator 开工前先看盘**：`df -h . | tail -1`，低于 **10 GB** 就先清。
5. **不要删 `target/debug`**——它是主树的增量缓存，删了每次全量重编（约 3 分钟）。

## 检查命令

```bash
df -h . | tail -1
du -sh target/* 2>/dev/null | sort -rh | head -8
# 清自己的：rm -rf target/<你的名字>
```
