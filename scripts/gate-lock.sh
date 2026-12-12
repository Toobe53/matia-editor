#!/usr/bin/env bash
# 门禁互斥锁：负控制夹具注入探针期间独占，避免并行者的 check-code-rules 假红。
# 实测事故：J2 首次跑 make gates 时撞上别人夹具留下的 __r8_probe.rs，报假红。
# check-code-rules 都会看到探针而假红（J2 与 lead 都实测撞到过）。
# 用法：在夹具里 `source scripts/precommit.sh --lock-helper` 后调 matia_gate_lock / matia_gate_unlock
matia_gate_lock() {
  local lockfile="${MATIA_GATE_LOCK:-${TMPDIR:-/tmp}/matia-gate.lock}"
  local tries=0
  while ! mkdir "$lockfile.d" 2>/dev/null; do
    tries=$((tries + 1))
    if [ "$tries" -gt 600 ]; then
      echo "⚠ 等门禁锁超过 60s，强行继续（锁文件：$lockfile.d）" >&2
      return 0
    fi
    sleep 0.1
  done
  export MATIA_GATE_LOCK_HELD=1
  trap 'matia_gate_unlock' EXIT INT TERM
}

matia_gate_unlock() {
  local lockfile="${MATIA_GATE_LOCK:-${TMPDIR:-/tmp}/matia-gate.lock}"
  [ "${MATIA_GATE_LOCK_HELD:-0}" = 1 ] && rmdir "$lockfile.d" 2>/dev/null
  MATIA_GATE_LOCK_HELD=0
}
