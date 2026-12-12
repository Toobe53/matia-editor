# 性能语料（S-07）：20 页 A4 中文，**≥1500 字形/页**

> 依据：`docs/dev/spec-gaps.md` **S-07** 的 D-20 裁决——
> **语料 ≥1500 字形/页**、单形态导出 ≤30ms/页、翻页 ≤50ms。
> 口径与用法全文见 `docs/dev/perf-measurement.md`；这里是语料目录的自述。

## 为什么要有这个目录

`matia bench` 自带的合成语料只有约 **637 字形/页**（稀疏）。在这种语料上测
"ms/页"，30 ms 的预算可以永远绿——分母（一页多少字）不钉死，性能门就是橡皮图章。
所以把"性能语料"从 CLI 里拆出来，做成**可复现、可核对密度**的纯文本：

```
bench/perf-corpus/gen.py   →   out/perf-corpus/lesson-20p.txt
```

生成物写 `out/`（`.gitignore` 已有 `/out`），**不入库**；仓库里只提交生成器 + 本说明。

## 怎么生成

```bash
# 高密度语料（默认）：20 页、固定种子 20261213
python3 bench/perf-corpus/gen.py --out out/perf-corpus --pages 20 --seed 20261213

# 低密度语料（负控制注入用：标题密集、正文极少；不是性能语料！）
python3 bench/perf-corpus/gen.py --out out/perf-corpus-sparse --pages 20 \
    --seed 20261213 --flavor sparse
```

| 参数 | 默认 | 说明 |
|---|---|---|
| `--out` | `out/perf-corpus` | 输出目录 |
| `--pages` | `20` | 目标页数（页数由排版实测，不硬切） |
| `--seed` | `20261213` | 随机种子；同一组参数输出**逐字节相同** |
| `--flavor` | `dense` | `dense` = 高密度性能语料；`sparse` = 低密度负控制语料 |
| `--chars-per-page` | `1570` | dense 每页目标字符数（按当前 HEAD 校准，换排版参数后要重调） |
| `--stdout` / `--stats` | 关 | 打到 stdout / 打印统计 |

产物：

- `out/perf-corpus/lesson-20p.txt`（dense）
- `out/perf-corpus-sparse/lesson-20p-sparse.txt`（sparse）

## 怎么核算密度（口径钉死）

```
glyphs_per_page = 排版 glyph_count ÷ 排版 pages
                = `matia typeset` 打印的「排版完成：N 页 / M 块 / K 个字形」
```

- **不是**字符数 ÷ 页数——页是排版出来的（`paragraphs_from_text` 没有分页符）；
- 用 `tools/measure-perf.py` 实测（它还会用 `pdfinfo` 独立复核页数）；
- 密度 **<1500 字形/页 → 硬门 exit 1**（D-20）。

本机（Apple M2 / 8 核 / 24 GiB，HEAD `1c7b635`，2026-12-13）实测：

| 语料 | 页数 | 字形 | 字形/页 | 判定 |
|---|---|---|---|---|
| `lesson-20p.txt` | 20 | 31 680 | **1584.0** | ✅ ≥1500 |
| `lesson-20p-sparse.txt` | 20 | 4 571 | 228.6 | ❌ <1500（负控制必须红） |

> `--chars-per-page` 是**校准值**不是理论值：当前 HEAD 的 A4 排版（210×297mm、25mm 边距、
> 10.5pt、1.5 倍行距）下约 1570 字符/页。换排版参数/引擎后先跑
> `tools/measure-perf.py` 看实测页数，再回来调它——**不要**为了让密度过线去改
> 判据或阈值（那需要 ADR-0012）。

## 下一步

```bash
python3 tools/measure-perf.py --matia target/debug/matia-cli \
    --corpus out/perf-corpus/lesson-20p.txt
```

负控制（注入低密度必红、复原必绿）：

```bash
bash tools/fixtures/perf-measure-negative.sh
```

## 目录内容

| 路径 | 是否入库 | 说明 |
|---|---|---|
| `bench/perf-corpus/gen.py` | ✅ | 生成器（只用 Python 标准库，无第三方依赖） |
| `bench/perf-corpus/README.md` | ✅ | 本文件 |
| `out/perf-corpus/*.txt` | ❌ | 生成物（`.gitignore` 的 `/out`） |
| `tools/measure-perf.py` | ✅ | 测量装置（密度硬门 + 耗时报告） |
| `tools/fixtures/perf-measure-negative.sh` | ✅ | 负控制（注入必红、复原必绿） |
| `docs/dev/perf-measurement.md` | ✅ | 完整口径（阈值来源、降级路径、已知局限） |
