#!/usr/bin/env bash
# 像素差异（两条判据）的负控制：故意造 6 组图，证明这门**能红也能绿**，
# 而且红/绿是由「差的是什么」决定的，不是由一个总量阈值决定的。
#
# 为什么这组负控制是硬要求：
#   旧版只有一条「逐像素 >2 的占比 ≤ 0.1%」判据，PDF 从 Type3 路径填充换成
#   Type0/Identity-H 真字体后（I2，ADR-0017 §6）几何完全一致、只差栅格化路径，
#   却被判红。拆判据的时候最容易犯的错是「把阈值放宽到不报」——那就等于
#   删掉这层门。这 6 组控制把「放宽」和「拆对」区分开：
#
#     用例 B（整体平移 3px）必须红 —— 几何判据抓到；放宽阈值会让它变绿（回归）
#     用例 C（墨色 0→30）   必须绿 —— 不误报栅格化色差；收紧阈值会让它变红（回归）
#     用例 D（中间一行下移 5px）必须红且几何必须 OK —— 视觉判据抓行内错位，
#                                        几何判据看不见它（证明两条判据正交且都有效）
#     用例 E（墨色 0→40）   必须红 —— C 的边界对照，证明 32/255 是条真线
#     用例 F（页边细线位移 2px）必须红且视觉必须 OK —— 几何判据抓「面积很小但位置变了」，
#                                        这是 D 的**镜像**：D 只有视觉看得见，F 只有几何看得见
#
# 用法：bash tools/fixtures/pixel-diff-negative.sh     # 通过 exit 0，失败 exit 1
set -uo pipefail
# 注入探针期间必须持有门禁锁，否则并行者的 check-code-rules 会假红
. "$(cd "$(dirname "$0")/../.." && pwd)/scripts/gate-lock.sh" && matia_gate_lock
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"; cd "$ROOT"
TOOL="tools/pixel-diff.py"
TMP="$(mktemp -d -t matia-pixdiff)"
trap 'rm -rf "$TMP"' EXIT

fail() { echo "❌ 负控制失败：$1"; exit 1; }

echo "== 0) 造夹具（纯 Python 写 PGM，零第三方依赖：与 pixel-diff.py 同口径）=="
python3 - "$TMP" <<'PY' || fail "夹具生成失败"
import os, sys

root = sys.argv[1]
# 尺寸是算过的：420x540 = 23 万像素，6 组负控制跑完 ~15s（19 taps 的纯 Python 卷积）。
# 再小会让用例 D 的位移面积接近 0.05% 门限，负控制本身就变得不稳。
W, H = 420, 540
INK, AA_L, AA_R, AA_TB = 0, 110, 190, 60   # 核心墨色 + 抗锯齿灰阶（模拟亚像素边缘）
MARGIN_X, MARGIN_Y, PITCH, GLYPH_H, BLOCK, GAP = 40, 40, 48, 20, 16, 7


def line_width(i):
    """第 i 行的长度。第 0 行最长——这样包围盒的右端点由第 0 行决定，
    挪动中间任意一行都不会改变包围盒（用例 D 的前提）。"""
    return 340 if i == 0 else 170 + (i * 41 % 130)


def render(nlines=10, move=None, move_dy=0):
    buf = bytearray(b"\xff" * (W * H))
    for i in range(nlines):
        y = MARGIN_Y + i * PITCH + (move_dy if move == i else 0)
        x = MARGIN_X
        while x + BLOCK <= MARGIN_X + line_width(i):
            for yy in range(y, y + GLYPH_H):
                v = AA_TB if (yy == y or yy == y + GLYPH_H - 1) else INK
                base = yy * W
                for xx in range(x, x + BLOCK):
                    buf[base + xx] = AA_L if xx == x else (AA_R if xx == x + BLOCK - 1 else v)
            x += BLOCK + GAP
    return buf


def shifted(buf, dx, dy):
    """整幅平移，越界补白（页边留了 40px 余量，平移 3px 不会削掉墨迹）。"""
    out = bytearray(b"\xff" * (W * H))
    for y in range(H):
        sy = y - dy
        if not (0 <= sy < H):
            continue
        src, dst = sy * W, y * W
        for x in range(W):
            sx = x - dx
            if 0 <= sx < W:
                out[dst + x] = buf[src + sx]
    return out


def recolored(buf, old, new):
    """墨色替换：只改严格等于 old 的像素（模拟 hinting 让墨核从 0 变成 30）。"""
    return bytearray(new if v == old else v for v in buf)


def write(path, buf):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(b"P5\n%d %d\n255\n" % (W, H))
        f.write(bytes(buf))


def render_rule(rule_x):
    """一页「页边竖细线 + 一小块正文」。细线只有 1px 宽：
    位移 2px 后面积仍然极小，模糊后的对比度也上不去（<32），
    所以**只有几何判据看得见**——用例 F 就是拿它做 D 的镜像对照。"""
    buf = bytearray(b"\xff" * (W * H))
    for y in range(40, 500):
        buf[y * W + rule_x] = 0
    for y in range(60, 80):
        for x in range(150, 300):
            buf[y * W + x] = 0
    return buf


