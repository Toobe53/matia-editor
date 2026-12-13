#!/usr/bin/env bash
# 字体资产 preflight（R-49 ①，外部审查 P0②）——把「LFS 没拉 / 字体被截断 / 被换掉」在
# **第一步**就变成明确红，而不是让排版/导出在缺字体时跳过或降级后"假绿"。
#
# 背景：`assets/fonts/*.otf` 走 Git LFS（`.gitattributes`）。`actions/checkout` 默认**不拉 LFS**，
# 拿到的是 ~130 字节的指针文件；`matia-cli build` 的默认字体路径就是
# `assets/fonts/SourceHanSerifSC-Regular.otf`。缺字体时：
#   - `matia build` 直接 MT-3001（红，但报错看不懂根因）；
#   - 一批测试"字体缺失则 SKIP"，于是 CI 绿而实际没测中文排版（本次要消灭的假绿）。
# 本脚本检查四件事，任一项不过即 exit 1 并**点名**是哪个字体、哪一项：
#   1. 文件存在且可读（点名缺哪个 → 提示 git lfs pull / checkout with lfs: true）
#   2. 不是 Git LFS 指针（先于大小检查，好让报错直接说"没拉 LFS"而不是"大小不足"）
#   3. 大小 ≥ 下限（下限按实际文件量级设，用于抓截断/占位文件）
#   4. 前 4 字节是 SFNT/OpenType 魔数（OTTO / 0x00010000 / true / ttcf）
#   5. sha256 与仓库记录 `assets/fonts/SHA256SUMS` 一致（内容真源，不新造哈希清单）
#
# 用法：bash tools/font-preflight.sh
# 退出：0 = 通过；1 = 未通过（缺文件 / LFS 指针 / 截断 / 头部坏 / sha256 不符 / 记录缺失）。
#
# 负控制（证明这层能红也能绿，且红由检查本身决定）：
#   bash tools/fixtures/font-preflight-negative.sh
# 其中 `MATIA_FONT_PREFLIGHT_DIR` / `MATIA_FONT_PREFLIGHT_RECORD` 是**只给负控制夹具用**的
# 目录/记录覆盖钩子（夹具在临时目录里造"缺字体/截断/改字节"，不去动共享工作区的 LFS 资产）。
# 生产 / CI / make gates 路径永远不设置这两个变量，取默认值。
#
# 关于门禁锁：本脚本是**只读**的，自身不加锁（与 tools/gate-perf.sh、tools/gate-g6-typeset.sh
# 等门禁一致）；按仓库约定，门禁锁由**负控制夹具**持有（它 source scripts/gate-lock.sh 并调
# matia_gate_lock，见 tools/fixtures/g6-negative.sh 与 tools/fixtures/font-preflight-negative.sh）。
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT" || { echo "❌ 进不去仓库根：$ROOT"; exit 1; }

FONT_DIR="${MATIA_FONT_PREFLIGHT_DIR:-$ROOT/assets/fonts}"
RECORD="${MATIA_FONT_PREFLIGHT_RECORD:-$FONT_DIR/SHA256SUMS}"

# 必需字体：`文件名|大小下限（B）`。
# 下限取实测大小的 ~85%（实测 2026-12-13：Serif 24,543,232 B；Sans 16,529,832 B）。
# 目的：LFS 指针（~130 B）与截断文件一律落在下限之下；正常换版若体积变化超过 15%，
# 显式改这里 + 更新 SHA256SUMS，是一次有意识的动作（和改阈值一样要有记录）。
REQUIRED_FONTS=(
  "SourceHanSerifSC-Regular.otf|20971520" # 正文中文字体：思源宋体 SC（实测 24,543,232 B）
  "SourceHanSansSC-Regular.otf|12582912"  # 标题中文字体：思源黑体 SC（实测 16,529,832 B）
)

echo "== 字体 preflight（R-49 ①：LFS 未拉 / 截断 / 换文件 一律红）=="
echo "字体目录：$FONT_DIR"
echo "仓库记录：${RECORD}（sha256 单一真源 assets/fonts/SHA256SUMS）"
echo "──────────────────────────────────────────────────────────────"

bad=0

[ -d "$FONT_DIR" ] || {
  echo "❌ 字体目录不存在：$FONT_DIR"
  echo "   仓库里应该有 assets/fonts/（LFS 资产）；检查 checkout 是否 sparse / 目录被清理。"
  exit 1
}
[ -f "$RECORD" ] || {
  echo "❌ 仓库 sha256 记录缺失：$RECORD"
  echo "   assets/fonts/SHA256SUMS 必须入库（它是「字体内容真源」，本脚本不内嵌第二份）。"
  exit 1
}

