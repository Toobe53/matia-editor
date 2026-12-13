#!/usr/bin/env bash
# v1 验收样张的机器侧验收（外部审查 P1④）
#
# 用法（仓库根目录）：
#   python3 bench/v1-acceptance/make_book.py     # 生成 book.mta（字节可复现）
#   bash bench/v1-acceptance/verify.sh           # 全部断言 + 实测数字
#   CARGO_TARGET_DIR=target/<你的名字> bash bench/v1-acceptance/verify.sh   # 并行开发
#   EXPORT_DIR=/tmp/acc-out bash bench/v1-acceptance/verify.sh              # 保留产物
#
# 断言（核心从**产物字节**复算；页眉页脚/furniture/字形数等结构化计数取 export3 打印的统计，见 README §5②）：
#   1 确定性   make_book.py 重跑两次，book.mta 逐字节相同
#   2 容器     manifest / content.canonical / content.json / meta/checksums + 14 个图资源
#   3 构建     `matia build --headers` 成功、stderr 零诊断（无 MT-2005/MT-2001/MT-4001）
#   4 页数     ≥ 20（pdfinfo 从成品 PDF 读）
#   5 图       PDF `/Subtype /Image` 数量 == 14（与语义树 Figure 数量一致）
#   6 页眉页脚 带 --headers 时页面元素里出现 41 个页眉页脚；不带时 0 个且页数/字形不变
#   7 三格式   PDF / SVG / HTML 三份都导出：SVG 21 个页面 clipPath、HTML 21 个 slide、各 14 张图
#   8 文本层   pdftotext 提取，判据见下方 TEXT 段：
#                a) 正文（段落/标题/题注）按文档顺序 100% 可提取；
#                b) 表格单元格字符 100% 可提取（续页列序可能变化，按字符多重集判）；
#                c) 3 条脚注原文逐字出现；每页都有文本层；
#                d) 目录：每个标题文本出现 ≥2 次（目录条目 + 正文标题）；
#                e) 图目录：每个图题出现 ≥2 次（图目录条目 + 图题）；
#                f) 跨页表头重印：表头文本出现 ≥2 次；
#                g) 交叉引用已解析：无 "REF:"、无目标 id 字面量，图/表/章标签都在；
#   9 字节/页  PDF 总字节 ÷ 页数 < 120000（G6 口径）
#  10 性能     build 墙钟与 ms/页（记录）；D-20 双口径用官方装置 `matia bench` 判定
#              page-layout ≤30ms/页、export-pdf ≤30ms/页（阈值来源固定，不在本脚本里造数）
#
# 退出码：0 全过 / 1 有断言失败 / 2 前置条件缺失（缺工具、缺字体、缺 CLI、缺产物）
#
# 文本层判据为什么这样写（与 scripts/sample.sh 的差异）：
#   sample.sh 对"纯文本样张"做整篇序列比对；本样张含表格、目录、图目录、脚注等
#   **生成内容**，PDF 文本层里会多出源文没有的字符（目录条目/页码/上标编号等）。
#   所以这里拆成四条**只增不减**的判据：
#     a) 正文序列 100% —— 源文正文（去空白）整体按序出现在 PDF 文本层里；
#     b) 表格字符 100% —— 续页文本层可能按列输出，故按字符多重集判覆盖；
#     c) 脚注原文逐字出现（脚注在页底，天然不在正文序列里）；
#     d–g 生成内容按"出现次数"判，多出来的字符不影响判据。
#   一致率 = (a 的匹配字符 + b 的覆盖字符) / (a+b 源字符)，阈值 100%（允许 99.9% 的
#   一行内取整误差：字符数很小时 100% 与 99.9% 可能同时成立，故按字符数判）。

set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

HERE="$ROOT/bench/v1-acceptance"
BOOK="$HERE/book.mta"
FONT="$ROOT/assets/fonts/SourceHanSerifSC-Regular.otf"
export3_manifest="$HERE/export3/Cargo.toml"

