#!/usr/bin/env bash
# 开发工具链体检（tools/devtools-check.sh，R-52 收尾 onboarding）的**负控制** ——
# 证明体检**该绿时绿、该红时红、红的时候点名**，而且全程不写仓库。
#
# 为什么必须有它：AGENTS.md 硬规则「tools/ 下的门禁脚本必须配一条负控制——故意造违规，
# 证明它真能红」。本脚本的门禁面是 `--require`；最容易坏的三种写法是：
#   ① 永远绿（缺工具也 exit 0——那就不是门禁）；
#   ② 永远红（硬编码 exit 1，看起来"抓得住"但其实不检测 PATH）；
#   ③ 红但不点名（调用方不知道缺什么、怎么装）。
# 本负控制因此不只验证"屏蔽 sccache 后红"，还**用临时 shim 自证 b2**：
# 把 sccache 放回 PATH → `--require` 不再点名 sccache（②的排除），说明红/绿由真实检测决定。
#
# 五个用例（任何一步不符即 exit 1；前置条件缺失 exit 2）：
#   a) 正常体检（默认 --check）→ exit 0，且打印结论行；CARGO_TARGET_DIR 被正确解析
#      （a1 不设时用 <root>/target；a2 设隔离目录时显示该目录与体积）；
#   b) 用 PATH 屏蔽 sccache 后 `--require` → exit 1，且输出**点名** sccache；
#      b2 自证：在屏蔽后的 PATH 前插一个临时 sccache shim → `--require` 不再点名 sccache
#      （红/绿确实来自检测，不是硬编码）；
#   c) PATH 恢复后 `--check` → exit 0，且 sccache 可见性与跑之前一致（夹具无环境残留）；
#   d) `git status --porcelain` 前后相等（脚本/夹具不写仓库）；
#   e) `--apply-env` 输出校验：有 sccache 时 stdout 必须只有
#      `export RUSTC_WRAPPER=sccache` 且 `eval` 后 RUSTC_WRAPPER=sccache；真机没有则 SKIP
#      打印；e2 用临时 shim 自证「有 sccache」分支输出可 eval（无 sccache 的机器也不会漏测）。
#
# 隔离：所有运行都用夹具独占的 CARGO_TARGET_DIR（$TMP/target-isolated），
#      避免在 `make gates` 里对 6 GB 的真实 target 反复 du（脚本语义不变，只影响"体积"那一行）；
#      不 export 任何 PATH/CARGO_TARGET_DIR 到夹具之外。拿门禁锁跑，避免与并行者门禁互扰。
#
# 用法：bash tools/fixtures/devtools-check-negative.sh
set -uo pipefail
# 注入/观测 PATH 期间持有门禁锁（与其它负控制同规矩）。
. "$(cd "$(dirname "$0")/../.." && pwd)/scripts/gate-lock.sh" && matia_gate_lock
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"; cd "${ROOT}" || exit 2

SCRIPT="tools/devtools-check.sh"
TMP="$(mktemp -d -t matia-devtools-negative)"
ISOLATED_TARGET="${TMP}/target-isolated"
# 夹具自己的 target 目录：先放一点确定性体积，让「target 体积」分支被真正执行到。
mkdir -p "${ISOLATED_TARGET}" || { echo "❌ 夹具自检失败：无法创建 ${ISOLATED_TARGET}" >&2; exit 2; }
dd if=/dev/zero of="${ISOLATED_TARGET}/probe.bin" bs=1024 count=1024 >/dev/null 2>&1 ||
  { echo "❌ 夹具自检失败：无法写 ${ISOLATED_TARGET}/probe.bin" >&2; exit 2; }

BASH_BIN="$(command -v bash)"
SCCACHE_WAS=""
if command -v sccache >/dev/null 2>&1; then SCCACHE_WAS="1"; fi
STATUS_BEFORE="$(git status --porcelain)"

cleanup() {
  matia_gate_unlock
  rm -rf "${TMP}"
}
trap cleanup EXIT INT TERM

fail() {
  echo "❌ 负控制失败：$1"
  local f
  for f in "${TMP}"/a1.log "${TMP}"/a2.log "${TMP}"/b.log "${TMP}"/b2.log \
    "${TMP}"/c.log "${TMP}"/e.log "${TMP}"/e2.log; do
    if [ -f "$f" ]; then
      echo "--- $(basename "$f")（尾部 15 行）---"
      tail -15 "$f"
    fi
  done
  exit 1
}

