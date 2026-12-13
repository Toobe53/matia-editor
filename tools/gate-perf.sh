#!/usr/bin/env bash
# T-056 性能门禁：把 D-20 / budget.rs 的 ms/页 阈值变成一扇**会红的门**。
#
# 判据只有两项，来源固定，**不许在本脚本里新造数字**：
#   · page-layout ≤ 30 ms/页 —— crates/matia-core/src/budget.rs 的
#     `PAGE_LAYOUT.limit_ms`（PRD §23.1；改它需 ADR，见 docs/adr/0012）。
#   · export-pdf  ≤ 30 ms/页 —— D-20「单形态导出 ≤30 ms/页」
#     （docs/dev/spec-gaps.md S-07；docs/dev/perf-measurement.md §1）。
#     注意：budget.rs 的 `EXPORT_PDF` = 10000 ms/100 页是**另一个口径**（100 页整份导出），
#     不是单页阈值；本门判的是 D-20 的单形态导出 ms/页，所以引用 D-20 的 30。
#
# 测量装置：`matia bench --font <otf> --size 100 --rounds 5` 输出的
# `page-layout` / `export-pdf` 两行（T-032 落地的双口径），各取 CLI 自己打印的实测
# 整数 ms/页。口径成立的原因：CLI 里 ms/页 = 中位耗时 ÷ **排版结果的页数**
#（页是排版出来的，不是切出来的），与 docs/dev/perf-measurement.md §2.3 的密度口径同源。
#
# 退出码（严格三档，不许 `|| true` 吞）：
#   0 = 两项都 ≤ 上限（绿）
#   1 = 至少一项超上限；或两项都在阈值内但 `matia bench` 自身非零退出
#       （说明它内置的其它预算项超限，例如 b1-100p-total 外推——同样不许吞）
#   2 = 测不出来：缺 CLI / 建不出 CLI / 缺字体 / bench 命令失败 / 解析不到两行度量
#
# 用法：
#   bash tools/gate-perf.sh
#   MATIA_CLI=/path/to/matia-cli bash tools/gate-perf.sh   # 覆盖二进制路径
#   CARGO_TARGET_DIR=<dir> bash tools/gate-perf.sh         # 优先用 <dir>/debug/matia-cli
#
# 负控制（证明这扇门能红也能绿，且红/绿由阈值决定）：
#   bash tools/fixtures/perf-gate-negative.sh
# 其中 `MATIA_PERF_LIMIT_MS=<n>` 是**只给负控制用**的阈值强制钩子（默认不设置 = 按上面
# 的真实阈值）；`MATIA_PERF_FONT=<path>` 同理供「测不出来」用例注入坏字体路径。
# 生产 / CI / make gates 路径永远不设置这两个变量。
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

# ── 阈值（只引用，不新造）────────────────────────────────────────────────
PAGE_LAYOUT_LIMIT_MS=30   # crates/matia-core/src/budget.rs::PAGE_LAYOUT.limit_ms
EXPORT_PDF_LIMIT_MS=30    # D-20 单形态导出 ≤30 ms/页（spec-gaps S-07）
FONT="${MATIA_PERF_FONT:-$ROOT/assets/fonts/SourceHanSerifSC-Regular.otf}"
SIZE=100
ROUNDS=5

# ── 负控制钩子：阈值强制（默认不设；设了就把两项阈值一起换成强制值）────────
if [ -n "${MATIA_PERF_LIMIT_MS:-}" ]; then
  case "${MATIA_PERF_LIMIT_MS}" in
    *[!0-9]*)
      echo "❌ MATIA_PERF_LIMIT_MS=${MATIA_PERF_LIMIT_MS} 不是非负整数：测不出来" >&2
      exit 2
      ;;
  esac
  PAGE_LAYOUT_LIMIT_MS="${MATIA_PERF_LIMIT_MS}"
  EXPORT_PDF_LIMIT_MS="${MATIA_PERF_LIMIT_MS}"
  echo "（负控制：阈值取强制值 ${MATIA_PERF_LIMIT_MS} ms，仅供 tools/fixtures/perf-gate-negative.sh）"
fi

echo "== T-056 · 性能门禁（matia bench 双口径 ms/页，D-20 / budget.rs）=="
echo "阈值：page-layout ≤ ${PAGE_LAYOUT_LIMIT_MS} ms/页（budget.rs::PAGE_LAYOUT.limit_ms）"
echo "      export-pdf  ≤ ${EXPORT_PDF_LIMIT_MS} ms/页（D-20 单形态导出）"

