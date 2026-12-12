#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# B1 压力书验收脚本（任务 A-08）
#
# 用法（仓库根目录）：
#   bash bench/b1-stress-book/verify.sh
#   CARGO_TARGET_DIR=target/w5 bash bench/b1-stress-book/verify.sh
#
# 十一项检查，全过才 exit 0：
#   1 容器     book.mta 是 zip，含 manifest.json / content.canonical / content.json / meta/checksums.txt
#   2 校验和   meta/checksums.txt 里的 sha256 与实际条目一致
#   3 读取     cargo run -p matia-cli -- dump-doc 能读出规范化文档
#   4 规模     节点数 ≥ 100
#   5 合规     cargo run -p matia-cli -- verify <dump> --check all 通过
#   6 覆盖     CHECKLIST 每一类边界在正文中出现 ≥ 2 次（36 类，清单来自 dsl.py）
#   7 结构     节点 id 唯一、父下标先行且不越界、恰一个 Document 根、格式版本 3、
#              字段数恒为 5、序列化往返字节一致
#   8 页数     用真实排版引擎（matia typeset + 源汉字体度量）实测正文页数落在基线容差带内
#   9 复现     重新生成 book.mta，与提交版本逐字节相同
#  10 实质     标记名副其实：标点密度 / 空与换行单元格 / 行内块级公式 / 单行页 / 跨页表档位 / 0 悬空引用
#  11 拒绝     matia build 必须按 TD-12 拒绝（MT-1005）且不产出 PDF —— 防 A-10 把特性门改回去

set -uo pipefail

# 页数基线：排版逻辑变更时**显式**重定基线，而不是让「书变薄」静默翻红。
# 参考 CHECKLIST.md 验收结果（实测 74 页正文 + 折算 ≈104 页）。
# 下界 74-4=70 挡住「排版退化把书压薄」，上界 74+8=82 挡住「重复排入把书撑厚」。
B1_BASE_PAGES="${B1_BASE_PAGES:-74}"
B1_MIN_PAGES=$((B1_BASE_PAGES - 4))
B1_MAX_PAGES=$((B1_BASE_PAGES + 8))

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
MTA="$HERE/book.mta"
FONT="$ROOT/assets/fonts/SourceHanSerifSC-Regular.otf"
MATIA_BIN="${MATIA_BIN:-}"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/b1verify.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT

PASS=0
FAIL=0
ok()   { PASS=$((PASS + 1)); printf '  \033[32m✅\033[0m %s\n' "$1"; }
ng()   { FAIL=$((FAIL + 1)); printf '  \033[31m❌\033[0m %s\n' "$1"; }
note() { printf '     %s\n' "$1"; }
hdr()  { printf '\n[%s] %s\n' "$1" "$2"; }

matia() {
  if [ -n "$MATIA_BIN" ]; then
    "$MATIA_BIN" "$@"
  else
    ( cd "$ROOT" && cargo run -q -p matia-cli -- "$@" )
  fi
}

printf 'B1 压力书验收\n'
note "书：$MTA"
note "仓：$ROOT"
note "临时目录：$WORK"

# ---------------------------------------------------------------- 1 容器
hdr 1 "容器与条目"
if [ ! -f "$MTA" ]; then
  ng "找不到 ${MTA}（先跑 python3 bench/b1-stress-book/build_book.py）"
  printf '\n结论：失败（缺少产物）\n'
  exit 1
fi
ZIP_REPORT="$(python3 - "$MTA" <<'PY'
import sys, zipfile
path = sys.argv[1]
need = ["manifest.json", "content.canonical", "content.json", "meta/checksums.txt"]
with zipfile.ZipFile(path) as zf:
    infos = zf.infolist()
    names = [i.filename for i in infos]
    bad = [i.filename for i in infos if i.compress_type != zipfile.ZIP_STORED]
    print("NAMES=" + ",".join(names))
    print("MISSING=" + ",".join(n for n in need if n not in names))
    print("COMPRESSED=" + ",".join(bad))
