#!/usr/bin/env bash
# fuzz 冒烟（R-49 ④）——fuzz 目标存在性检查 + 环境可用时真 build/跑。
#
# 为什么要有它：外部审查的抱怨是「fuzz.yml 里目标缺失就打印 SKIP，永远绿」。
# 本脚本把「目标缺失」变成**真失败（exit 1）**，并明确区分两类情况：
#   0 = 通过；或**环境缺 nightly/cargo-fuzz** → 打印 `SKIP:` + 原因（exit 0，但绝不说"通过"）
#       （此时降级跑仓库既有的确定性畸形样本测试，作为 libFuzzer 的廉价替代）
#   1 = **真失败**：必需目标缺失 / fuzz build 失败 / fuzz run 发现 crash / 降级检查红
#
# 用法：
#   bash tools/fuzz-smoke.sh
#   FUZZ_SECONDS=30 bash tools/fuzz-smoke.sh            # 每个目标跑多少秒（默认 30）
#   bash tools/fuzz-smoke.sh --self-test                # 自证：目标缺失必须红、目标齐全不假红
# 夹具钩子（生产/CI 不设置）：
#   MATIA_FUZZ_SMOKE_ROOT=<dir>       仓库根覆盖（自证用）
#   MATIA_FUZZ_SMOKE_FORCE_SKIP=1     强制走「环境缺失」分支（自证用，不碰真 cargo 环境）
set -uo pipefail

# ── 自证模式（证明"目标缺失 → 红"这一步真的会红，而不是永远绿）────────────
# 这是本脚本唯一能脱离 nightly 复现的判据（libFuzzer 本身需要 nightly）。
if [ "${1:-}" = "--self-test" ]; then
  SELF="$(mktemp -d -t matia-fuzz-smoke-selftest)"
  trap 'rm -rf "$SELF"' EXIT INT TERM
  SCRIPT="$0"
  self_fail() { echo "❌ fuzz-smoke --self-test 失败：$1"; exit 1; }

  echo "== fuzz-smoke 自证 =="
  echo "-- 1) 空根（没有 fuzz 目标）→ 必须 exit 1 且点名缺失"
  mkdir -p "$SELF/empty"
  MATIA_FUZZ_SMOKE_ROOT="$SELF/empty" MATIA_FUZZ_SMOKE_FORCE_SKIP=1 bash "$SCRIPT" >"$SELF/empty.log" 2>&1
  rc=$?
  [ "$rc" -eq 1 ] || { cat "$SELF/empty.log"; self_fail "空根 exit=${rc}（要求 1：目标缺失必须红）"; }
  grep -q '目标缺失' "$SELF/empty.log" || { cat "$SELF/empty.log"; self_fail "空根红了但没有点名「目标缺失」"; }

  echo "-- 2) 目标齐全（fuzz/Cargo.toml + 两个 target 文件）→ 必须 exit 0（环境缺失时打 SKIP）"
  mkdir -p "$SELF/ok/fuzz/fuzz_targets"
  printf '[workspace]\n' >"$SELF/ok/fuzz/Cargo.toml"
  : >"$SELF/ok/fuzz/fuzz_targets/mta_parse.rs"
  : >"$SELF/ok/fuzz/fuzz_targets/font_parse.rs"
  MATIA_FUZZ_SMOKE_ROOT="$SELF/ok" MATIA_FUZZ_SMOKE_FORCE_SKIP=1 bash "$SCRIPT" >"$SELF/ok.log" 2>&1
  rc=$?
  [ "$rc" -eq 0 ] || { cat "$SELF/ok.log"; self_fail "目标齐全 exit=${rc}（要求 0）"; }
  grep -q '✅ 目标存在' "$SELF/ok.log" || { cat "$SELF/ok.log"; self_fail "目标齐全但没有打「✅ 目标存在」"; }
  grep -q 'SKIP:' "$SELF/ok.log" || { cat "$SELF/ok.log"; self_fail "强制跳过分支没有打印「SKIP:」（环境缺失被冒充成通过？）"; }
  grep -q '❌' "$SELF/ok.log" && { cat "$SELF/ok.log"; self_fail "目标齐全却出现 ❌"; }

  echo "-- 3) 只缺一个目标（有 mta_parse、缺 font_parse）→ 必须 exit 1 且点名 font_parse"
  mkdir -p "$SELF/one/fuzz/fuzz_targets"
  printf '[workspace]\n' >"$SELF/one/fuzz/Cargo.toml"
  : >"$SELF/one/fuzz/fuzz_targets/mta_parse.rs"
  MATIA_FUZZ_SMOKE_ROOT="$SELF/one" MATIA_FUZZ_SMOKE_FORCE_SKIP=1 bash "$SCRIPT" >"$SELF/one.log" 2>&1
  rc=$?
  [ "$rc" -eq 1 ] || { cat "$SELF/one.log"; self_fail "缺一个目标 exit=${rc}（要求 1）"; }
  grep -q 'font_parse' "$SELF/one.log" || { cat "$SELF/one.log"; self_fail "缺 font_parse 但没有点名它"; }

  echo
  echo "✅ fuzz-smoke 自证通过（缺目标必红且点名 / 目标齐全不假红 / 环境缺失打印 SKIP）"
  exit 0
fi

ROOT="${MATIA_FUZZ_SMOKE_ROOT:-$(cd "$(dirname "$0")/.." && pwd)}"
cd "$ROOT" || { echo "❌ 进不去根目录：$ROOT"; exit 1; }

