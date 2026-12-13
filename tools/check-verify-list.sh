#!/usr/bin/env bash
# G5：必须验证清单门（ADR-0013）
# 规则：docs/verify/*.verify.md 里列出的每个测试名，必须在 cargo test --list 里存在。
#       清单条目只能增不能删（删条需 ADR）。
#
# ── 缓存（R-52②，2026-12-14）────────────────────────────────────────────
# 本门唯一昂贵的一步是枚举测试名：
#     cargo test --workspace --all-features -- --list
# （每个 test binary 都要构建；实测冷 target 上整条命令 ~124s，加上门的解析循环即 ~173s 的来源）。
# 判据本身（清单条目 → 必须存在测试名、known-missing 台账）**每次都重新算**，缓存只复用那一步
# 输出的「测试名集合」；所以 warm 命中与不加缓存时的判定逐条相同，语义不变。
#
# 缓存位置（默认，路径写死在这里）：
#   ${CARGO_TARGET_DIR:-<repo>/target}/.cache/g5-verify-list/
#   - CARGO_TARGET_DIR 为相对路径时按仓库根解析（脚本先 cd 到仓库根；cargo 也按 cwd 解析）。
#   - MATIA_G5_CACHE_DIR 可覆盖（负控制夹具用它把缓存放进 mktemp，不碰真实缓存）。
# 每一项两个文件：
#   <key>.list  排序去重的测试名清单（即旧版 `cargo test --list | grep -oE 'test_...' | sort -u`）
#   <key>.meta  键、清单 sha256、行数、生成时间（有效标记；先写 list 后写 meta）
#
# 缓存键（任何一项变化 → 失效重算）：
#   - 本脚本的缓存格式版本（脚本逻辑变了要 bump）
#   - docs/verify/*.verify.md（LIST_DIR）                 ← 条目含义变了必须重算
#   - tools/verify-manifest.lock                          ← 锁定的条目集变了必须重算
#   - Cargo.lock / rust-toolchain.toml / 全部 Cargo.toml / .cargo/config.toml
#                                                         ← 依赖、工具链、特性影响测试集合
#   - crates/*/{src,tests,benches,examples}/**/*.rs 与 crates/*/build.rs 的路径 + 内容 sha256
#                                                         ← **测试名由源码定义**：只 hash docs
#                                                           会在「测试改名/删除」时继续命中旧
#                                                           清单 → 假绿，所以源码必须在键里。
#
# 失效 / 损坏安全：命中前校验 meta 里的 key、清单非空、行数、清单 sha256；任一不符
#（截断 / 写坏 / 并发写 / 缺失）→ 视为未命中并**重新枚举**，绝不拿坏缓存当结论。
# `MATIA_G5_NO_CACHE=1`：完全绕过缓存（不读不写），行为与加缓存前一致。
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