# 运行体检脚本：$1=日志文件，余下=参数。外部命令用绝对路径（屏蔽 PATH 时 bash 仍可定位）。
run_default() { # run_default <log> [args...]
  local log="$1"
  shift
  ( cd "${ROOT}" && unset CARGO_TARGET_DIR && "${BASH_BIN}" "${SCRIPT}" "$@" >"${log}" 2>&1 )
}
run_isolated() { # run_isolated <log> [args...]
  local log="$1"
  shift
  ( cd "${ROOT}" && CARGO_TARGET_DIR="${ISOLATED_TARGET}" "${BASH_BIN}" "${SCRIPT}" "$@" >"${log}" 2>&1 )
}
run_with_path() { # run_with_path <log> <path> [args...]
  local log="$1" p="$2"
  shift 2
  ( cd "${ROOT}" && PATH="$p" CARGO_TARGET_DIR="${ISOLATED_TARGET}" "${BASH_BIN}" "${SCRIPT}" "$@" >"${log}" 2>&1 )
}

[ -f "${SCRIPT}" ] || { echo "❌ 找不到 ${SCRIPT}（负控制对象不存在）" >&2; exit 2; }

echo "== R-52 工具链体检负控制（${SCRIPT}）=="
echo "工作区：${ROOT}"
echo "sccache：$([ -n "${SCCACHE_WAS}" ] && echo '本机已安装' || echo '本机未安装（--require 的绿分支用 shim 验，见 b2/e2）')"
echo

# ---------------------------------------------------------------- a) 正常体检 → exit 0
echo "== a) 正常体检：必须 exit 0 且打印结论 =="
run_default "${TMP}/a1.log"; rc=$?
[ "${rc}" -eq 0 ] || { cat "${TMP}/a1.log"; fail "a1 默认路径体检不是 exit 0（实际 ${rc}）"; }
grep -q '✅ 工具链体检完成' "${TMP}/a1.log" || { cat "${TMP}/a1.log"; fail "a1 缺结论行「✅ 工具链体检完成」"; }
grep -qF "${ROOT}/target" "${TMP}/a1.log" || { cat "${TMP}/a1.log"; fail "a1 未把默认 target 解析为 <root>/target"; }
echo "  ✅ a1 exit 0；默认目标目录 = ${ROOT}/target"

run_isolated "${TMP}/a2.log"; rc=$?
[ "${rc}" -eq 0 ] || { cat "${TMP}/a2.log"; fail "a2 隔离目标体检不是 exit 0（实际 ${rc}）"; }
grep -qF "${ISOLATED_TARGET}" "${TMP}/a2.log" || { cat "${TMP}/a2.log"; fail "a2 未把 CARGO_TARGET_DIR 解析进体检输出"; }
grep -q 'target 体积' "${TMP}/a2.log" || { cat "${TMP}/a2.log"; fail "a2 缺「target 体积」行"; }
grep -q '约占可用盘' "${TMP}/a2.log" || { cat "${TMP}/a2.log"; fail "a2 缺 target 体积占比"; }
grep -qF '[profile.dev]' "${TMP}/a2.log" || { cat "${TMP}/a2.log"; fail "a2 缺 [profile.dev] 检查行"; }
grep -q '磁盘' "${TMP}/a2.log" || { cat "${TMP}/a2.log"; fail "a2 缺磁盘检查行"; }
A2_TGT="$(sed -n 's/^目标目录：\(.*\)（CARGO_TARGET_DIR）$/\1/p' "${TMP}/a2.log")"
A2_SIZE="$(grep -E '^  ✅  target 体积' "${TMP}/a2.log" | head -1 | sed -E 's/^.*target 体积  *//')"
echo "  ✅ a2 exit 0；CARGO_TARGET_DIR 被解析为目标目录 ${A2_TGT}（${A2_SIZE}）"

# ---------------------------------------------------------------- b) PATH 屏蔽 sccache → exit 1 且点名
echo
echo "== b) 用 PATH 屏蔽 sccache 后 --require：必须 exit 1 且点名 =="
# 逐目录过滤：含 sccache 的目录换成一个只镜像 cargo 系工具的临时目录（若 cargo 与 sccache 同目录，
# 直接去掉整个目录会把 cargo 一起屏蔽，所以不能简单删目录）。
build_masked_path() {
  local IFS=':'
  local d dabs mirror out="" t
  for d in $PATH; do
    [ -n "$d" ] || continue
    if [ -f "$d/sccache" ] || [ -L "$d/sccache" ]; then
      dabs="$(cd "$d" 2>/dev/null && pwd)" || dabs="$d"
      mirror="${TMP}/mirror$(printf '%s' "$dabs" | tr '/:. ' '____')"
      mkdir -p "$mirror" || return 1
      for t in cargo rustc rustup cargo-nextest rustfmt cargo-clippy clippy-driver rustdoc; do
        if [ -e "$dabs/$t" ]; then ln -sf "$dabs/$t" "$mirror/$t"; fi
      done
      out="${out}:${mirror}"
    else
      out="${out}:${d}"
    fi
  done
  printf '%s' "${out#:}"
}
MASKED_PATH="$(build_masked_path)" || fail "构造屏蔽 PATH 失败"
[ -n "${MASKED_PATH}" ] || fail "屏蔽 PATH 为空"
# 自证屏蔽有效：屏蔽后的 PATH 里找不到 sccache，但 cargo 还在（否则下一轮测的是"没 cargo"）。
if ( PATH="${MASKED_PATH}" command -v sccache >/dev/null 2>&1 ); then
  fail "夹具自检失败：屏蔽后的 PATH 仍能找到 sccache（屏蔽没生效）"