REQUIRED_TARGETS=(mta_parse font_parse)
FUZZ_SECONDS="${FUZZ_SECONDS:-30}"

echo "== fuzz 冒烟（R-49 ④：拒绝「目标缺失静默跳过」）=="
echo "根目录：$ROOT"

# ── 1) 目标存在性：必需目标缺失 = 真失败 ──────────────────────────────────
bad=0
if [ -f "$ROOT/fuzz/Cargo.toml" ]; then
  echo "  ✅ fuzz 工程：fuzz/Cargo.toml"
else
  echo "  ❌ 缺 fuzz/Cargo.toml（cargo-fuzz 工程 = 目标能被 cargo fuzz 发现的前提）"
  bad=1
fi
for t in "${REQUIRED_TARGETS[@]}"; do
  if [ -f "$ROOT/fuzz/fuzz_targets/$t.rs" ]; then
    echo "  ✅ 目标存在：fuzz/fuzz_targets/$t.rs"
  else
    echo "  ❌ 目标缺失：fuzz/fuzz_targets/$t.rs（R-49 要求至少 mta_parse/font_parse 两个真目标）"
    bad=1
  fi
done
if [ "$bad" -ne 0 ]; then
  echo "❌ fuzz 冒烟失败：必需目标缺失（这是真失败，不是环境缺失）"
  exit 1
fi

# ── 2) 环境探测：nightly + cargo-fuzz ────────────────────────────────────
# 注意：不要直接用 `cargo +nightly --version` 探测——本机实测它会在缺 nightly 时
# 触到 rustup 的网络同步并**挂住 >60s**（被本脚本自己的 60s 之外的等待拖死）。
# 优先问 rustup 的本地工具链清单（快，纯本地）；非 rustup 安装才退回**限时**执行。
bounded() { # bounded <秒> <命令...>：超时返回 124，否则返回命令退出码
  local secs="$1"; shift
  "$@" >/dev/null 2>&1 &
  local pid=$! i=0
  while kill -0 "$pid" 2>/dev/null; do
    if [ "$i" -ge $((secs * 10)) ]; then
      kill -9 "$pid" 2>/dev/null
      wait "$pid" 2>/dev/null
      return 124
    fi
    sleep 0.1
    i=$((i + 1))
  done
  wait "$pid"
}

have_nightly=0
have_cargo_fuzz=0
if command -v rustup >/dev/null 2>&1; then
  rustup toolchain list 2>/dev/null | grep -qE '^nightly' && have_nightly=1
elif command -v cargo >/dev/null 2>&1; then
  bounded 15 cargo +nightly --version && have_nightly=1
fi
command -v cargo-fuzz >/dev/null 2>&1 && have_cargo_fuzz=1

if [ "${MATIA_FUZZ_SMOKE_FORCE_SKIP:-0}" = "1" ] || [ "$have_nightly" -ne 1 ] || [ "$have_cargo_fuzz" -ne 1 ]; then
  if [ "${MATIA_FUZZ_SMOKE_FORCE_SKIP:-0}" = "1" ]; then
    why="自证模式强制跳过（MATIA_FUZZ_SMOKE_FORCE_SKIP=1）"
  elif [ "$have_nightly" -ne 1 ]; then
    why="缺 nightly 工具链（rustup toolchain install nightly）"
  else
    why="缺 cargo-fuzz（cargo install cargo-fuzz --locked）"
  fi
  echo "⚠ SKIP: $why"
  echo "   libFuzzer 目标 **未运行/未验证**（不伪造运行结果）；安装后重跑本脚本即可真跑。"
  echo "   CI 侧真跑在 .github/workflows/fuzz.yml（每台 runner 现场装 nightly + cargo-fuzz）。"

  # ── 降级：仓库既有的确定性畸形样本（robustness.rs 自述是 fuzz 的廉价替代）──
  # 只在真实仓库根跑（自证夹具目录里没有 Cargo.toml，跳过降级）。
  if [ -f "$ROOT/Cargo.toml" ] && command -v cargo >/dev/null 2>&1; then
    echo "== 降级：cargo test -p matia-core --test robustness（已知畸形样本，确定性护栏）=="
    if ! cargo test -p matia-core --test robustness; then
      echo "❌ 降级检查失败：畸形输入测试红了（这是真失败，不是环境缺失）"
      exit 1
    fi
    echo "✅ fuzz 冒烟 SKIP（环境缺 nightly/cargo-fuzz：libFuzzer 未运行；降级畸形样本测试通过）"
  else
    echo "✅ fuzz 冒烟 SKIP（自证/夹具根：不跑降级 cargo test）"
  fi
  exit 0
fi

echo "环境：nightly ✅ cargo-fuzz ✅"

# ── 3) 真跑：每个目标 build + 限时 run ────────────────────────────────────
for t in "${REQUIRED_TARGETS[@]}"; do
  echo "-- cargo +nightly fuzz build $t"
  if ! cargo +nightly fuzz build "$t"; then
    echo "❌ fuzz build 失败：${t}（这是真失败，不是环境缺失）"
    exit 1
  fi
  echo "-- cargo +nightly fuzz run $t -- -max_total_time=${FUZZ_SECONDS}"
  if ! cargo +nightly fuzz run "$t" -- -max_total_time="$FUZZ_SECONDS"; then
    echo "❌ fuzz run 失败：${t}（发现 crash 或运行环境真失败）"
    exit 1
  fi
done

echo "✅ fuzz 冒烟通过（mta_parse / font_parse 各 build + ${FUZZ_SECONDS}s run）"
