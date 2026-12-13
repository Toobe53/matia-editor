#!/usr/bin/env bash
# 开发工具链体检（R-52 收尾 onboarding）：sccache / cargo-nextest / cargo / 磁盘 /
# [profile.dev] debug 设置 / target 体积。
#
# 设计口径（为什么默认不失败）：
#   - 体检是给新机器「缺什么、怎么装、装了快多少」的说明，不是门禁；
#     `--check` 永不因缺失返回非零，onboarding 第一阶段可直接跑、直接贴。
#   - 需要「缺了就红」的场合（CI / 批次门禁）用 `--require`：只把 sccache / nextest
#     这两个 R-52 未落地工具当必需项，红时**逐个点名**并附安装命令，便于调用方 grep。
#   - `--apply-env` 只往 stdout 写可 eval 的 export 行，说明写 stderr——这样
#     `eval "$(bash tools/devtools-check.sh --apply-env)"` 不会被说明文字污染。
#
# 用法：
#   bash tools/devtools-check.sh                  # = --check：体检（exit 0，缺失不算失败）
#   bash tools/devtools-check.sh --check
#   bash tools/devtools-check.sh --require        # 缺 sccache / nextest → exit 1 并点名
#   eval "$(bash tools/devtools-check.sh --apply-env)"   # 当前 shell 启用 sccache
#   bash tools/devtools-check.sh --help
#
# 退出码：0 = 正常（含 --check 发现缺失、--apply-env 没装 sccache）；
#         1 = --require 缺必需工具；2 = 参数错误 / 看起来不在仓库根。
#
# 阈值与出处：磁盘 10 GB（docs/dev/disk-budget.md 规矩 4）；profile 与收益
# （docs/dev/ai-velocity-guide.md §3.1 / R-52③）；sccache / nextest 收益（同文 §3.2）。
# 本脚本**只读**仓库：不装东西、不改 shell rc、不写 target，因此可反复跑、可进负控制。
set -uo pipefail

# 相对自己定位仓库根（负控制用绝对/相对路径调都成立）。
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
if [ ! -f "${ROOT}/Cargo.toml" ]; then
  echo "❌ ${ROOT} 下没有 Cargo.toml（看起来不在仓库根）" >&2
  exit 2
fi

usage() {
  cat <<'EOF'
用法：bash tools/devtools-check.sh [--check | --require | --apply-env | --help]

  --check     （默认）工具链体检：sccache / cargo-nextest / cargo / 磁盘 / [profile.dev] / target 体积。
              每项 ✅/⚠️ + 安装命令 + 预期收益。缺失不算失败（exit 0）。
  --require   门禁模式：sccache、cargo-nextest 缺任一 → exit 1，并逐个点名胜任工具。
              其余体检项照常打印，但不参与阻断。
  --apply-env 只往 stdout 打印可 eval 的 export 行：export RUSTC_WRAPPER=sccache。
              未装 sccache 时说明写在 stderr、stdout 为空，exit 仍是 0。
  --help      本帮助。

例：
  bash tools/devtools-check.sh
  bash tools/devtools-check.sh --require
  eval "$(bash tools/devtools-check.sh --apply-env)"
  bash tools/fixtures/devtools-check-negative.sh    # 本脚本的负控制（a–e）
EOF
}

MODE="check"
while [ "$#" -gt 0 ]; do
  case "$1" in
    --check) MODE="check" ;;
    --require) MODE="require" ;;
    --apply-env) MODE="apply-env" ;;
    -h | --help) usage; exit 0 ;;
    *)
      printf '❌ 未知参数：%s\n\n' "$1" >&2
      usage >&2
      exit 2
      ;;
  esac
  shift
done

# ---------------------------------------------------------------- 小工具
have() { command -v "$1" >/dev/null 2>&1; }

ok_item() {
  printf '  ✅  %-16s %s\n' "$1" "$2"
}
# 全局计数：--check 的「可改进项数」，只用于结论行（不影响退出码）。
N_WARN=0
warn_item() {
  N_WARN=$((N_WARN + 1))
  printf '  ⚠️  %-16s %s\n' "$1" "$2"
}
note() {
  printf '           %s\n' "$1"
}

# 人类可读的 KB 数（1 KB = 1024 B，与 du -k / df -k 同口径）。
human_kb() {
  awk -v kb="$1" 'BEGIN {
    if (kb >= 1048576) printf "%.1f GB", kb / 1048576;
    else if (kb >= 1024) printf "%.0f MB", kb / 1024;
    else printf "%d KB", kb;
  }'
}

