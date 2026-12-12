#!/usr/bin/env bash
# 门禁互斥锁：负控制夹具注入探针期间独占，避免并行者的 check-code-rules 假红。
# 实测事故：J2 首次跑 make gates 时撞上别人夹具留下的 __r8_probe.rs，报假红。
# 用法：在夹具里 `. scripts/gate-lock.sh && matia_gate_lock`（结束时调 matia_gate_unlock）。
#
# ## 为什么锁目录里要写 PID（2026-12-13 修）
#
# 夹具 source 完本文件后往往**又设自己的 EXIT trap**（`trap cleanup EXIT`），
# 把本文件的释放 trap 覆盖掉 → 锁目录留在盘上，谁也没释放。
# 实测（te1/te3 两个 worker 并发 `worker.sh gate`）：每道夹具都漏一把锁，
# 后面每道都等满 60s 后"强行继续"，一份 `make gates` 从 ~60s 膨胀到 572s，
# 而日志里只看到"等门禁锁超过 60s"，看不出根因。
#
# 修法不依赖 trap 一定执行：锁目录里写持有者 PID；等待者发现 PID 已死
#（`kill -0` 失败）就把这把**陈旧锁**清掉重抢。活着的持有者仍然互斥。
matia_gate_lock() {
  local lockfile="${MATIA_GATE_LOCK:-${TMPDIR:-/tmp}/matia-gate.lock}"
  local dir="$lockfile.d"
  local tries=0
  while ! mkdir "$dir" 2>/dev/null; do
    local pid=""
    [ -r "$dir/pid" ] && pid="$(cat "$dir/pid" 2>/dev/null || true)"
    if [ -n "$pid" ]; then
      if ! kill -0 "$pid" 2>/dev/null; then
        # 持有者进程已死 → 陈旧锁（多半是它自己的 trap 被覆盖）。清掉重抢。
        rm -f "$dir/pid" 2>/dev/null
        rmdir "$dir" 2>/dev/null
        continue
      fi
    elif [ "$tries" -gt 100 ]; then
      # 没有 pid 文件：旧版本留下的锁，或 mkdir 与写 pid 之间的微秒窗口。
      # 等满 10s 仍无主就按陈旧锁处理（活着的持有者会在 mkdir 后立刻写 pid）。
      rmdir "$dir" 2>/dev/null
      continue
    fi
    tries=$((tries + 1))
    if [ "$tries" -gt 600 ]; then
      echo "⚠ 等门禁锁超过 60s，强行继续（锁文件：${dir}，持有者 pid=${pid:-未知}）" >&2
      return 0
    fi
    sleep 0.1
  done
  printf '%s\n' "$$" >"$dir/pid" 2>/dev/null || true
  export MATIA_GATE_LOCK_HELD=1
  trap 'matia_gate_unlock' EXIT INT TERM
}

matia_gate_unlock() {
  local dir="${MATIA_GATE_LOCK:-${TMPDIR:-/tmp}/matia-gate.lock}.d"
  if [ "${MATIA_GATE_LOCK_HELD:-0}" = 1 ]; then
    rm -f "$dir/pid" 2>/dev/null
    rmdir "$dir" 2>/dev/null
  fi
  MATIA_GATE_LOCK_HELD=0
}
