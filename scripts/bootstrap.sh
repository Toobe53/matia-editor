#!/usr/bin/env bash
# 新机器一键到绿：装工具链 → 取字体 → 构建 → 跑全门
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"; cd "$ROOT"
say(){ printf "\n\033[1m== %s ==\033[0m\n" "$1"; }

say "1/6 工具链"
command -v rustc >/dev/null || { echo "FAIL: 先装 Rust（rustup）"; exit 2; }
rustup show active-toolchain | head -1

say "2/6 字体（缺失则拉取；网络受限时用 npm 镜像，见 tools/fetch-fonts.sh 头注释）"
if ! ls assets/fonts/*.otf >/dev/null 2>&1; then bash tools/fetch-fonts.sh || echo "  ⚠ 字体未就绪，样张将失败"; fi
[ -f assets/fonts/SHA256SUMS ] && (cd assets/fonts && shasum -a 256 -c SHA256SUMS) || true

say "3/6 构建"
cargo build --workspace || exit 1

say "4/6 静态门"
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && bash tools/check-code-rules.sh || exit 1

say "5/6 测试与清单"
cargo test --workspace && bash tools/check-verify-list.sh || exit 1

say "6/6 样张"
bash scripts/sample.sh || true
echo
echo "✅ 环境就绪。之后每次改完，跑：bash scripts/sample.sh"
