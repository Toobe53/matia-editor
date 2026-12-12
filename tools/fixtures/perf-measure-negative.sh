#!/usr/bin/env bash
# S-07 性能测量装置（tools/measure-perf.py）的**负控制**：证明"密度不足不许判绿"
# 这条硬门真的能红，而且红/绿是**双向**的、可逐字节复原的。
#
# 为什么必须有这组负控制：
#   密度下限（D-20：≥1500 字形/页）是 S-07 唯一的硬判据。它最容易出的坏法不是
#   "判错"，而是"永远绿"——比如把分母算错、把退出码吞掉、或者对稀疏语料也报
#   pass。本控制注入一份**同生成器产出的低密度语料**（标题密集、正文极少），
#   要求 measure-perf.py **exit≠0**；复原后**同一命令必须 exit 0**，且复原文件
#   与原文件 sha256 逐字节相同（证明"红"是注入造成的，不是工具本身红）。
#
# 用例：
#   A) 高密度语料（默认 20 页、≥1500 字形/页）→ exit 0，JSON density_ok=true
#   B) 注入低密度语料（<1500 字形/页）      → exit≠0，JSON density_ok=false
#   C) 逐字节复原（sha256 相同）后重跑       → exit 0，JSON density_ok=true
#   D) 缺 --corpus / --matia / 语料不存在 / matia 路径不存在 → 必须 exit≠0（用法错误）
#
# 全部操作在 mktemp 临时目录里做；**不碰** `out/perf-corpus/` 里的真实生成物
# （脚本末尾还会断言：若真实语料存在，它的 sha256 前后不变）。
#
# 用法：
#     bash tools/fixtures/perf-measure-negative.sh
#     MATIA_CLI=/path/to/matia-cli bash tools/fixtures/perf-measure-negative.sh
#
# 退出码：0 = 负控制全部符合预期（工具可信）；1 = 有反例不符合（工具坏了）；
#         2 = 前置条件缺失（缺 CLI / 缺字体 / 缺 python3）。
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"; cd "$ROOT"
TOOL="tools/measure-perf.py"
GEN="bench/perf-corpus/gen.py"
MATIA="${MATIA_CLI:-$ROOT/target/debug/matia-cli}"
FONT="$ROOT/assets/fonts/SourceHanSerifSC-Regular.otf"
REAL_CORPUS="$ROOT/out/perf-corpus/lesson-20p.txt"
TMP="$(mktemp -d -t matia-perf-neg)"
trap 'rm -rf "$TMP"' EXIT

fail() { echo "❌ 负控制失败：$1"; exit 1; }
ok()   { echo "  ✅ $1"; }

echo "== 0) 前置检查 =="
[ -f "$TOOL" ] || { echo "❌ 找不到 $TOOL" >&2; exit 2; }
[ -f "$GEN" ] || { echo "❌ 找不到 $GEN" >&2; exit 2; }
[ -f "$FONT" ] || { echo "❌ 缺字体 ${FONT}（跑 bash scripts/bootstrap.sh）" >&2; exit 2; }
command -v python3 >/dev/null 2>&1 || { echo "❌ 缺 python3" >&2; exit 2; }
if [ ! -x "$MATIA" ]; then
  echo "❌ 找不到可执行的 matia-cli：$MATIA" >&2
  echo "   先构建：cargo build -q -p matia-cli   或设 MATIA_CLI=<路径>" >&2
  exit 2
fi
echo "  CLI=$MATIA"
echo "  工具=$TOOL"

# 真实语料若在，先记 sha（末尾断言"没碰真实数据"）
REAL_SHA_BEFORE=""
if [ -f "$REAL_CORPUS" ]; then
  REAL_SHA_BEFORE="$(shasum -a 256 "$REAL_CORPUS" | awk '{print $1}')"
fi

echo
echo "== 1) 造临时夹具（同生成器、固定种子；全部在临时目录）=="
python3 "$GEN" --out "$TMP/dense" --pages 20 --seed 20261213 2>/dev/null \
  || fail "生成高密度语料失败"