LIST_DIR="${LIST_DIR:-docs/verify}"
VERBOSE="${1:-}"
CACHE_VERSION="g5-verify-list-v1"
CACHE_DIR="${MATIA_G5_CACHE_DIR:-${CARGO_TARGET_DIR:-$ROOT/target}/.cache/g5-verify-list}"
case "$CACHE_DIR" in
  /*) ;;
  *) CACHE_DIR="$ROOT/$CACHE_DIR" ;;  # 相对路径按仓库根解析（cargo 语义也是相对 cwd）
esac
CACHE_MAX_ENTRIES=8   # 保留最近 N 个键的条目（doc 改动会产生新键，旧的剪掉防无限增长）

[ -d "$LIST_DIR" ] || { echo "FAIL: 找不到清单目录 $LIST_DIR"; exit 1; }

LISTED_FILE="$(mktemp)"
AVAIL="$(mktemp)"
KEY_FILES="$(mktemp)"
SCRATCH="$(mktemp)"
cleanup() { rm -f "$LISTED_FILE" "$AVAIL" "$KEY_FILES" "$SCRATCH"; }
trap cleanup EXIT

# ── 清单解析（每次现算；与旧版逐字相同）──────────────────────────────────
cat "$LIST_DIR"/*.verify.md 2>/dev/null \
  | grep -oE '[（(]test_[a-z0-9_]+[）)]' \
  | tr -d '()（）' \
  | sort -u > "$LISTED_FILE"

if [ ! -s "$LISTED_FILE" ]; then
  echo "FAIL: 清单里没有解析到任何测试名（文件格式应为 \`- [ ] 说明（test_xxx）\`）"
  exit 1
fi

# ── 哈希工具（shasum 在 macOS，sha256sum 在 Linux；两者都没有就退回无缓存）──
SHA_TOOL=""
if command -v shasum >/dev/null 2>&1; then
  SHA_TOOL=shasum
elif command -v sha256sum >/dev/null 2>&1; then
  SHA_TOOL=sha256sum
fi
hash_files() { if [ "$SHA_TOOL" = shasum ]; then shasum -a 256 "$@"; else sha256sum "$@"; fi; }
hash_stdin() { if [ "$SHA_TOOL" = shasum ]; then shasum -a 256; else sha256sum; fi; }
sha256_file() { hash_files "$1" | awk '{print $1}'; }

now_ms() {
  if command -v python3 >/dev/null 2>&1; then
    python3 -c 'import time; print(int(time.time() * 1000))' 2>/dev/null && return 0
  fi
  echo $(( $(date +%s) * 1000 ))
}

# ── 缓存键：对「能决定测试名集合」的输入做稳定序列化后 sha256 ─────────────
compute_cache_key() {
  local f existing=() missing=()
  {
    # 清单文档（LIST_DIR 可能是绝对路径，进键即“同内容不同路径 = 不同键”，安全侧）
    find "$LIST_DIR" -maxdepth 1 -type f -name '*.verify.md' -print 2>/dev/null
    # 锁 + 构建输入
    printf '%s\n' tools/verify-manifest.lock Cargo.lock rust-toolchain.toml Cargo.toml .cargo/config.toml
    find crates -maxdepth 2 -type f -name 'Cargo.toml' -print 2>/dev/null
    find crates -maxdepth 2 -type f -name 'build.rs' -print 2>/dev/null
    # 所有可能定义测试名的源码（src 里的 #[test]、tests/、benches/、examples/）
    find crates -type f \( -path '*/src/*' -o -path '*/tests/*' -o -path '*/benches/*' -o -path '*/examples/*' \) -name '*.rs' -print 2>/dev/null
  } | LC_ALL=C sort -u > "$KEY_FILES"

  while IFS= read -r f; do
    [ -n "$f" ] || continue
    if [ -f "$f" ]; then existing+=("$f"); else missing+=("$f"); fi
  done < "$KEY_FILES"

  {
    printf 'format\t%s\n' "$CACHE_VERSION"
    printf 'cargo-cmd\t%s\n' 'cargo test --workspace --all-features -- --list'
    printf 'list-dir\t%s\n' "$LIST_DIR"
    printf 'file-counts\texisting=%s\tmissing=%s\n' "${#existing[@]}" "${#missing[@]}"
    if [ "${#missing[@]}" -gt 0 ]; then printf 'missing\t%s\n' "${missing[@]}"; fi
    if [ "${#existing[@]}" -gt 0 ]; then hash_files "${existing[@]}"; fi
  } > "$SCRATCH"
  hash_stdin < "$SCRATCH" | awk '{print $1}'
}

# ── 缓存读取（严格校验；任何异常都返回“未命中”，由调用方重算）────────────
CACHED_LIST=""
CACHE_MISS_REASON=""
try_load_cached() {
  local list="$CACHE_DIR/$KEY.list" meta="$CACHE_DIR/$KEY.meta"
  local m_key m_sha m_lines got_lines got_sha
  if [ ! -f "$meta" ]; then
    CACHE_MISS_REASON="冷跑：该键没有缓存项"
    return 1
  fi
  if [ ! -s "$list" ]; then
    CACHE_MISS_REASON="缓存损坏：清单缺失或为空"
    return 1
  fi
  m_key="$(sed -n 's/^key=//p' "$meta" 2>/dev/null | head -1)"
  m_sha="$(sed -n 's/^list_sha256=//p' "$meta" 2>/dev/null | head -1)"
  m_lines="$(sed -n 's/^list_lines=//p' "$meta" 2>/dev/null | head -1)"
  if [ -z "$m_key" ] || [ -z "$m_sha" ] || [ -z "$m_lines" ]; then
    CACHE_MISS_REASON="缓存损坏：meta 字段缺失或被截断"
    return 1
  fi
  if [ "$m_key" != "$KEY" ]; then
    CACHE_MISS_REASON="缓存损坏：meta 键不符（或并发写）"
    return 1
  fi
  got_lines="$(wc -l < "$list" | tr -d ' ')"
  if [ "$got_lines" != "$m_lines" ]; then
    CACHE_MISS_REASON="缓存损坏：清单行数不符（${got_lines}≠${m_lines}）"
    return 1
  fi
  got_sha="$(sha256_file "$list")"
  if [ "$got_sha" != "$m_sha" ]; then
    CACHE_MISS_REASON="缓存损坏：清单 sha256 不符"
    return 1
  fi
  CACHED_LIST="$list"
  return 0
}

prune_cache() {
  local m
  [ -d "$CACHE_DIR" ] || return 0
  find "$CACHE_DIR" -maxdepth 1 -type f -name '.tmp.*' -mmin +60 -delete 2>/dev/null || true
  ls -1t "$CACHE_DIR"/*.meta 2>/dev/null | tail -n +$((CACHE_MAX_ENTRIES + 1)) | while IFS= read -r m; do
    rm -f "$m" "${m%.meta}.list" 2>/dev/null
  done
}

write_cache() {  # $1 = 本次枚举出的清单
  local list_tmp="$CACHE_DIR/.tmp.$$.list" meta_tmp="$CACHE_DIR/.tmp.$$.meta" sha lines
  mkdir -p "$CACHE_DIR" 2>/dev/null || {
    echo "  ⚠ 缓存目录不可写（${CACHE_DIR}）→ 本门保持每次重算"
    return 0
  }
  sha="$(sha256_file "$1")" || { rm -f "$list_tmp"; return 0; }
  lines="$(wc -l < "$1" | tr -d ' ')"
  cp "$1" "$list_tmp" 2>/dev/null || { rm -f "$list_tmp"; return 0; }
  {
    printf 'format=%s\n' "$CACHE_VERSION"
    printf 'key=%s\n' "$KEY"
    printf 'list_sha256=%s\n' "$sha"
    printf 'list_lines=%s\n' "$lines"
    printf 'cargo_cmd=%s\n' 'cargo test --workspace --all-features -- --list'
    printf 'generated=%s\n' "$(date -u '+%Y-%m-%dT%H:%M:%SZ' 2>/dev/null || echo unknown)"
  } > "$meta_tmp"
  # 先清单后 meta：meta 是有效标记，中断最多留下无 meta 的孤儿清单（下次因无 meta 失效）
  if mv -f "$list_tmp" "$CACHE_DIR/$KEY.list" 2>/dev/null \
     && mv -f "$meta_tmp" "$CACHE_DIR/$KEY.meta" 2>/dev/null; then
    prune_cache
  else
    rm -f "$list_tmp" "$meta_tmp" 2>/dev/null
  fi
}

enumerate_tests() {  # $1 = 输出文件；命令与旧版逐字相同（含 2>/dev/null 与 pipefail 语义）
  if ! cargo test --workspace --all-features -- --list 2>/dev/null \
       | grep -oE 'test_[a-z0-9_]+' | sort -u > "$1"; then
    echo "FAIL: 无法枚举测试（cargo test --list 失败）"
    exit 1
  fi
}

# ── 枚举测试名：缓存命中则复用，否则重跑 cargo（坏缓存一律回退重算）──────────
CACHE_HIT=0
if [ "${MATIA_G5_NO_CACHE:-0}" = "1" ]; then
  echo "ℹ G5 缓存：已禁用（MATIA_G5_NO_CACHE=1）→ 重新枚举测试名"
elif [ -z "$SHA_TOOL" ]; then
  echo "⚠ G5 缓存：找不到 shasum/sha256sum，无法校验缓存 → 重新枚举测试名"
else
  KEY="$(compute_cache_key)"
  if try_load_cached; then
    if cp "$CACHED_LIST" "$AVAIL" 2>/dev/null; then
      CACHE_HIT=1
    else
      CACHE_MISS_REASON="缓存损坏：清单读取失败（或并发清理）"
    fi
  fi
fi

if [ "$CACHE_HIT" = "1" ]; then
  echo "ℹ G5 缓存：命中（key=${KEY:0:16}…，复用 $(wc -l < "$AVAIL" | tr -d ' ') 个测试名；跳过 cargo test --list）"
else
  if [ "${MATIA_G5_NO_CACHE:-0}" != "1" ] && [ -n "$SHA_TOOL" ]; then
    echo "ℹ G5 缓存：未命中（${CACHE_MISS_REASON}）→ 重新枚举测试名"
  fi
  T_START="$(now_ms)"
  enumerate_tests "$AVAIL"
  T_END="$(now_ms)"
  if [ "${MATIA_G5_NO_CACHE:-0}" != "1" ] && [ -n "$SHA_TOOL" ]; then
    write_cache "$AVAIL"
    echo "ℹ G5 缓存：已写入 ${CACHE_DIR}（key=${KEY:0:16}…，$(wc -l < "$AVAIL" | tr -d ' ') 个测试名，枚举 $((T_END - T_START))ms）"
  fi
fi

# ── 判据（与旧版相同：清单条目 → 必须存在测试名；known-missing 台账豁免）────
MISSING=0
KNOWN=0
if [ "$VERBOSE" = "--verbose" ]; then
  # 旧行为逐条打印（调试用；不参与 warm 性能目标）
  while IFS= read -r t; do
    if ! grep -qx "$t" "$AVAIL"; then
      if [ -f tools/known-missing.txt ] && awk -F'\t' -v n="$t" '$1==n{f=1} END{exit !f}' tools/known-missing.txt; then
        echo "  ℹ 已知未实现（台账）：$t"
        KNOWN=$((KNOWN+1))
        continue
      fi
      echo "  ❌ 清单条目缺少对应测试：$t"
      MISSING=$((MISSING+1))
    else
      echo "  ✅ $t"
    fi
  done < "$LISTED_FILE"
else
  # 一次 grep 求出「清单 - 已实现」（避免 454 次进程），输出顺序仍是清单顺序，
  # 与旧版逐条循环的输出等价。grep 的返回码：0=有缺失行、1=无缺失行、其余=出错
  #（出错时 SCRATCH 会是空的——若把它当成「全部存在」就是假绿，所以必须显式失败）。
  grep -Fvx -f "$AVAIL" "$LISTED_FILE" > "$SCRATCH" 2>/dev/null
  GREP_RC=$?
  case "$GREP_RC" in
    0|1) ;;
    *)
      echo "FAIL: 无法比对清单与已实现测试（grep exit=${GREP_RC}）"
      exit 1
      ;;
  esac
  while IFS= read -r t; do
    [ -n "$t" ] || continue
    if [ -f tools/known-missing.txt ] && awk -F'\t' -v n="$t" '$1==n{f=1} END{exit !f}' tools/known-missing.txt; then
      echo "  ℹ 已知未实现（台账）：$t"
      KNOWN=$((KNOWN+1))
    else
      echo "  ❌ 清单条目缺少对应测试：$t"
      MISSING=$((MISSING+1))
    fi
  done < "$SCRATCH"
fi

TOTAL=$(wc -l < "$LISTED_FILE" | tr -d ' ')
AVAIL_N=$(wc -l < "$AVAIL" | tr -d ' ')
echo "清单条目 $TOTAL 条，已实现测试 $AVAIL_N 个，缺失 $MISSING 条（另有 ${KNOWN} 条在已知未实现台账）"
if [ "$MISSING" -gt 0 ]; then
  echo "G5 未通过：清单里有 $MISSING 条没有对应测试"
  exit 1
fi
echo "G5 通过"