PY
)"
NAMES="$(printf '%s\n' "$ZIP_REPORT" | sed -n 's/^NAMES=//p')"
MISSING="$(printf '%s\n' "$ZIP_REPORT" | sed -n 's/^MISSING=//p')"
COMPRESSED="$(printf '%s\n' "$ZIP_REPORT" | sed -n 's/^COMPRESSED=//p')"
if [ -z "$MISSING" ]; then
  ok "zip 条目齐全：$NAMES"
else
  ng "zip 缺少条目：$MISSING"
fi
if [ -z "$COMPRESSED" ]; then
  ok "全部条目为 STORE（matia-cli 的 zipread 只支持 method=0）"
else
  ng "以下条目不是 STORE，matia-cli 读不了：$COMPRESSED"
fi
if [ ! -s "$MTA" ]; then
  ng "book.mta 为空"
fi

# ---------------------------------------------------------------- 2 校验和
hdr 2 "meta/checksums.txt"
SUM_REPORT="$(python3 - "$MTA" <<'PY'
import hashlib, sys, zipfile
path = sys.argv[1]
bad = []
with zipfile.ZipFile(path) as zf:
    text = zf.read("meta/checksums.txt").decode("utf-8")
    for line in text.splitlines():
        if not line.strip():
            continue
        digest, size, name = line.split()
        raw = zf.read(name)
        if hashlib.sha256(raw).hexdigest() != digest:
            bad.append(name + "（sha256 不符）")
        if len(raw) != int(size):
            bad.append(name + "（长度不符）")
    listed = {l.split()[2] for l in text.splitlines() if l.strip()}
    for n in ("manifest.json", "content.canonical", "content.json"):
        if n not in listed:
            bad.append(n + "（未列入清单）")
print("BAD=" + ";".join(bad))
PY
)"
SUMBAD="$(printf '%s\n' "$SUM_REPORT" | sed -n 's/^BAD=//p')"
if [ -z "$SUMBAD" ]; then
  ok "manifest.json / content.canonical / content.json 的 sha256 与长度全部匹配"
else
  ng "校验和不符：$SUMBAD"
fi

# ---------------------------------------------------------------- 3 读取
hdr 3 "dump-doc 读取"
DUMP="$WORK/doc.canonical"
if matia dump-doc "$MTA" -o "$DUMP" >"$WORK/dump.log" 2>&1; then
  ok "matia dump-doc 退出码 0：$(grep -E '已导出' "$WORK/dump.log" | tail -1)"
else
  ng "matia dump-doc 失败：$(tr -d '\n' <"$WORK/dump.log")"
  printf '\n结论：失败（读不出文档）\n'
  exit 1
fi
if [ -s "$DUMP" ]; then
  ok "规范化文档非空（$(wc -c <"$DUMP" | tr -d ' ') 字节）"
else
  ng "规范化文档为空"
fi

# ---------------------------------------------------------------- 4 规模
hdr 4 "节点规模"
NODES="$(grep -c . "$DUMP")"
NODES=$((NODES - 1))
if [ "$NODES" -ge 100 ]; then
  ok "节点数 $NODES ≥ 100"
else
  ng "节点数 $NODES < 100"
fi

# ---------------------------------------------------------------- 5 合规
hdr 5 "matia verify --check all"
if matia verify "$DUMP" --check all >"$WORK/verify.log" 2>&1; then
  ok "matia verify 全部通过"
  sed 's/^/     /' "$WORK/verify.log" | grep -E '✅|❌|结论|共 ' || true
else
  ng "matia verify 未通过"
  sed 's/^/     /' "$WORK/verify.log"
fi

# ---------------------------------------------------------------- 6 覆盖
hdr 6 "CHECKLIST 边界覆盖（每类 ≥ 2 次）"
python3 - "$ROOT/bench/b1-stress-book" "$DUMP" <<'PY'
import sys
sys.path.insert(0, sys.argv[1])
import dsl
dump_path = sys.argv[2]
with open(dump_path, encoding="utf-8") as f:
    text = f.read()
low = 0
total = 0
for key, desc in dsl.MARKERS.items():
    needle = "<!-- B1:%s -->" % key
    n = text.count(needle)
    total += n
    flag = "ok " if n >= 2 else "LOW"
    if n < 2:
        low += 1
    print("     %s %-30s %-4d %s" % (flag, key, n, desc))