BASE = render(10)
CASES = {
    "A": (BASE, BASE),                                  # 完全相同
    "B": (BASE, shifted(BASE, 3, 3)),                    # 整体平移 3px
    "C": (BASE, recolored(BASE, INK, 30)),               # 墨色 0→30（hinting 色差）
    "D": (BASE, render(10, move=4, move_dy=5)),          # 中间第 4 行下移 5px
    "E": (BASE, recolored(BASE, INK, 40)),               # 墨色 0→40（C 的边界对照）
    "F": (render_rule(20), render_rule(22)),             # 页边细线右移 2px（只有几何看得见）
}

for case, (img_a, img_b) in CASES.items():
    write(os.path.join(root, case, "a", "page-1.pgm"), img_a)
    write(os.path.join(root, case, "b", "page-1.pgm"), img_b)

# 用例 A 再加一页（版面不同、但 a/b 一致）：证明多页配对不会串页
SECOND = render(6)
write(os.path.join(root, "A", "a", "page-2.pgm"), SECOND)
write(os.path.join(root, "A", "b", "page-2.pgm"), SECOND)
print(f"  已生成 {len(CASES)} 组 × 2 张（+ 用例 A 第 2 页）= {len(CASES) * 2 + 2} 张 PGM")
PY

echo
echo "== 1) 用例间自证：A/C 绿；B/D/E/F 红，且 D 归视觉、F 归几何 =="
run_case() {   # run_case <名> <期望 exit> <必须出现的标记>... ；"!标记" = 必须不出现
  local name="$1" want_rc="$2"; shift 2
  local out rc
  out="$(python3 "$TOOL" "$TMP/$name/a" "$TMP/$name/b" 2>&1)"; rc=$?
  printf '%s\n' "$out" | sed 's/^/     /'
  [ "$rc" = "$want_rc" ] || fail "用例 ${name}：期望 exit ${want_rc}，实际 $rc"
  local m
  for m in "$@"; do
    case "$m" in
      '!'*) printf '%s' "$out" | grep -q -- "${m#!}" && fail "用例 ${name}：不该出现「${m#!}」却出现了" ;;
      *)    printf '%s' "$out" | grep -q -- "$m" || fail "用例 ${name}：输出里没有「${m}」" ;;
    esac
  done
  echo "     → 期望 exit ${want_rc}，实得 $rc ✅"
}

echo "== A) 两张相同的图 → 必须绿（两页，几何 + 视觉都过）=="
run_case A 0 "RESULT: PASS" "geom=OK" "vis=OK" "!geom=FAIL" "!vis=FAIL"

echo "== B) 整体平移 3px → 必须红，且由几何判据抓到 =="
run_case B 1 "RESULT: FAIL" "geom=FAIL"

echo "== C) 墨色 0→30（模拟 hinting 色差）→ 必须绿（关键：不误报）=="
run_case C 0 "RESULT: PASS" "geom=OK" "vis=OK" "!geom=FAIL" "!vis=FAIL"

echo "== D) 中间一行下移 5px → 必须红，且几何必须 OK（视觉判据抓行内错位）=="
run_case D 1 "RESULT: FAIL" "vis=FAIL" "geom=OK"

echo "== E) 墨色 0→40（C 的边界对照）→ 必须红，证明 32/255 有真边界 =="
run_case E 1 "RESULT: FAIL" "vis=FAIL"

echo "== F) 页边细线位移 2px → 必须红，且视觉必须 OK（几何判据抓位置，D 的镜像）=="
run_case F 1 "RESULT: FAIL" "geom=FAIL" "vis=OK"

echo
echo "== 2) 关键对照（B 红 / C 绿 是这一对判据的分辨力，写进日志备查）=="
printf '  %-4s %-28s %-10s %-10s %s\n' 用例 造出来的差异 几何 视觉 结论
for c in A B C D E F; do
  out="$(python3 "$TOOL" "$TMP/$c/a" "$TMP/$c/b" 2>&1)"
  g=$(printf '%s' "$out" | grep -o 'geom=[A-Z]*' | head -1)
  v=$(printf '%s' "$out" | grep -o 'vis=[A-Z]*' | head -1)
  r=$(printf '%s' "$out" | grep -o 'RESULT: [A-Z]*' | head -1)
  case "$c" in
    A) d='完全相同（对照）' ;;
    B) d='整体平移 3px' ;;
    C) d='墨色 0→30（hinting）' ;;
    D) d='中间一行下移 5px' ;;
    E) d='墨色 0→40（边界）' ;;
    F) d='页边细线右移 2px' ;;
  esac
  printf '  %-4s %-28s %-10s %-10s %s\n' "$c" "$d" "$g" "$v" "$r"
done

echo
echo "✅ 像素差异负控制通过（6 组全对：平移红 / 色差绿 / 行内错位红(视觉) / 边界红 / 细线红(几何)）"
