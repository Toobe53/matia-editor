#!/usr/bin/env bash
# TD-15 负控制：**孤寡行阈值改成 0，同一输入的分页必须不同**。
#
# ## 为什么要这个脚本
#
# `widow_orphan.rs` 的全称断言（"任何被切开的块都不许只剩 1 行"）在 2/2 下一直绿，
# 但绿证明不了规则被触发过：lead 用 4 段 × 16 行走负控制，阈值改 0 重编译后 PDF
# **字节完全相同**——断点恰好都落在 at≥2，"规则未触发"与"规则失效"分不开。
#
# 阈值是编译期 const，测试里换不了，只能改源码重编译。所以负控制必须在两套源码上跑：
#
#   0) 自证：唯一一处 `const WIDOW_LINES/ORPHAN_LINES` 被找到且当前是 2，并记下指纹；
#   1) 建快照：把当前工作树拷进 mktemp（只拷 Cargo.toml/Cargo.lock/.cargo/crates + 字体）；
#   2) 基线（2/2）：三条夹具全绿，实测片段都是「规则生效」的形状；
#   3) 端到端基线：把 A4 夹具喂给 `matia typeset`，取 PDF 的 sha256；
#   4) 快照里翻 const → 0 → **重编译** → 同一夹具：三条实测片段必须变化，
#      寡行段必须退化成一页一行 `observed=[(0, 1), …]`，PDF 字节必须不同；
#   5) 还原快照 → 指纹必须逐字节复原 → 重编译 → 实测片段与 PDF 都回到基线；
#   6) 零污染核对：仓库里那份 const 文件的 sha256 必须一个字都没变。
#
# ## 为什么在「快照目录」里跑，而不是直接改仓库
#
# 这个仓库是多 agent 并行开发的。第一版脚本直接 `sed` 仓库里的 const，结果并行 agent
# 恰好在那一刻 `git add`，**把临时的 `= 0` 扫进了 index**——负控制差点污染别人的提交。
# 现在脚本只改 mktemp 里的快照副本，第 6 步把"零污染"变成可断言的 sha256 事实。
#
# 用法：bash tools/fixtures/widow-negative.sh
#       CARGO_TARGET_DIR=… 会被忽略（快照必须自带 target，见下面 export）
set -uo pipefail
# 注入探针期间必须持有门禁锁，否则并行者的 check-code-rules 会假红
. "$(cd "$(dirname "$0")/../.." && pwd)/scripts/gate-lock.sh" && matia_gate_lock
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"; cd "$ROOT"

TMP="$(mktemp -d)"
SNAP="$TMP/tree"
export CARGO_TARGET_DIR="$TMP/target"   # 快照自带 target，绝不碰仓库的 target/
TEST_NAME=widow_orphan_trigger
FONT_REL=assets/fonts/SourceHanSerifSC-Regular.otf
OUT_A="$TMP/fixture-2.txt"
OUT_B="$TMP/fixture-0.txt"
OUT_C="$TMP/fixture-restored.txt"

trap 'rm -rf "$TMP"' EXIT INT TERM
fail() { echo "❌ TD-15 负控制失败：$1"; exit 1; }
sha() { shasum -a 256 "$1" | awk '{print $1}'; }
# 只取夹具打印的实测行（sort 让对比不受测试执行顺序影响）
cases() { grep -h '^WIDOWFIX case=' "$1" | sort; }
const_of() { grep -rl 'const WIDOW_LINES' "$1" 2>/dev/null | sort; }

echo "== 0) 自证：定位孤寡行 const（仓库里必须恰好一处，且当前是 2）=="
REPO_CONSTS="$(const_of crates/matia-core/src)"
N="$(printf '%s\n' "$REPO_CONSTS" | grep -c . || true)"
[ "${N:-0}" -eq 1 ] || fail "应当恰好一处定义 WIDOW_LINES，实际 ${N:-0} 处：${REPO_CONSTS:-无}"
REPO_CONST="$REPO_CONSTS"
REPO_SHA0="$(sha "$REPO_CONST")"
[ "$(grep -c 'const WIDOW_LINES: usize = 2;' "$REPO_CONST")" = 1 ] \
  || fail "$REPO_CONST 里 WIDOW_LINES 不是 2（先在干净的树上还原）"
[ "$(grep -c 'const ORPHAN_LINES: usize = 2;' "$REPO_CONST")" = 1 ] \
  || fail "$REPO_CONST 里 ORPHAN_LINES 不是 2（先在干净的树上还原）"
echo "  ✅ $REPO_CONST  sha256=${REPO_SHA0:0:16}…"

echo "== 1) 建快照（当前工作树的一份拷贝）=="
mkdir -p "$SNAP/assets/fonts"
rsync -a Cargo.toml Cargo.lock rust-toolchain.toml "$SNAP/" || fail "rsync 根文件失败"
rsync -a .cargo "$SNAP/" || fail "rsync .cargo 失败"
rsync -a crates "$SNAP/" || fail "rsync crates 失败"
cp "$FONT_REL" "$SNAP/$FONT_REL" || fail "拷贝字体失败"
cd "$SNAP"
CONST_FILE="$(const_of crates/matia-core/src)"
[ "$CONST_FILE" = "$REPO_CONST" ] || fail "快照里的 const 文件路径不同：${CONST_FILE:-无}"
[ "$(sha "$CONST_FILE")" = "$REPO_SHA0" ] || fail "快照里的 const 文件与仓库不一致"
cp "$CONST_FILE" "$TMP/const.bak"
echo "  ✅ 快照 const 文件与仓库同一份（sha256=${REPO_SHA0:0:16}…）"