python3 "$GEN" --out "$TMP/sparse" --pages 20 --seed 20261213 --flavor sparse 2>/dev/null \
  || fail "生成低密度语料失败"
DENSE="$TMP/dense/lesson-20p.txt"
SPARSE="$TMP/sparse/lesson-20p-sparse.txt"
WORK="$TMP/work-corpus.txt"
cp "$DENSE" "$WORK"
DENSE_SHA="$(shasum -a 256 "$DENSE" | awk '{print $1}')"
SPARSE_SHA="$(shasum -a 256 "$SPARSE" | awk '{print $1}')"
[ "$DENSE_SHA" != "$SPARSE_SHA" ] || fail "高/低密度语料字节相同（生成器坏了）"
echo "  高密度: ${DENSE}（sha256 ${DENSE_SHA:0:12}…，$(wc -c < "$DENSE" | tr -d ' ') 字节）"
echo "  低密度: ${SPARSE}（sha256 ${SPARSE_SHA:0:12}…，$(wc -c < "$SPARSE" | tr -d ' ') 字节）"
echo "  工作副本: $WORK"

# 跑一次测量（stdout=JSON 文件，stderr=人读日志），回显退出码与关键字段
run_measure() { # run_measure <corpus> <json_out> <log_out> [额外参数...]
  local corpus="$1" json="$2" log="$3"; shift 3
  python3 "$TOOL" --matia "$MATIA" --corpus "$corpus" --font "$FONT" --runs 1 "$@" \
    >"$json" 2>"$log"
  return $?
}

json_field() { # json_field <json> <python 表达式，d 为对象>
  python3 - "$1" "$2" <<'PY'
import json, sys
d = json.load(open(sys.argv[1], encoding="utf-8"))
print(eval(sys.argv[2], {"d": d}))
PY
}

echo
echo "== A) 高密度语料 → 必须 exit 0（绿） =="
run_measure "$WORK" "$TMP/a.json" "$TMP/a.log"; RC_A=$?
sed 's/^/     /' "$TMP/a.log"
[ "$RC_A" -eq 0 ] || fail "用例 A：期望 exit 0，实际 ${RC_A}（见上）"
GPP_A="$(json_field "$TMP/a.json" 'd["glyphs_per_page"]')"
DENSITY_OK_A="$(json_field "$TMP/a.json" 'd["density_ok"]')"
[ "$DENSITY_OK_A" = "True" ] || fail "用例 A：density_ok 不是 true"
python3 - "$GPP_A" <<'PY' || fail "用例 A：密度低于 D-20 下限 1500（${GPP_A}）"
import sys
v = float(sys.argv[1])
assert v >= 1500, v
print("     glyphs/page=%.1f ≥ 1500 ✅" % v)
PY
ok "用例 A：exit=0，density_ok=true，glyphs/page=${GPP_A}"

echo
echo "== B) 注入低密度语料（<1500 字形/页）→ 必须 exit≠0（红） =="
cp "$SPARSE" "$WORK"   # 注入（覆盖工作副本；原文件在 $DENSE 有独立备份）
[ "$(shasum -a 256 "$WORK" | awk '{print $1}')" = "$SPARSE_SHA" ] \
  || fail "用例 B：注入没生效（工作副本 sha ≠ 低密度语料 sha）"
run_measure "$WORK" "$TMP/b.json" "$TMP/b.log"; RC_B=$?
sed 's/^/     /' "$TMP/b.log"
[ "$RC_B" -ne 0 ] || fail "用例 B：低密度语料竟然 exit 0（密度硬门没起作用！）"
[ "$RC_B" -eq 1 ] || fail "用例 B：期望 exit 1（红），实际 ${RC_B}（其它失败要单独查）"
DENSITY_OK_B="$(json_field "$TMP/b.json" 'd["density_ok"]')"
GPP_B="$(json_field "$TMP/b.json" 'd["glyphs_per_page"]')"
[ "$DENSITY_OK_B" = "False" ] || fail "用例 B：density_ok 不是 false"
python3 - "$GPP_B" <<'PY' || fail "用例 B：低密度语料的密度没有 <1500（${GPP_B}）"
import sys
v = float(sys.argv[1])
assert v < 1500, v
print("     glyphs/page=%.1f < 1500 → 必须红 ✅" % v)
PY
ok "用例 B：exit=${RC_B}，density_ok=false，glyphs/page=${GPP_B}"