fail() { echo "FAIL: $*" >&2; exit 1; }

PASS=0
FAIL=0
ok() { PASS=$((PASS + 1)); printf '  \033[32m✅\033[0m %s\n' "$1"; }
ng() { FAIL=$((FAIL + 1)); printf '  \033[31m❌\033[0m %s\n' "$1"; }
note() { printf '     %s\n' "$1"; }
hdr() { printf '\n[%s] %s\n' "$1" "$2"; }

# ---------------------------------------------------------------- 前置
hdr 0 "前置条件"
command -v python3 >/dev/null 2>&1 || fail "缺少 python3（生成/断言都要用）"
for t in pdfinfo pdftotext; do
  command -v "$t" >/dev/null 2>&1 || {
    echo "FAIL: 缺少 ${t}（brew install poppler / apt install poppler-utils）" >&2
    echo "      v1 验收必须由 PDF 复算页数/文本层，不能跳过（与 scripts/sample.sh 同口径）。" >&2
    exit 2
  }
done
[ -f "$FONT" ] || fail "找不到字体 ${FONT}（先 bash scripts/bootstrap.sh）"
[ -f "$export3_manifest" ] || fail "找不到 bench/v1-acceptance/export3/Cargo.toml"

# CLI：MATIA_CLI 覆盖；否则**总是增量构建一次**（避免用到旧 target 里的过期二进制——
# 本次实测过：target/debug 旧 CLI 不认识新登记的 features_required，导致假红）。
abs_target_root() {
  [ -n "${CARGO_TARGET_DIR:-}" ] || return 1
  case "$CARGO_TARGET_DIR" in
    /*) printf '%s' "$CARGO_TARGET_DIR" ;;
    *) python3 -c 'import os,sys; print(os.path.normpath(os.path.join(sys.argv[1], sys.argv[2])))' "$ROOT" "$CARGO_TARGET_DIR" ;;
  esac
}
cli_in_target_dir() {
  local root; root="$(abs_target_root)" || return 1
  printf '%s/debug/matia-cli' "$root"
}
CLI="${MATIA_CLI:-}"
if [ -z "$CLI" ]; then
  echo "  构建 matia-cli（cargo build -q -p matia-cli）…"
  cargo build -q -p matia-cli || fail "cargo build -p matia-cli 失败"
  if candidate="$(cli_in_target_dir)"; then CLI="$candidate"; else CLI="$ROOT/target/debug/matia-cli"; fi
fi
[ -x "$CLI" ] || fail "matia-cli 不可执行：${CLI}（可用 MATIA_CLI=<路径> 覆盖）"

export3_bin() {
  if [ -n "${CARGO_TARGET_DIR:-}" ]; then
    local root; root="$(abs_target_root)" || return 1
    printf '%s/debug/matia-export3' "$root"
    return 0
  fi
  # 干净 shell（无 CARGO_TARGET_DIR）：优先本脚本专用 target，再找默认/各 worker target。
  local c
  for c in     "$ROOT/target/export3/debug/matia-export3"     "$ROOT/bench/v1-acceptance/export3/target/debug/matia-export3"     "$ROOT/target/debug/matia-export3"     "$ROOT"/target/*/debug/matia-export3
  do
    [ -x "$c" ] && { printf '%s' "$c"; return 0; }
  done
  return 1
}
EXPORT3="${MATIA_EXPORT3:-}"
if [ -z "$EXPORT3" ] && candidate="$(export3_bin)"; then
  [ -x "$candidate" ] && EXPORT3="$candidate"