fi
if ! ( PATH="${MASKED_PATH}" command -v cargo >/dev/null 2>&1 ); then
  echo "❌ 夹具前置条件不满足：屏蔽 sccache 的 PATH 里找不到 cargo（无法继续 b）" >&2
  exit 2
fi
run_with_path "${TMP}/b.log" "${MASKED_PATH}" --require; rc=$?
[ "${rc}" -eq 1 ] || { cat "${TMP}/b.log"; fail "b 屏蔽 sccache 后 --require 期望 exit 1，实际 ${rc}"; }
grep -q '缺少必需工具：sccache' "${TMP}/b.log" || { cat "${TMP}/b.log"; fail "b exit 1 但输出没有点名 sccache（归因不清）"; }
grep -q '安装：brew install sccache' "${TMP}/b.log" || { cat "${TMP}/b.log"; fail "b 点名了但没有安装命令（不确定怎么修）"; }
echo "  ✅ b exit 1 且点名：$(grep -o '缺少必需工具：sccache' "${TMP}/b.log" | head -1)"

# b2 自证：把 sccache 以 shim 身份放回 PATH → --require 不再点名 sccache（红/绿由真实检测决定）。
SHIM="${TMP}/shim"
mkdir -p "${SHIM}"
cat >"${SHIM}/sccache" <<'SHIM_EOF'
#!/usr/bin/env bash
if [ "${1:-}" = "--version" ]; then echo "sccache 0.9.0 (fixture shim)"; exit 0; fi
echo "fixture sccache shim"; exit 0
SHIM_EOF
chmod +x "${SHIM}/sccache"
SHIM_PATH="${SHIM}:${MASKED_PATH}"
run_with_path "${TMP}/b2.log" "${SHIM_PATH}" --require; rc=$?
if grep -q '缺少必需工具：sccache' "${TMP}/b2.log"; then
  cat "${TMP}/b2.log"; fail "b2 自证失败：shim 提供 sccache 后 --require 仍点名 sccache（检测不随 PATH 变化？）"
fi
grep -q '✅  sccache' "${TMP}/b2.log" || { cat "${TMP}/b2.log"; fail "b2 自证失败：shim 提供 sccache 后体检没有把它判为已安装"; }
echo "  ✅ b2 自证：同一 PATH 前插 shim 后不再点名 sccache（exit ${rc}；nextest 若缺失仍为 1，但 sccache 不再被点名 → 红/绿由检测决定）"

# ---------------------------------------------------------------- c) PATH 恢复 → exit 0
echo
echo "== c) PATH 恢复后 --check：必须 exit 0，且环境无残留 =="
run_isolated "${TMP}/c.log"; rc=$?
[ "${rc}" -eq 0 ] || { cat "${TMP}/c.log"; fail "c PATH 恢复后 --check 不是 exit 0（实际 ${rc}）"; }
grep -q '✅ 工具链体检完成' "${TMP}/c.log" || { cat "${TMP}/c.log"; fail "c 缺结论行"; }
SCCACHE_NOW=""
if command -v sccache >/dev/null 2>&1; then SCCACHE_NOW="1"; fi
[ "${SCCACHE_WAS}" = "${SCCACHE_NOW}" ] || fail "c sccache 可见性在夹具前后不一致（PATH/环境被污染）"
echo "  ✅ c exit 0；sccache 可见性前后一致（$([ -n "${SCCACHE_NOW}" ] && echo 有 || echo 无)）"

# ---------------------------------------------------------------- d) 不写仓库
echo
echo "== d) 不写仓库：git status 前后相等 =="
STATUS_AFTER="$(git status --porcelain)"
[ "${STATUS_BEFORE}" = "${STATUS_AFTER}" ] ||
  { printf '%s\n' "--- before ---" "${STATUS_BEFORE}" "--- after ---" "${STATUS_AFTER}"; fail "跑完后工作区变了（脚本/夹具写仓库了）"; }