echo "== 2) 基线（WIDOW/ORPHAN = 2）：三条夹具必须全绿且形状正确 =="
cargo test -q -p matia-core --test "$TEST_NAME" -- --nocapture --test-threads=1 >"$OUT_A" 2>&1 \
  || { tail -40 "$OUT_A"; fail "2/2 基线就不绿"; }
grep -q '^test result: ok. 3 passed' "$OUT_A" || { tail -30 "$OUT_A"; fail "2/2 基线不是 3 passed"; }
cases "$OUT_A" | sed 's/^/    /'
grep -q '^WIDOWFIX case=orphan.*observed=\[(1, [0-9]*)\]' "$OUT_A" \
  || fail "2/2 下寡行段没有被整块下推（夹具或规则有问题）"
grep -q '^WIDOWFIX case=allow.*observed=\[(0, 2), (1, [0-9]*)\]' "$OUT_A" \
  || fail "2/2 下 at=2 的对照没有切成 2+N（对照失效）"
grep -q '^WIDOWFIX case=widow.*observed=\[(0, [0-9]*), (1, 2)\]' "$OUT_A" \
  || fail "2/2 下孤行段没有被回移一行（对照失效）"

echo "== 3) 端到端基线：A4 夹具 + matia typeset =="
cargo build -q -p matia-cli || fail "matia-cli 编译失败"
CLI="$CARGO_TARGET_DIR/debug/matia-cli"
[ -x "$CLI" ] || fail "找不到 $CLI"
EMIT="$(cargo test -q -p matia-core --test "$TEST_NAME" -- --ignored --nocapture --test-threads=1 2>&1)"
FILLER="$(printf '%s\n' "$EMIT" | sed -n 's/^WIDOWFIX a4_filler=//p')"
TARGET="$(printf '%s\n' "$EMIT" | sed -n 's/^WIDOWFIX a4_target=//p')"
A4_CHARS="$(printf '%s\n' "$EMIT" | sed -n 's/^WIDOWFIX a4_filler_chars=//p')"
[ -n "$FILLER" ] && [ -n "$TARGET" ] || { printf '%s\n' "$EMIT" | tail -20; fail "取不到 A4 夹具参数"; }
echo "  A4 夹具：填充段 ${A4_CHARS} 字 + 目标段（几何上断点在 at=1）"
printf '%s\n\n%s\n' "$FILLER" "$TARGET" > "$TMP/wo_a4.txt"
"$CLI" typeset "$TMP/wo_a4.txt" --font "$SNAP/$FONT_REL" --outdir "$TMP/A" >"$TMP/typeset-A.log" 2>&1 \
  || { cat "$TMP/typeset-A.log"; fail "2/2 下 matia typeset 失败"; }
PDF_A="$TMP/A/wo_a4.pdf"
[ -f "$PDF_A" ] || fail "2/2 下没有产出 $PDF_A"
SHA_A="$(sha "$PDF_A")"
echo "  PDF sha256=${SHA_A:0:16}…  $(wc -c < "$PDF_A" | tr -d ' ') 字节"

echo "== 4) 翻 const → 0 并重编译（真正的负控制）=="
# 两条**显式**替换（不用 `\10` 这种反向引用：BSD sed 会读成第 10 组）。
# 文本形态已被第 0 步的 grep -c 钉住，这里不匹配就等于实现改了，立刻红。
sed -e 's/const WIDOW_LINES: usize = 2;/const WIDOW_LINES: usize = 0;/' \
    -e 's/const ORPHAN_LINES: usize = 2;/const ORPHAN_LINES: usize = 0;/' \
  "$CONST_FILE" > "$TMP/const.0" && cat "$TMP/const.0" > "$CONST_FILE"
[ "$(grep -c 'const WIDOW_LINES: usize = 0;' "$CONST_FILE")" = 1 ] \
  || { sed -n '30,45p' "$CONST_FILE"; fail "sed 没把 WIDOW_LINES 改成 0"; }
[ "$(grep -c 'const ORPHAN_LINES: usize = 0;' "$CONST_FILE")" = 1 ] \
  || fail "sed 没把 ORPHAN_LINES 改成 0"
grep -n 'const \(WIDOW\|ORPHAN\)_LINES' "$CONST_FILE" | sed 's/^/    /'

cargo test -q -p matia-core --test "$TEST_NAME" -- --nocapture --test-threads=1 >"$OUT_B" 2>&1
# 预期：测试**必须红**（阈值 0 = 没有规则），红的位置正是「规则生效」那几条断言
if grep -q '^test result: ok. 3 passed' "$OUT_B"; then
  cases "$OUT_B" | sed 's/^/    /'
  fail "阈值改成 0 后三条夹具仍然全绿——夹具根本没触发规则（这正是 TD-15 的核心问题）"