fi
if [ -z "$EXPORT3" ]; then
  echo "  构建 bench/v1-acceptance/export3（cargo build，manifest-path）…"
  # 显式 target 目录：export3 是独立 crate，默认会落到它自己的 target/，与 CLI 的 target 不同。
  EXPORT3_TGT="${CARGO_TARGET_DIR:-$ROOT/target/export3}"
  case "$EXPORT3_TGT" in
    /*) : ;;
    *) EXPORT3_TGT="$(python3 -c 'import os,sys; print(os.path.normpath(os.path.join(sys.argv[1], sys.argv[2])))' "$ROOT" "$EXPORT3_TGT")" ;;
  esac
  CARGO_TARGET_DIR="$EXPORT3_TGT" cargo build -q --manifest-path "$export3_manifest" --offline \
    || fail "构建 export3 失败（若离线缺依赖，去掉 --offline 重跑一次）"
  EXPORT3="$EXPORT3_TGT/debug/matia-export3"
fi
[ -x "${EXPORT3:-}" ] || fail "matia-export3 不可执行（可用 MATIA_EXPORT3=<路径> 覆盖）"

if [ -n "${EXPORT_DIR:-}" ]; then
  WORK="$EXPORT_DIR"
  mkdir -p "$WORK"
  CLEAN=0
else
  WORK="$(mktemp -d "${TMPDIR:-/tmp}/matia-v1-acceptance.XXXXXX")"
  CLEAN=1
fi
cleanup() { [ "$CLEAN" = 1 ] && rm -rf "$WORK"; return 0; }
trap cleanup EXIT

note "CLI     ：$CLI"
note "export3 ：$EXPORT3"
note "字体    ：$FONT"
note "产物目录：$WORK"
# ---------------------------------------------------------------- 1 确定性
hdr 1 "生成脚本确定性（book.mta 字节可复现）"
if [ ! -f "$BOOK" ]; then
  echo "  book.mta 不存在 → 先跑 python3 bench/v1-acceptance/make_book.py"
  python3 "$HERE/make_book.py" >/dev/null || fail "make_book.py 生成失败"
fi
sha256() {
  if command -v shasum >/dev/null 2>&1; then shasum -a 256 "$1" | awk '{print $1}'
  else sha256sum "$1" | awk '{print $1}'; fi
}
BEFORE="$(sha256 "$BOOK")"
python3 "$HERE/make_book.py" >/dev/null || fail "make_book.py 重跑失败"
AFTER="$(sha256 "$BOOK")"
if [ "$BEFORE" = "$AFTER" ]; then
  ok "重跑生成脚本 → book.mta 逐字节相同（sha256 ${BEFORE:0:16}…）"
else
  ng "重跑生成脚本 → book.mta 变了（${BEFORE:0:16}… → ${AFTER:0:16}…）"
fi
MTA_BYTES="$(wc -c <"$BOOK" | tr -d ' ')"
note "book.mta ${MTA_BYTES} 字节"

# ---------------------------------------------------------------- 2 容器
hdr 2 "容器结构与校验和"
eval "$(python3 - "$BOOK" <<'PYEOF'
import hashlib, sys, zipfile
path = sys.argv[1]
need = ["manifest.json", "content.canonical", "content.json", "meta/checksums.txt"]
with zipfile.ZipFile(path) as zf:
    infos = zf.infolist()
    names = [i.filename for i in infos]
    bad = [i.filename for i in infos if i.compress_type != zipfile.ZIP_STORED]
    resources = [n for n in names if n.startswith("resources/")]
    print("MISSING=%s" % ",".join(n for n in need if n not in names))
    print("COMPRESSED=%s" % ",".join(bad))
    print("RESOURCES=%d" % len(resources))
    print("RESOURCES_PNG=%d" % sum(1 for n in resources if n.endswith(".png")))
    text = zf.read("meta/checksums.txt").decode("utf-8")
    checksum_bad, listed = [], set()
    for line in text.splitlines():
        if not line.strip():
            continue
        digest, size, name = line.split()
        listed.add(name)
        raw = zf.read(name)
        if hashlib.sha256(raw).hexdigest() != digest or len(raw) != int(size):
            checksum_bad.append(name)
    print("CHECKSUM_BAD=%s" % ",".join(checksum_bad))
    print("CHECKSUM_UNLISTED=%s" % ",".join(n for n in need[:3] if n not in listed))
    manifest = zf.read("manifest.json").decode("utf-8")
    print("HAS_TITLE=%d" % (1 if '"title"' in manifest else 0))
    import json as _json
    _feats = _json.loads(manifest).get("features_required", [])
    print("FEATURES=%s" % (",".join(sorted(_feats)) if _feats else "none"))
    canonical = zf.read("content.canonical").decode("utf-8")
    print("FORMAT_VERSION=%s" % canonical.splitlines()[0].split("\t")[1])
PYEOF
)" || fail "容器检查失败"
[ -z "${MISSING:-}" ] && ok "zip 条目齐全（manifest / content.canonical / content.json / meta/checksums）" || ng "zip 缺少条目：$MISSING"
[ -z "${COMPRESSED:-}" ] && ok "全部条目为 STORE（matia-cli 的 zipread 只支持 method=0）" || ng "非 STORE 条目：$COMPRESSED"
[ "${RESOURCES:-0}" -eq 14 ] && [ "${RESOURCES_PNG:-0}" -eq 14 ] && ok "图资源 ${RESOURCES} 个（全部 .png）" || ng "图资源数量不是 14：${RESOURCES:-?}（png ${RESOURCES_PNG:-?}）"
[ -z "${CHECKSUM_BAD:-}" ] && [ -z "${CHECKSUM_UNLISTED:-}" ] && ok "meta/checksums.txt 与实际条目一致" || ng "校验和不符：${CHECKSUM_BAD:-} ${CHECKSUM_UNLISTED:-}"
[ "${HAS_TITLE:-0}" = "1" ] && ok "manifest 有 title（--headers 的偶数页页眉）" || ng "manifest 缺 title"
EXPECTED_FEATURES="crossref,figure,figure-list,footnote,header-footer,page-number,table,toc"
[ "${FEATURES:-none}" = "$EXPECTED_FEATURES" ] && ok "features_required = R-56① 登记的 8 项（逐项相等）" || ng "features_required 不是 8 项登记集：${FEATURES:-?}"
[ "${FORMAT_VERSION:-?}" = "4" ] && ok "canonical format_version = 4（含第 6 列 props 的标题层级）" || ng "format_version = ${FORMAT_VERSION:-?}，期望 4"

# ---------------------------------------------------------------- 3 构建
hdr 3 "matia build --headers（生产路径，计时）"
BUILD_REPORT="$(python3 - "$CLI" "$BOOK" "$WORK/book.pdf" "$FONT" "$WORK" <<'PY'
import subprocess, sys, time
cli, book, out, font, work = sys.argv[1:6]
t0 = time.time()
r = subprocess.run([cli, "build", book, "-o", out, "--headers", "--font", font],
                   capture_output=True, text=True)
ms = (time.time() - t0) * 1000.0
open(work + "/build.stdout", "w").write(r.stdout)
open(work + "/build.stderr", "w").write(r.stderr)
print("BUILD_EXIT=%d" % r.returncode)
print("BUILD_WALL_MS=%.1f" % ms)
PY
)"
eval "$BUILD_REPORT"
[ "${BUILD_EXIT:-1}" -eq 0 ] && ok "matia build --headers exit 0" || ng "matia build --headers exit ${BUILD_EXIT:-?}（stderr：${BUILD_STDERR:-}）"
[ -s "$WORK/book.pdf" ] && ok "PDF 已写出（$(wc -c <"$WORK/book.pdf" | tr -d ' ') 字节）" || ng "PDF 未写出/为空"
if [ ! -s "$WORK/build.stderr" ]; then
  ok "构建过程零诊断（无 MT-2005 不支持节点 / MT-2001 悬空引用 / MT-4001 缺图）"
else
  ng "构建 stderr 非空（诊断 = 有内容没排进去）：$(tr '\n' ' ' <"$WORK/build.stderr")"
fi
note "build stdout：$(tr '\n' ' ' <"$WORK/build.stdout")"
note "build 墙钟 ${BUILD_WALL_MS} ms"

# ---------------------------------------------------------------- 4 三格式导出
hdr 4 "三格式导出（export3：走与 CLI 完全相同的 core 入口）"
"$EXPORT3" "$BOOK" --outdir "$WORK/hdr" --font "$FONT" --headers --json >"$WORK/export_hdr.json" \
  || ng "export3 --headers 失败（或诊断非空）"
[ -s "$WORK/export_hdr.json" ] && ok "export3 --headers 输出结构化统计" || ng "export3 --headers 无输出"
"$EXPORT3" "$BOOK" --outdir "$WORK/nohdr" --font "$FONT" --json >"$WORK/export_nohdr.json" \
  || ng "export3（不带 --headers）失败"
for f in "$WORK/hdr/book.pdf" "$WORK/hdr/book.svg" "$WORK/hdr/book.html"; do
  [ -s "$f" ] && ok "已写出 $(basename "$f")（$(wc -c <"$f" | tr -d ' ') 字节）" || ng "未写出 $(basename "$f")"
done

# ---------------------------------------------------------------- 5 产物断言
hdr 5 "从产物字节复算的断言"
PAGES="$(pdfinfo "$WORK/book.pdf" 2>/dev/null | awk '$1=="Pages:"{print $2; exit}')"
[[ "${PAGES:-}" =~ ^[0-9]+$ ]] || fail "pdfinfo 读不出页数"
PDF_BYTES="$(wc -c <"$WORK/hdr/book.pdf" | tr -d ' ')"
[ "$PAGES" -ge 20 ] && ok "页数 ${PAGES} ≥ 20" || ng "页数 ${PAGES} < 20"

IMAGES="$(grep -a -o "/Subtype /Image" "$WORK/hdr/book.pdf" | wc -l | tr -d ' ')"
[ "$IMAGES" -eq 14 ] && ok "PDF /Subtype /Image = ${IMAGES}（= 语义树 Figure 数）" || ng "PDF 图片对象 ${IMAGES}，期望 14"

SVG_PAGES="$(grep -a -o 'clipPath id="pg[0-9]*"' "$WORK/hdr/book.svg" | wc -l | tr -d ' ')"
HTML_PAGES="$(grep -a -o 'class="slide"' "$WORK/hdr/book.html" | wc -l | tr -d ' ')"
SVG_IMAGES="$(grep -a -o "<image" "$WORK/hdr/book.svg" | wc -l | tr -d ' ')"
HTML_IMAGES="$(grep -a -o "<img" "$WORK/hdr/book.html" | wc -l | tr -d ' ')"
[ "$SVG_PAGES" -eq "$PAGES" ] && ok "SVG 页面数 ${SVG_PAGES} == PDF 页数" || ng "SVG 页面数 ${SVG_PAGES} != ${PAGES}"
[ "$HTML_PAGES" -eq "$PAGES" ] && ok "HTML 页面数 ${HTML_PAGES} == PDF 页数" || ng "HTML 页面数 ${HTML_PAGES} != ${PAGES}"
[ "$SVG_IMAGES" -eq 14 ] && [ "$HTML_IMAGES" -eq 14 ] && ok "SVG/HTML 各含 14 张图（三格式图像同源）" || ng "SVG 图 ${SVG_IMAGES} / HTML 图 ${HTML_IMAGES}，期望各 14"

PER_PAGE_BYTES=$((PDF_BYTES / PAGES))
[ "$PER_PAGE_BYTES" -lt 120000 ] && ok "单页字节 ${PER_PAGE_BYTES} < 120000（G6 口径：PDF 总字节 ÷ 页数）" || ng "单页字节 ${PER_PAGE_BYTES} ≥ 120000（G6 会红）"

# 页眉页脚：CLI 带 --headers 的 PDF 与 export3 带 --headers 的 PDF 必须逐字节相同，
# 而 export3 的统计里 furniture > 0 —— 两条合起来证明生产构建真的带上了页眉页脚。
if cmp -s "$WORK/book.pdf" "$WORK/hdr/book.pdf"; then
  ok "CLI --headers PDF 与 export3 --headers PDF 逐字节相同（同一入口的产物）"
else
  ng "CLI --headers PDF 与 export3 --headers PDF 不同（接线分叉？）"
fi
eval "$(python3 - "$WORK/export_hdr.json" "$WORK/export_nohdr.json" <<'PY'
import json, sys
hdr = json.load(open(sys.argv[1]))
nohdr = json.load(open(sys.argv[2]))
print("HDR_FURNITURE=%d" % hdr["furniture"])
print("NOHDR_FURNITURE=%d" % nohdr["furniture"])
print("HDR_PAGES=%d" % hdr["pages"])
print("NOHDR_PAGES=%d" % nohdr["pages"])
print("HDR_GLYPHS=%d" % hdr["glyphs"])
print("NOHDR_GLYPHS=%d" % nohdr["glyphs"])
print("HDR_DIAGS=%d" % len(hdr["diagnostics"]))
print("HDR_LAYOUT_MS=%.3f" % hdr["layout_ms"])
print("HDR_EXPORT_PDF_MS=%.3f" % hdr["export_pdf_ms"])
print("HDR_SVG_BYTES=%d" % hdr["bytes"]["svg"])
print("HDR_HTML_BYTES=%d" % hdr["bytes"]["html"])
print("NOHDR_PDF_BYTES=%d" % nohdr["bytes"]["pdf"])
PY
)"
[ "${HDR_FURNITURE:-0}" -gt 0 ] && ok "带 --headers：页面元素含 ${HDR_FURNITURE} 个页眉页脚（21 页）" || ng "带 --headers 却没有页眉页脚"
[ "${NOHDR_FURNITURE:-1}" -eq 0 ] && ok "不带 --headers：页眉页脚 = 0（正文节点不含页眉页脚）" || ng "不带 --headers 仍然出现页眉页脚：${NOHDR_FURNITURE:-?}"
[ "${NOHDR_PAGES:-0}" -eq "$PAGES" ] && ok "开关页眉页脚不改变页数（${NOHDR_PAGES}）" || ng "开关页眉页脚改变了页数（${NOHDR_PAGES} vs ${PAGES}）"
[ "${NOHDR_GLYPHS:-0}" -eq "${HDR_GLYPHS:-0}" ] && ok "开关页眉页脚不改变字形数（${HDR_GLYPHS}；页眉页脚是页面元素不是正文）" || ng "开关页眉页脚改变了字形数（${NOHDR_GLYPHS} vs ${HDR_GLYPHS}）"
[ "${HDR_DIAGS:-1}" -eq 0 ] && ok "排版诊断为 0（全部节点都排进去了）" || ng "排版诊断 ${HDR_DIAGS} 条（有内容被丢）"

# ---------------------------------------------------------------- 6 文本层
hdr 6 "文本层（pdftotext 从成品 PDF 提取）"
pdftotext -enc UTF-8 "$WORK/book.pdf" "$WORK/book.txt" 2>/dev/null || fail "pdftotext 提取失败"
TEXT_REPORT="$(python3 "$HERE/text_report.py" "$BOOK" "$WORK/book.txt")" || fail "text_report.py 执行失败"
eval "$TEXT_REPORT"
[ "${TEXT_PAGES:-0}" -eq "$PAGES" ] && ok "文本层页数 ${TEXT_PAGES} == PDF 页数（每页都有文本层）" || ng "文本层页数 ${TEXT_PAGES} != PDF 页数 ${PAGES}"
[ "${TEXT_BODY_OK:-0}" -eq 1 ] && ok "正文序列可提取率 ${TEXT_BODY_RATE}%（${TEXT_BODY_CHARS} 字符按序匹配）" || ng "正文序列可提取率 ${TEXT_BODY_RATE}% < 100%（${TEXT_BODY_CHARS} 字符）"
[ "${TEXT_CELL_OK:-0}" -eq 1 ] && ok "表格单元格字符覆盖率 ${TEXT_CELL_RATE}%（${TEXT_CELL_CHARS} 字符）" || ng "表格单元格字符覆盖率 ${TEXT_CELL_RATE}% < 100%"
[ "${TEXT_OVERALL_OK:-0}" -eq 1 ] && ok "文本层一致率 ${TEXT_OVERALL_RATE}%（正文序列 + 表格字符）" || ng "文本层一致率 ${TEXT_OVERALL_RATE}% < 100%"
[ "${TEXT_NOTES_OK:-0}" -eq 1 ] && ok "3 条脚注原文全部逐字出现在文本层（${TEXT_NOTES_TOTAL} 条）" || ng "${TEXT_NOTES_ABSENT} 条脚注没有出现在文本层"
[ "${TEXT_TOC_OK:-0}" -eq 1 ] && ok "目录：${TEXT_TOC_TOTAL} 个标题在文本层均出现 ≥2 次（目录条目 + 正文）" || ng "${TEXT_TOC_MISSING}/${TEXT_TOC_TOTAL} 个标题没有目录条目"
[ "${TEXT_FIGLIST_OK:-0}" -eq 1 ] && ok "图目录：${TEXT_FIGLIST_TOTAL} 个图题在文本层均出现 ≥2 次（图目录条目 + 图题）" || ng "${TEXT_FIGLIST_MISSING}/${TEXT_FIGLIST_TOTAL} 个图题没有图目录条目"
[ "${TEXT_HEADER_OK:-0}" -eq 1 ] && ok "跨页表头重印：表头文本出现 ${TEXT_HEADER_REPEAT} 次（≥2 即续页重印）" || ng "表头文本只出现 ${TEXT_HEADER_REPEAT} 次，跨页重印没有发生"
[ "${TEXT_RAW_IDS_OK:-0}" -eq 1 ] && ok "交叉引用全部解析：文本层无 REF:/目标 id 字面量" || ng "文本层仍有未解析的引用字面量 ${TEXT_RAW_IDS} 处"
[ "${TEXT_LABELS_OK:-0}" -eq 1 ] && ok "图 / 表 / 章 三种引用标签都出现在文本层" || ng "图/表/章引用标签缺失"
[ "${TEXT_PAGENUM_OK:-0}" -eq 1 ] && ok "页码节点：末页文本层含本页页码（${PAGES}）" || ng "页码节点没有落到文本层"

# ---------------------------------------------------------------- 7 性能
hdr 7 "性能：build 实测 + D-20 双口径（官方装置 matia bench）"
PAGES_FOR_MS="${PAGES:-1}"
BUILD_MS_PER_PAGE="$(python3 -c "print('%.1f' % (${BUILD_WALL_MS:-0} / ${PAGES_FOR_MS}))")"
LAYOUT_MS_PER_PAGE="$(python3 -c "print('%.1f' % (${HDR_LAYOUT_MS:-0} / ${PAGES_FOR_MS}))")"
EXPORT_MS_PER_PAGE="$(python3 -c "print('%.1f' % (${HDR_EXPORT_PDF_MS:-0} / ${PAGES_FOR_MS}))")"
note "本文档 build 墙钟 / 页 = ${BUILD_MS_PER_PAGE} ms/页（含进程启动、字体解析、14 张大图的 PNG 编码）"
note "本文档 layout 内部 / 页  = ${LAYOUT_MS_PER_PAGE} ms/页（排版不含导出）"
note "本文档 export-pdf 内部 / 页 = ${EXPORT_MS_PER_PAGE} ms/页（含 14 张大图 RGB DEFLATE）"
# D-20 的判据由官方门禁装置测量（gate-perf.sh 同口径）：不拿本样张的墙钟冒充 D-20。
BENCH_OUT="$("$CLI" bench --font "$FONT" --size 100 --rounds 5 2>&1)"
BENCH_RC=$?
printf '%s\n' "$BENCH_OUT" | sed 's/^/     │ /'
PAGE_MS="$(printf '%s\n' "$BENCH_OUT" | sed -n 's/^ *page-layout *实测 \([0-9][0-9]*\) ms \/.*/\1/p' | head -1)"
EXPORT_MS="$(printf '%s\n' "$BENCH_OUT" | sed -n 's/^ *export-pdf *实测 \([0-9][0-9]*\) ms\/页.*/\1/p' | head -1)"
D20_PASS=0
if [ -n "${PAGE_MS:-}" ] && [ -n "${EXPORT_MS:-}" ] && [ "$BENCH_RC" -eq 0 ]; then
  if [ "$PAGE_MS" -le 30 ] && [ "$EXPORT_MS" -le 30 ]; then D20_PASS=1; fi