print("TOTAL=%d LOW=%d" % (total, low))
PY
COV="$(python3 - "$ROOT/bench/b1-stress-book" "$DUMP" <<'PY'
import sys
sys.path.insert(0, sys.argv[1])
import dsl
text = open(sys.argv[2], encoding="utf-8").read()
bad = [k for k in dsl.MARKERS if text.count("<!-- B1:%s -->" % k) < 2]
print("%d %d" % (len(dsl.MARKERS), len(bad)))
PY
)"
CLASSES="${COV%% *}"
LOW="${COV##* }"
if [ "$LOW" -eq 0 ]; then
  ok "全部 $CLASSES 类边界各出现 ≥2 次"
else
  ng "$LOW / $CLASSES 类边界不足 2 次"
fi

# ---------------------------------------------------------------- 7 结构
hdr 7 "结构自检（id / 父下标 / 根 / 版本 / 往返）"
STRUCT="$(python3 "$HERE/check_structure.py" "$DUMP")"
SBAD="$(printf '%s\n' "$STRUCT" | sed -n 's/^BAD=//p')"
SKINDS="$(printf '%s\n' "$STRUCT" | sed -n 's/^KINDS=//p')"
SUNK="$(printf '%s\n' "$STRUCT" | sed -n 's/^UNKNOWN=//p')"
if [ -z "$SBAD" ]; then
  ok "id 唯一、父下标先行不越界、单一 Document 根、v3、往返字节一致"
  note "未知类型节点 $SUNK 个（spec §3 硬规则 1：必须原样保留）"
else
  ng "结构问题：$SBAD"
fi
note "节点类型分布：$SKINDS"

# ---------------------------------------------------------------- 8 页数
hdr 8 "实测页数（真实排版引擎）"
BODY="$WORK/body.txt"
python3 "$HERE/measure_pages.py" "$DUMP" "$BODY" >"$WORK/measure.log" 2>&1
sed 's/^/     /' "$WORK/measure.log"
if [ ! -f "$FONT" ]; then
  note "⚠ 跳过：找不到字体 $FONT"
elif [ -n "$MATIA_BIN" ] && [ ! -x "$MATIA_BIN" ]; then
  note "⚠ 跳过：MATIA_BIN 不可执行"
else
  if matia typeset "$BODY" --font "$FONT" --outdir "$WORK/typeset" >"$WORK/typeset.log" 2>&1; then
    PAGES="$(grep -o '排版完成：[0-9]* 页' "$WORK/typeset.log" | grep -o '[0-9]*' | head -1)"
    if [ -n "${PAGES:-}" ] && [ "$PAGES" -ge "$B1_MIN_PAGES" ] && [ "$PAGES" -le "$B1_MAX_PAGES" ]; then
      ok "正文实测 ${PAGES} 页（基线 ${B1_BASE_PAGES}，容差带 ${B1_MIN_PAGES}–${B1_MAX_PAGES}；A4 / 10.5pt / 1.5 倍行距）"
    else
      ng "正文实测 ${PAGES:-?} 页，落在基线容差带 ${B1_MIN_PAGES}–${B1_MAX_PAGES} 之外（基线 ${B1_BASE_PAGES}）"
      note "排版逻辑是共享代码（layout.rs 归 D-P）：若确为有意变更，改 B1_BASE_PAGES 并同步 CHECKLIST.md 的验收结果"
    fi
    # 正文以外的版面占用：按版心 700.16pt/页（A4 减去上下 25mm 边距）折算。
    # 每一行的取值都在括号里写明，便于审计，不是拍出来的常数。
    python3 - "$PAGES" "$SKINDS" <<'PYEST'
import math, sys
pages = int(sys.argv[1])
kinds = {}
for kv in sys.argv[2].split():
    k, v = kv.split("=")
    kinds[k] = int(v)
