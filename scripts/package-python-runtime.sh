# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The Matia Authors

# Shared by the macOS and Windows packagers. The archive is cached, then
# verified on every use before its contents can enter a package.
PYTHON_RELEASE=20261211
PYTHON_VERSION=3.14.11

python_runtime_input() {
  local target="$1"
  case "$target" in
    aarch64-apple-darwin)
      PYTHON_SHA256=fc033ff8bcac2d58601590d86883d681631f3482132c143672e7fc3179954c47
      ;;
    x86_64-apple-darwin)
      PYTHON_SHA256=5b311f2a30a753001da0a43c004c54e11045fc94784a92cc2eb71c4b432d4ee7
      ;;
    x86_64-pc-windows-msvc)
      PYTHON_SHA256=5247f95c0eb3fa100b7b74257a224e4a82678c3454f006128c52ddff3ac22b50
      ;;
    *) die "没有对应的 CPython 发行件：$target" ;;
  esac
  PYTHON_ASSET="cpython-${PYTHON_VERSION}+${PYTHON_RELEASE}-${target}-install_only_stripped.tar.gz"
  PYTHON_ARCHIVE="${MATIA_PYTHON_CACHE_DIR:-$ROOT/out/cache/python}/$PYTHON_ASSET"
  command -v tar >/dev/null 2>&1 || die "解包 CPython 需要 tar"
  command -v sha256sum >/dev/null 2>&1 || command -v shasum >/dev/null 2>&1 ||
    die "校验 CPython 需要 sha256sum 或 shasum"
  if [ -f "$PYTHON_ARCHIVE" ]; then
    check_python_archive "$PYTHON_ARCHIVE"
  else
    command -v curl >/dev/null 2>&1 || die "下载 CPython 需要 curl 或预置归档 $PYTHON_ARCHIVE"
  fi
  ok "CPython $PYTHON_VERSION ($target)，锁定 sha256 $PYTHON_SHA256"
}

check_python_archive() {
  local archive="$1" sum
  if command -v sha256sum >/dev/null 2>&1; then
    sum="$(sha256sum < "$archive")" || die "无法读取 CPython 归档：$archive"
  else
    sum="$(shasum -a 256 < "$archive")" || die "无法读取 CPython 归档：$archive"
  fi
  [ "${sum%% *}" = "$PYTHON_SHA256" ] || die "CPython SHA-256 不匹配：$archive"
}

fetch_python_archive() {
  [ ! -f "$PYTHON_ARCHIVE" ] || return 0
  (
    local download url
    mkdir -p "$(dirname "$PYTHON_ARCHIVE")"
    download="$(mktemp "${PYTHON_ARCHIVE}.XXXXXX")"
    trap 'rm -f -- "$download"' EXIT
    url="https://github.com/astral-sh/python-build-standalone/releases/download/${PYTHON_RELEASE}/${PYTHON_ASSET/+/%2B}"
    note "下载 $PYTHON_ASSET"
    curl --fail --silent --show-error --location --retry 2 --connect-timeout 20 --max-time 600 \
      --output "$download" "$url" || die "下载 CPython 失败；也可预置归档 $PYTHON_ARCHIVE"
    check_python_archive "$download"
    mv -f "$download" "$PYTHON_ARCHIVE"
  )
}

install_python_runtime() {
  local parent="$1" executable="$2" license="$3"
  mkdir -p "$parent"
  tar -xzf "$PYTHON_ARCHIVE" -C "$parent"
  [ -f "$parent/python/$executable" ] || die "包内 CPython 缺少 $executable"
  [ -s "$parent/python/$license" ] || die "包内 CPython 缺少许可 $license"
  ok "CPython $PYTHON_VERSION + 标准库 + 许可证 → $parent/python"
}