# ── 定位 matia-cli：显式 MATIA_CLI > $CARGO_TARGET_DIR/debug > cargo build ──
# 与 docs/dev/perf-measurement.md 的复跑清单一致；并行开发时记得带自己的
# CARGO_TARGET_DIR（AGENTS.md 的并行规则），否则会落在仓库默认 target/。
cli_in_target_dir() {
  [ -n "${CARGO_TARGET_DIR:-}" ] || return 1
  case "${CARGO_TARGET_DIR}" in
    /*) printf '%s/debug/matia-cli' "$CARGO_TARGET_DIR" ;;
    *)  printf '%s/%s/debug/matia-cli' "$ROOT" "$CARGO_TARGET_DIR" ;;
  esac
}
CLI="${MATIA_CLI:-}"
if [ -z "$CLI" ] && candidate="$(cli_in_target_dir)"; then
  [ -x "$candidate" ] && CLI="$candidate"
fi
if [ -z "$CLI" ]; then
  echo "构建 matia-cli（cargo build -q -p matia-cli，未找到现成二进制）…"
  if ! command -v cargo >/dev/null 2>&1; then
    echo "❌ 没有 cargo，也找不到 matia-cli：测不出来（可用 MATIA_CLI=<路径> 覆盖）" >&2
    exit 2
  fi
  if ! cargo build -q -p matia-cli; then
    echo "❌ cargo build -p matia-cli 失败：测不出来" >&2
    exit 2
  fi
  if candidate="$(cli_in_target_dir)"; then
    CLI="$candidate"
  else
    CLI="$ROOT/target/debug/matia-cli"
  fi
fi
if [ ! -x "$CLI" ]; then
  echo "❌ matia-cli 不可执行：${CLI}（测不出来；可用 MATIA_CLI=<路径> 覆盖）" >&2
  exit 2
fi

# ── 前置：字体（缺字体 = 测不出来，不静默跳过）────────────────────────────
if [ ! -f "$FONT" ] || [ ! -r "$FONT" ]; then
  echo "❌ 字体不存在或不可读：${FONT}（测不出来，不静默跳过；先 bash scripts/bootstrap.sh 取字体）" >&2
  exit 2
fi

echo "CLI ：$CLI"
echo "字体：${FONT}（$(wc -c <"$FONT" | tr -d ' ') 字节）"
echo "测量：matia bench --font <字体> --size ${SIZE} --rounds ${ROUNDS}"
echo "──────────────────────────────────────────────────────────────"

# ── 跑测量（stdout+stderr 全抓；退出码不吞，后面逐档判定）─────────────────
OUT="$("$CLI" bench --font "$FONT" --size "$SIZE" --rounds "$ROUNDS" 2>&1)"
RC=$?
printf '%s\n' "$OUT" | sed 's/^/  │ /'

# ── 解析两项实测 ms/页（页面排版行是 `实测 N ms / 上限`，导出行是 `实测 N ms/页`）──
page_ms="$(printf '%s\n' "$OUT" | sed -n 's/^ *page-layout *实测 \([0-9][0-9]*\) ms \/.*/\1/p' | head -1)"
export_ms="$(printf '%s\n' "$OUT" | sed -n 's/^ *export-pdf *实测 \([0-9][0-9]*\) ms\/页.*/\1/p' | head -1)"
if [ -z "$page_ms" ] || [ -z "$export_ms" ]; then
  echo "❌ 测不出来：没能解析到 page-layout / export-pdf 的实测 ms/页（matia bench exit=${RC}）" >&2
  echo "   期望输出形如：" >&2
  echo "     page-layout        实测 <N> ms / 上限 <M> ms" >&2
  echo "     export-pdf         实测 <N> ms/页（…）" >&2
  exit 2
fi

# ── 判定：每项打印「实测 / 上限 / PASS|FAIL」，一项超限即红 ────────────────
ok=1
judge() { # judge <名称> <实测> <上限> <阈值来源>
  local name="$1" measured="$2" limit="$3" src="$4"
  if [ "$measured" -le "$limit" ]; then
    printf '  %-12s 实测 %s ms/页 / 上限 %s ms/页  PASS（来源：%s）\n' \
      "$name" "$measured" "$limit" "$src"
  else
    printf '  %-12s 实测 %s ms/页 / 上限 %s ms/页  FAIL（超 %s ms/页；来源：%s）\n' \
      "$name" "$measured" "$limit" "$((measured - limit))" "$src"
    ok=0
  fi
}
judge page-layout "$page_ms" "$PAGE_LAYOUT_LIMIT_MS" "budget::PAGE_LAYOUT.limit_ms"
judge export-pdf "$export_ms" "$EXPORT_PDF_LIMIT_MS" "D-20 单形态导出"

if [ "$ok" -eq 1 ] && [ "$RC" -eq 0 ]; then
  echo "✅ 性能门禁通过（page-layout ${page_ms} ≤ ${PAGE_LAYOUT_LIMIT_MS} ms/页；export-pdf ${export_ms} ≤ ${EXPORT_PDF_LIMIT_MS} ms/页）"
  exit 0
fi

if [ "$ok" -eq 1 ]; then
  # 两项 ms/页 都在阈值内，但 bench 自己非零退出 = 它内置的其它预算项超限
  #（cmd_bench 末尾对 PAGE_LAYOUT / B1_100P_TOTAL / EXPORT_PDF 三项做判定）。
  # 按超限处理，并把归因说清楚——不许因为“我们这两项过了”就把非零退出吞掉。
  echo "❌ 性能门禁未通过：两项 ms/页 都在阈值内，但 matia bench 自身 exit=${RC}（其内置预算超限，例如 b1-100p-total 外推；见上方 CLI 输出）"
  echo "   超预算属于 bug（开发文档 §29）：不得改阈值了事（改阈值需 ADR-0012）。"
  exit 1
fi

echo "❌ 性能门禁未通过：page-layout ${page_ms} ms/页（上限 ${PAGE_LAYOUT_LIMIT_MS}）／export-pdf ${export_ms} ms/页（上限 ${EXPORT_PDF_LIMIT_MS}）"
echo "   超预算属于 bug（开发文档 §29）：不得放宽阈值或跳过测量（改阈值需 ADR-0012）。"
exit 1