rows    = kinds.get("TableRow", 0)      # 每个数据行/表头行 20pt（行高 15.75 + 单元格内边距）
tables  = kinds.get("Table", 0)         # 每张表的题注 2 行 + 表注 2 行 ≈ 55pt
toc     = kinds.get("TocEntry", 0)      # 每条目录 18pt（一行 + 行间）
dirs    = kinds.get("FigureList", 0) + kinds.get("TableList", 0)  # 每条 18pt
idx     = kinds.get("Index", 0)         # 每条 16pt
figs    = kinds.get("Figure", 0)        # 每张图约 200pt（图区 + 题注）
subs    = kinds.get("FigureSub", 0)     # 每条子题注 16pt
maths   = kinds.get("Math", 0)          # 每个块级公式约 40pt
breaks  = 19                            # 19 个 H1（章/附录/索引）各自另起奇数页，平均半页损耗 350pt
pt = (rows * 20 + tables * 55 + toc * 18 + dirs * 18 + idx * 16
      + figs * 200 + subs * 16 + maths * 40 + breaks * 350)
extra = int(math.ceil(pt / 700.16))
print("     正文字数页 %d 页 + 表格/图/目录/索引/公式/换章 %d 页 = 合计约 %d 页" % (pages, extra, pages + extra))
print("     （表格 %d 张 / %d 行、图 %d 张 / %d 子图、目录 %d 条、图表目录 %d 条、索引 %d 条、公式 %d 条、H1 %d 个）"
      % (tables, rows, figs, subs, toc, dirs, idx, maths, breaks))
PYEST
  else
    ng "matia typeset 失败：$(tr -d '\n' <"$WORK/typeset.log" | tail -c 300)"
  fi
fi

# ---------------------------------------------------------------- 9 复现
hdr 9 "生成物可复现"
if python3 "$HERE/build_book.py" --out "$WORK/rebuilt.mta" >"$WORK/rebuild.log" 2>&1; then
  A="$(python3 -c 'import hashlib,sys;print(hashlib.sha256(open(sys.argv[1],"rb").read()).hexdigest())' "$MTA")"
  B="$(python3 -c 'import hashlib,sys;print(hashlib.sha256(open(sys.argv[1],"rb").read()).hexdigest())' "$WORK/rebuilt.mta")"
  if [ "$A" = "$B" ]; then
    ok "重新生成与提交版本逐字节相同（sha256 ${A:0:16}…）"
  else
    ng "重新生成与提交版本不同：${A} ≠ ${B}（改过内容模块但没重新打包？）"
  fi
else
  ng "重新生成失败：$(tail -3 "$WORK/rebuild.log" | tr '\n' ' ')"
fi

# ---------------------------------------------------------------- 10 实质断言
hdr 10 "实质断言审计（标点密度 / 单元格 / 公式 / 单行页 / 跨页表档位）"
CLAIMS="$(python3 "$HERE/check_claims.py" "$MTA" 2>&1)"
printf '%s\n' "$CLAIMS" | sed 's/^/     /'
CBAD="$(printf '%s\n' "$CLAIMS" | sed -n 's/^FAIL=//p')"
if [ -z "$CBAD" ]; then
  ok "十组实质断言全部成立（标记名副其实，不是只写了注释）"
else
  ng "实质断言未通过：$CBAD"
fi

# ---------------------------------------------------------------- 11 build 必须拒绝
hdr 11 "matia build 必须拒绝（TD-12 防回归）"
BUILDLOG="$WORK/build.log"
NOPDF="$WORK/should_not_exist.pdf"
if matia build "$MTA" -o "$NOPDF" >"$BUILDLOG" 2>&1; then
  ng "matia build 竟然成功了——TD-12 的特性门被改回去了？（66% 内容会静默丢弃）"
else
  if grep -q 'MT-1005' "$BUILDLOG"; then
    ok "拒绝并报 MT-1005：$(grep -a 'MT-1005' "$BUILDLOG" | head -1)"
  else
    ng "失败但不是 MT-1005：$(tail -2 "$BUILDLOG" | tr '\n' ' ')"
  fi
  if [ -f "$NOPDF" ]; then
    ng "拒绝之后仍写出了 PDF"
  else
    ok "拒绝之后没有产出 PDF"
  fi
fi

# ---------------------------------------------------------------- 汇总
printf '\n检查项 %d 项，通过 %d 项，未通过 %d 项\n' "$((PASS + FAIL))" "$PASS" "$FAIL"
if [ "$FAIL" -eq 0 ]; then
  printf '结论：通过\n'
  exit 0
fi
printf '结论：**未通过**\n'
exit 1