# 从 Cargo.toml 的 [profile.<name>] 段里取 debug 的值；未出现则输出空（= cargo 默认）。
profile_debug() {
  awk -v want="[profile.$1]" '
    /^[[:space:]]*\[/ {
      line = $0
      sub(/[[:space:]]*#.*/, "", line)
      gsub(/[[:space:]]/, "", line)
      inside = (line == want)
      next
    }
    inside && /^[[:space:]]*debug[[:space:]]*=/ {
      v = $0
      sub(/^[^=]*=[[:space:]]*/, "", v)
      sub(/[[:space:]]*#.*/, "", v)
      gsub(/["[:space:]]/, "", v)
      print v
      exit
    }
  ' "${ROOT}/Cargo.toml"
}

# ---------------------------------------------------------------- 探测（只读）
SCCACHE_PATH=""
SCCACHE_VER=""
if have sccache; then
  SCCACHE_PATH="$(command -v sccache)"
  SCCACHE_VER="$(sccache --version 2>/dev/null | head -n 1)"
fi

NEXTEST_VER=""
if have cargo && cargo nextest --version >/dev/null 2>&1; then
  NEXTEST_VER="$(cargo nextest --version 2>/dev/null | head -n 1)"
fi

CARGO_VER=""
if have cargo; then
  CARGO_VER="$(cargo --version 2>/dev/null | head -n 1)"
fi

EXPECTED_CHANNEL=""
if [ -f "${ROOT}/rust-toolchain.toml" ]; then
  EXPECTED_CHANNEL="$(awk -F= '
    /^[[:space:]]*channel[[:space:]]*=/ {
      gsub(/["[:space:]]/, "", $2)
      print $2
      exit
    }
  ' "${ROOT}/rust-toolchain.toml")"
fi

# 目标目录：优先 CARGO_TARGET_DIR（并行开发时每个 worker 一个），否则 <root>/target。
TGT=""
TGT_SRC=""
if [ -n "${CARGO_TARGET_DIR:-}" ]; then
  TGT="${CARGO_TARGET_DIR}"
  TGT_SRC="CARGO_TARGET_DIR"
else
  TGT="${ROOT}/target"
  TGT_SRC="默认"
fi

AVAIL_KB="$(df -k "${ROOT}" 2>/dev/null | tail -n 1 | awk '{print $4}')"
DISK_MIN_KB=10485760 # 10 GB，docs/dev/disk-budget.md 规矩 4

# ---------------------------------------------------------------- --apply-env
if [ "${MODE}" = "apply-env" ]; then
  if [ -n "${SCCACHE_PATH}" ]; then
    printf 'export RUSTC_WRAPPER=sccache\n'
    printf '（sccache：%s；只影响当前 shell。回滚：unset RUSTC_WRAPPER）\n' "${SCCACHE_PATH}" >&2
    if [ -n "${RUSTC_WRAPPER:-}" ] && [ "${RUSTC_WRAPPER}" != "sccache" ]; then
      printf '注意：当前 RUSTC_WRAPPER=%s，会被本次导出覆盖。\n' "${RUSTC_WRAPPER}" >&2
    fi
  else
    printf '（未安装 sccache：不导出 RUSTC_WRAPPER。安装：brew install sccache；装好后重跑本命令）\n' >&2
  fi
  exit 0
fi

# ---------------------------------------------------------------- 体检报告
printf '== Matia 开发工具链体检%s ==\n' \
  "$([ "${MODE}" = "require" ] && printf '（--require）' || printf '（--check）')"
printf '工作区：%s\n' "${ROOT}"
printf '目标目录：%s（%s）\n' "${TGT}" "${TGT_SRC}"
printf '说明：缺失不算失败；要当门禁用 --require（只把 sccache / cargo-nextest 当必需项）。\n'

# 1) sccache
if [ -n "${SCCACHE_PATH}" ]; then
  ok_item "sccache" "已安装：${SCCACHE_VER:-${SCCACHE_PATH}}"
  note "收益：跨 target 共享编译缓存（4–6 个 worker 各 target/<name> 会重复编译同一批依赖）"
else
  warn_item "sccache" "未安装（可选；R-52 建议装）"
  note "安装：brew install sccache   # 或 cargo install sccache"
  note "收益：跨 target 共享缓存，冷构建 20–30 分钟 → 几分钟（docs/dev/ai-velocity-guide.md §3.2）"
fi

# 2) cargo-nextest
if [ -n "${NEXTEST_VER}" ]; then
  ok_item "cargo-nextest" "已安装：${NEXTEST_VER}"
  note "收益：测试执行快 2–3×；--partition 可把分片分给多个 agent（§3.2）"
  note "限制：nextest 不跑 doctest（需要时补 cargo test --doc），详见 docs/dev/devtools.md §5.2"
else
  warn_item "cargo-nextest" "未安装（可选；R-52 建议装）"
  note "安装：cargo install cargo-nextest --locked"
  note "收益：测试执行快 2–3×，支持 --partition 分片（§3.2）"
fi

# 3) cargo（版本 + rust-toolchain.toml 一致性）
if [ -n "${CARGO_VER}" ]; then
  if [ -z "${EXPECTED_CHANNEL}" ]; then
    ok_item "cargo" "${CARGO_VER}"
  else
    case "${CARGO_VER}" in
      *"${EXPECTED_CHANNEL}"*)
        ok_item "cargo" "${CARGO_VER}（与 rust-toolchain.toml channel ${EXPECTED_CHANNEL} 一致）"
        ;;
      *)
        warn_item "cargo" "${CARGO_VER}（rust-toolchain.toml 期望 ${EXPECTED_CHANNEL}）"
        note "建议：本机 rustup 应自动按 rust-toolchain.toml override；不一致时检查 which cargo / 多套 rustup"
        ;;
    esac
  fi
else
  warn_item "cargo" "找不到 cargo"
  note "安装：curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh（或按 rust-toolchain.toml 用 rustup）"
fi

# 4) 磁盘可用（10 GB 阈值）
if printf '%s' "${AVAIL_KB}" | grep -Eq '^[0-9]+$'; then
  AVAIL_H="$(human_kb "${AVAIL_KB}")"
  if [ "${AVAIL_KB}" -ge "${DISK_MIN_KB}" ]; then
    ok_item "磁盘" "可用 ${AVAIL_H}（阈值 10 GB）"
  else
    warn_item "磁盘" "可用 ${AVAIL_H}，低于 10 GB 阈值"
    note "建议：先清 target/<worker> 与 /tmp（docs/dev/disk-budget.md 规矩 4）"
  fi
else
  warn_item "磁盘" "测不出来（df -k 失败或输出不可解析）"
fi

# 5) [profile.dev] debug 设置（dev 为主，test 一并看）
DEV_DEBUG="$(profile_debug dev)"
TEST_DEBUG="$(profile_debug test)"
if [ "${DEV_DEBUG}" = "line-tables-only" ] &&
  { [ -z "${TEST_DEBUG}" ] || [ "${TEST_DEBUG}" = "line-tables-only" ]; }; then
  ok_item "[profile.dev]" "debug=line-tables-only（test=${TEST_DEBUG:-未设}）"
  note "收益：target 体积/链接时间下降（R-52③ 实测 608M→469M，−22.9%；冷构建 18.25s→15.97s）"
else
  warn_item "[profile.dev]" "debug=${DEV_DEBUG:-未设（cargo 默认 debug=2）}（test=${TEST_DEBUG:-未设}）"
  note "建议：Cargo.toml 设 [profile.dev] debug=\"line-tables-only\"（docs/dev/ai-velocity-guide.md §3.1）"
  note "收益：target 从 ~13 GB 降到约 5–6 GB，链接显著变快（§3.1；R-52③ 已落地，若此处告警说明树落后）"
fi

# 6) target 体积（含 CARGO_TARGET_DIR）
if [ -d "${TGT}" ]; then
  SIZE_KB="$(du -sk "${TGT}" 2>/dev/null | awk 'NR == 1 {print $1}')"
  if printf '%s' "${SIZE_KB}" | grep -Eq '^[0-9]+$'; then
    PCT="?"
    if printf '%s' "${AVAIL_KB}" | grep -Eq '^[0-9]+$' && [ "${AVAIL_KB}" -gt 0 ]; then
      PCT="$(awk -v s="${SIZE_KB}" -v a="${AVAIL_KB}" 'BEGIN {printf "%.0f", s * 100 / a}')"
    fi
    ok_item "target 体积" "$(human_kb "${SIZE_KB}")（约占可用盘 ${PCT}%）"
  else
    warn_item "target 体积" "测不出来（du -sk 失败：${TGT}）"
  fi
  note "建议：worker 完工删自己的 target/<name>；不要每批 rm -rf 集成树（docs/dev/disk-budget.md）"
else
  warn_item "target 体积" "尚无 ${TGT}（未构建：首次 cargo 会冷编译）"
  note "说明：目标目录尚不存在，构建后本项会显示体积；并行开发务必用自己的 CARGO_TARGET_DIR"
fi

# ---------------------------------------------------------------- 结论 / --require
if [ "${MODE}" = "check" ]; then
  printf '\n✅ 工具链体检完成（%d 项可改进；--check 缺失不算失败）\n' "${N_WARN}"
  if [ -z "${SCCACHE_PATH}" ] || [ -z "${NEXTEST_VER}" ]; then
    printf '   下一步（可选）：brew install sccache && cargo install cargo-nextest --locked\n'
    printf '   启用 sccache：eval "$(bash tools/devtools-check.sh --apply-env)"\n'
  fi
  exit 0
fi

# --require：只把 sccache / cargo-nextest 当必需项（任务卡口径），其余体检项不阻断。
printf '\n== --require 阻断检查（必需项：sccache、cargo-nextest）==\n'
MISSING=0
if [ -z "${SCCACHE_PATH}" ]; then
  printf '  ❌ 缺少必需工具：sccache（安装：brew install sccache）\n'
  MISSING=$((MISSING + 1))
else
  printf '  ✅ sccache：%s\n' "${SCCACHE_PATH}"
fi
if [ -z "${NEXTEST_VER}" ]; then
  printf '  ❌ 缺少必需工具：cargo-nextest（安装：cargo install cargo-nextest --locked）\n'
  MISSING=$((MISSING + 1))
else
  printf '  ✅ cargo-nextest：%s\n' "${NEXTEST_VER}"
fi

if [ "${MISSING}" -gt 0 ]; then
  printf '❌ --require：必需工具缺失 %d 项 → exit 1\n' "${MISSING}"
  exit 1
fi
printf '✅ --require：必需工具齐全（sccache、cargo-nextest）\n'
exit 0