fi
grep -q '^WIDOWFIX case=orphan' "$OUT_B" || { tail -40 "$OUT_B"; fail "0/0 下夹具没有跑起来"; }
cases "$OUT_B" | sed 's/^/    /'
grep -q '^WIDOWFIX case=orphan.*observed=\[(0, 1), (1, [0-9]*)\]' "$OUT_B" \
  || { tail -40 "$OUT_B"; fail "0/0 下寡行没有复现（期望 observed=[(0, 1), …]：页底一句孤零零的字）"; }

echo "  -- 两次实测片段必须不同 --"
cases "$OUT_A" > "$TMP/cases-A.txt"
cases "$OUT_B" > "$TMP/cases-B.txt"
if diff -u "$TMP/cases-A.txt" "$TMP/cases-B.txt" > "$TMP/cases.diff"; then
  fail "阈值 2 → 0 之后分页结果**完全相同**：规则未参与决策（或压根没接线）"
fi
sed 's/^/    /' "$TMP/cases.diff"

cargo build -q -p matia-cli || fail "0/0 下 matia-cli 编译失败"
"$CLI" typeset "$TMP/wo_a4.txt" --font "$SNAP/$FONT_REL" --outdir "$TMP/B" >"$TMP/typeset-B.log" 2>&1 \
  || { cat "$TMP/typeset-B.log"; fail "0/0 下 matia typeset 失败"; }
PDF_B="$TMP/B/wo_a4.pdf"
[ -f "$PDF_B" ] || fail "0/0 下没有产出 $PDF_B"
SHA_B="$(sha "$PDF_B")"
echo "  PDF sha256=${SHA_B:0:16}…  $(wc -c < "$PDF_B" | tr -d ' ') 字节"
[ "$SHA_A" != "$SHA_B" ] || fail "阈值 2 → 0 之后 PDF **字节相同**：正是 TD-15 报的那个失败"

echo "== 5) 还原快照并断言逐字节复原 =="
cp "$TMP/const.bak" "$CONST_FILE"
[ "$(sha "$CONST_FILE")" = "$REPO_SHA0" ] || fail "快照还原失败：sha256 与仓库原件不同"
grep -n 'const \(WIDOW\|ORPHAN\)_LINES' "$CONST_FILE" | sed 's/^/    /'
cargo test -q -p matia-core --test "$TEST_NAME" -- --nocapture --test-threads=1 >"$OUT_C" 2>&1 \
  || { tail -40 "$OUT_C"; fail "还原后三条夹具不绿"; }
cases "$OUT_C" > "$TMP/cases-C.txt"
diff -u "$TMP/cases-A.txt" "$TMP/cases-C.txt" || fail "还原后的实测片段与基线不同（不幂等）"
# 必须**重新链接 CLI 二进制**：`cargo test -p matia-core` 只重建库，不会更新 matia-cli 的
# 可执行文件；沿用旧二进制会把第 4 步（0/0）的 PDF 当成"还原后"的产物——第一版正是这样假红的。
cargo build -q -p matia-cli || fail "还原后 matia-cli 编译失败"
"$CLI" typeset "$TMP/wo_a4.txt" --font "$SNAP/$FONT_REL" --outdir "$TMP/C" >"$TMP/typeset-C.log" 2>&1 \
  || { cat "$TMP/typeset-C.log"; fail "还原后 matia typeset 失败"; }
SHA_C="$(sha "$TMP/C/wo_a4.pdf")"
[ "$SHA_C" = "$SHA_A" ] || fail "还原后的 PDF sha256 与基线不同（不幂等）：$SHA_C ≠ $SHA_A"

echo "== 6) 零污染核对：仓库里的 const 文件必须一个字都没动 =="
cd "$ROOT"
REPO_SHA1="$(sha "$REPO_CONST")"
[ "$REPO_SHA1" = "$REPO_SHA0" ] \
  || fail "仓库里的 $REPO_CONST 变了（sha ${REPO_SHA1:0:16}… ≠ ${REPO_SHA0:0:16}…）"
echo "  ✅ $REPO_CONST 未变（sha256=${REPO_SHA1:0:16}…）"

echo
echo "✅ TD-15 负控制通过："
echo "   · 2/2：寡行段整块下推 $(cases "$OUT_A" | grep orphan | sed 's/.*observed=//')"
echo "   · 0/0：寡行段退化成 $(cases "$OUT_B" | grep orphan | sed 's/.*observed=//')   ← 规则确实在决策"
echo "   · 孤行侧 2/2 $(cases "$OUT_A" | grep widow | sed 's/.*observed=//') → 0/0 $(cases "$OUT_B" | grep widow | sed 's/.*observed=//')"
echo "   · PDF：2/2 ${SHA_A:0:16}… ≠ 0/0 ${SHA_B:0:16}…，还原后回到 ${SHA_C:0:16}…"
echo "   · 快照目录是临时拷贝，仓库零污染（第 6 步 sha256 断言）"