echo "  ✅ git status --porcelain 前后相等（无新增/删除/修改）"

# ---------------------------------------------------------------- e) --apply-env 输出校验
echo
echo "== e) --apply-env 输出校验 =="
apply_env_stdout() { # apply_env_stdout <log> <path|-> ：stdout 写 log，stderr 丢弃
  local log="$1" p="$2"
  if [ "$p" = "-" ]; then
    ( cd "${ROOT}" && "${BASH_BIN}" "${SCRIPT}" --apply-env 2>/dev/null >"${log}" )
  else
    ( cd "${ROOT}" && PATH="$p" "${BASH_BIN}" "${SCRIPT}" --apply-env 2>/dev/null >"${log}" )
  fi
}
# e0（确定性）：在屏蔽 sccache 的 PATH 下（== 无 sccache）→ exit 0、stdout 为空、
# stderr 给出「未安装」说明（缺 sccache 的机器也必须走通，注释/说明不能污染 eval 输入）。
( cd "${ROOT}" && PATH="${MASKED_PATH}" "${BASH_BIN}" "${SCRIPT}" --apply-env \
    >"${TMP}/e0.log" 2>"${TMP}/e0.err" ); rc=$?
[ "${rc}" -eq 0 ] || { cat "${TMP}/e0.err"; fail "e0 无 sccache 时 --apply-env 不是 exit 0（实际 ${rc}）"; }
[ ! -s "${TMP}/e0.log" ] || { cat "${TMP}/e0.log"; fail "e0 无 sccache 时 stdout 必须为空（不应输出不可 eval 的内容）"; }
grep -q 'sccache' "${TMP}/e0.err" || { cat "${TMP}/e0.err"; fail "e0 无 sccache 时 stderr 没有说明（用户不知道缺什么）"; }
echo "  ✅ e0 无 sccache：exit 0 / stdout 为空 / stderr 说明缺失（eval 安全）"

if [ -n "${SCCACHE_WAS}" ]; then
  apply_env_stdout "${TMP}/e.log" "-"; rc=$?
  [ "${rc}" -eq 0 ] || { cat "${TMP}/e.log"; fail "e 有 sccache 时 --apply-env 不是 exit 0"; }
  [ "$(wc -l <"${TMP}/e.log" | tr -d ' ')" -eq 1 ] || { cat "${TMP}/e.log"; fail "e 有 sccache 时 stdout 应只有 1 行 export"; }
  grep -qx 'export RUSTC_WRAPPER=sccache' "${TMP}/e.log" || { cat "${TMP}/e.log"; fail "e stdout 不是精确的 export RUSTC_WRAPPER=sccache"; }
  ( RUSTC_WRAPPER=""; eval "$(cat "${TMP}/e.log")"; [ "${RUSTC_WRAPPER:-}" = "sccache" ] ) ||
    fail "e eval 之后 RUSTC_WRAPPER 不是 sccache（输出不可 eval）"
  echo "  ✅ e 真机有 sccache：stdout 恰为「export RUSTC_WRAPPER=sccache」，eval 后生效"
else
  echo "  ⏭ SKIP e（真机未装 sccache）"
fi
# e2 自证：用 shim 覆盖「有 sccache」分支（无 sccache 的机器也要证明 export 行可 eval）。
apply_env_stdout "${TMP}/e2.log" "${SHIM_PATH}"; rc=$?
[ "${rc}" -eq 0 ] || { cat "${TMP}/e2.log"; fail "e2 shim 下 --apply-env 不是 exit 0"; }
grep -qx 'export RUSTC_WRAPPER=sccache' "${TMP}/e2.log" || { cat "${TMP}/e2.log"; fail "e2 shim 下 stdout 不是精确 export 行"; }
( RUSTC_WRAPPER=""; eval "$(cat "${TMP}/e2.log")"; [ "${RUSTC_WRAPPER:-}" = "sccache" ] ) ||
  fail "e2 eval 之后 RUSTC_WRAPPER 不是 sccache"
echo "  ✅ e2 自证：shim 提供 sccache 时 stdout 恰为 export 行，eval 后 RUSTC_WRAPPER=sccache"

echo
echo "✅ 工具链体检负控制通过（a 正常 exit 0 / b 屏蔽 sccache 后 --require exit 1 且点名 / c 恢复后 exit 0 / d 不写仓库 / e --apply-env 输出可 eval）"