echo
echo "== C) 逐字节复原 → 同一命令必须 exit 0（绿），且 sha256 与注入前相同 =="
cp "$DENSE" "$WORK"   # 复原
SHA_AFTER="$(shasum -a 256 "$WORK" | awk '{print $1}')"
[ "$SHA_AFTER" = "$DENSE_SHA" ] \
  || fail "用例 C：复原不是逐字节相同（原 $DENSE_SHA / 现 ${SHA_AFTER}）"
run_measure "$WORK" "$TMP/c.json" "$TMP/c.log"; RC_C=$?
sed 's/^/     /' "$TMP/c.log"
[ "$RC_C" -eq 0 ] || fail "用例 C：复原后期望 exit 0，实际 ${RC_C}（说明 B 的红不是注入造成的）"
DENSITY_OK_C="$(json_field "$TMP/c.json" 'd["density_ok"]')"
[ "$DENSITY_OK_C" = "True" ] || fail "用例 C：density_ok 不是 true"
ok "用例 C：exit=0，density_ok=true，sha256 复原一致"

echo
echo "== D) 坏参数/缺文件 → 必须 exit≠0（用法错误，不静默跑） =="
bad_case() { # bad_case <说明> <期望 exit> <命令...>
  local desc="$1" want="$2"; shift 2
  local out rc
  out="$("$@" 2>&1)"; rc=$?
  [ "$rc" -ne 0 ] || fail "用例 D(${desc})：期望 exit≠0，实际 0（输出：${out:-<空>}）"
  [ -z "$want" ] || [ "$rc" = "$want" ] || fail "用例 D(${desc})：期望 exit ${want}，实际 $rc"
  printf '     %-34s exit=%s（期望≠0）✅\n' "$desc" "$rc"
}
bad_case "缺 --corpus"         "2" python3 "$TOOL" --matia "$MATIA" --font "$FONT"
bad_case "缺 --matia"          "2" python3 "$TOOL" --corpus "$WORK" --font "$FONT"
bad_case "--corpus 不存在"     "2" python3 "$TOOL" --matia "$MATIA" --corpus "$TMP/nope.txt" --font "$FONT"
: > "$TMP/empty.txt"
bad_case "--corpus 是空文件"   "2" python3 "$TOOL" --matia "$MATIA" --corpus "$TMP/empty.txt" --font "$FONT"
bad_case "--matia 路径不存在"  "2" python3 "$TOOL" --matia "$TMP/no-such-cli" --corpus "$WORK" --font "$FONT"
bad_case "--runs 0"            "2" python3 "$TOOL" --matia "$MATIA" --corpus "$WORK" --font "$FONT" --runs 0
ok "用例 D：6 组坏输入全部 exit≠0（用法错误 exit 2，不吞）"

echo
echo "== E) 真实数据未被触碰（若 out/perf-corpus 存在） =="
if [ -n "$REAL_SHA_BEFORE" ]; then
  REAL_SHA_AFTER="$(shasum -a 256 "$REAL_CORPUS" | awk '{print $1}')"
  [ "$REAL_SHA_BEFORE" = "$REAL_SHA_AFTER" ] \
    || fail "真实语料被改了：${REAL_CORPUS}（负控制必须只碰临时目录）"
  ok "out/perf-corpus/lesson-20p.txt sha256 前后一致（${REAL_SHA_BEFORE:0:12}…）"
else
  echo "  SKIP：out/perf-corpus/lesson-20p.txt 不存在（未先跑 gen.py）——本控制全程用临时目录"
fi

echo
echo "✅ 性能测量负控制通过：高密度绿 / 注入低密度必红（exit 1）/ 逐字节复原必绿 / 坏参数必红"
echo "   关键数字：glyphs/page 高密度=${GPP_A}（≥1500） 低密度=${GPP_B}（<1500）"