# sha256 工具：ubuntu 有 sha256sum；macOS 用 shasum -a 256。都没有 = 无法校验内容 → 红。
if command -v sha256sum >/dev/null 2>&1; then
  sha256_of() { sha256sum "$1" | awk '{print $1}'; }
elif command -v shasum >/dev/null 2>&1; then
  sha256_of() { shasum -a 256 "$1" | awk '{print $1}'; }
else
  echo "❌ 本机既没有 sha256sum 也没有 shasum：无法校验字体内容（不静默跳过）"
  exit 1
fi

# SFNT/OpenType 魔数（前 4 字节）：OTTO / 0x00010000 / true / ttcf(TTC)
is_sfnt() {
  local sig
  sig="$(od -An -tx1 -N4 "$1" 2>/dev/null | tr -d ' \n')"
  case "$sig" in
    4f54544f | 00010000 | 74727565 | 74746366) return 0 ;;
    *) return 1 ;;
  esac
}

for entry in "${REQUIRED_FONTS[@]}"; do
  name="${entry%%|*}"
  min_bytes="${entry##*|}"
  f="$FONT_DIR/$name"
  echo "-- $name"

  if [ ! -f "$f" ]; then
    echo "   ❌ 缺失：$f"
    echo "      修：git lfs pull（CI：actions/checkout@v4 with: { lfs: true }）"
    bad=1
    continue
  fi
  if [ ! -r "$f" ]; then
    echo "   ❌ 不可读：$f"
    bad=1
    continue
  fi

  size="$(wc -c <"$f" | tr -d ' ')"
  echo "   大小：${size} B（下限 ${min_bytes} B）"

  # LFS 指针：~130 B 文本，首行固定是 `version https://git-lfs.github.com/spec/v1`。
  # 先于大小检查报出来，错误归因才清楚（否则只会看到"大小不足"）。
  if head -c 64 "$f" | grep -qF 'version https://git-lfs.github.com/spec/v1'; then
    echo "   ❌ 这是 Git LFS **指针文件**（$(wc -c <"$f" | tr -d ' ') B），不是字体本体"
    echo "      修：git lfs pull（CI：actions/checkout@v4 with: { lfs: true }）"
    bad=1
    continue
  fi

  if [ "$size" -lt "$min_bytes" ]; then
    echo "   ❌ 大小不足：${size} B < 下限 ${min_bytes} B（疑似截断 / 占位文件 / LFS 指针）"
    bad=1
    continue
  fi

  if ! is_sfnt "$f"; then
    echo "   ❌ 不是可解析的 SFNT/OpenType 头（前 4 字节：$(od -An -tx1 -N4 "$f" | tr -d ' \n')）"
    bad=1
    continue
  fi

  actual="$(sha256_of "$f")" || {
    echo "   ❌ 算不出 sha256：$f"
    bad=1
    continue
  }
  expected="$(awk -v n="$name" 'NF >= 2 && $2 == n { print tolower($1); exit }' "$RECORD")"
  if [ -z "$expected" ]; then
    echo "   ❌ 仓库记录里没有 ${name}（assets/fonts/SHA256SUMS 缺行）"
    bad=1
    continue
  fi

  echo "   sha256=${actual}"
  if [ "$actual" != "$expected" ]; then
    echo "   ❌ sha256 不符：实测 ${actual} ≠ 仓库记录 ${expected}"
    echo "      修：重新取字体后跑 bash tools/fetch-fonts.sh --verify 更新 SHA256SUMS（并写明换版理由）"
    bad=1
    continue
  fi
  echo "   ✅ 存在 / ≥ 下限 / SFNT 头 / sha256 与仓库记录一致"
done

echo "──────────────────────────────────────────────────────────────"
if [ "$bad" -ne 0 ]; then
  echo "❌ 字体 preflight 未通过：见上面点名的字体与项。"
  echo "   为什么红了必须修（不能加 || true 吞掉）：缺字体时排版/导出会失败或让测试 SKIP，"
  echo "   CI 会「假绿」；外部审查 R-49 要求这条在需要字体的 job 里第一步就红。"
  exit 1
fi

echo "✅ 字体 preflight 通过（${#REQUIRED_FONTS[@]} 个字体：存在、≥ 下限、SFNT 头、sha256 与 assets/fonts/SHA256SUMS 一致）"