fi
if [ "$D20_PASS" -eq 1 ]; then
  ok "D-20：page-layout ${PAGE_MS} ms/页 ≤ 30、export-pdf ${EXPORT_MS} ms/页 ≤ 30（matia bench 实测）"
else
  ng "D-20 未过：page-layout=${PAGE_MS:-?} / export-pdf=${EXPORT_MS:-?}（上限各 30；matia bench exit=${BENCH_RC}）"
fi
# 记录：本样张内部的排版成本也在 D-20 的 page-layout 口径内（导出成本另计，见 README）。
if python3 -c "import sys; sys.exit(0 if ${LAYOUT_MS_PER_PAGE} <= 30 else 1)"; then
  ok "本样张 layout ${LAYOUT_MS_PER_PAGE} ms/页 ≤ 30（D-20 page-layout 口径，dev 构建）"
else
  note "本样张 layout ${LAYOUT_MS_PER_PAGE} ms/页 > 30（dev 构建，仅供对照）"
fi

# ---------------------------------------------------------------- 汇总
hdr 8 "实测摘要（供 README / 汇报引用）"
echo "  页数            ${PAGES}"
echo "  字形数          ${HDR_GLYPHS}"
echo "  图片对象        ${IMAGES}（PDF） / ${SVG_IMAGES}（SVG） / ${HTML_IMAGES}（HTML）"
echo "  页眉页脚        ${HDR_FURNITURE} 个（--headers）/ 0 个（默认）"
echo "  PDF 字节        ${PDF_BYTES}（单页 ${PER_PAGE_BYTES} B）"
echo "  SVG 字节        ${HDR_SVG_BYTES}"
echo "  HTML 字节       ${HDR_HTML_BYTES}"
echo "  文本层一致率    ${TEXT_OVERALL_RATE}%（正文 ${TEXT_BODY_RATE}% + 表格 ${TEXT_CELL_RATE}%）"
echo "  build 耗时      ${BUILD_WALL_MS} ms（${BUILD_MS_PER_PAGE} ms/页 墙钟）"
echo "  D-20            page-layout ${PAGE_MS:-?} ms/页 / export-pdf ${EXPORT_MS:-?} ms/页（上限 30）"

if [ "$FAIL" -eq 0 ]; then
  printf '\n\033[32mPASS\033[0m：%d 项断言全过（%d 项失败）\n' "$PASS" "$FAIL"
  [ "$CLEAN" = 1 ] || echo "产物保留在 $WORK"
  exit 0
fi
printf '\n\033[31mFAIL\033[0m：%d 项断言失败（%d 项通过）\n' "$FAIL" "$PASS"
exit 1
