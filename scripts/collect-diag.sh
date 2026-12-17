#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The Matia Authors
set -euo pipefail

usage() {
  printf '用法：bash collect-diag.sh [Matia.app 路径]\n'
}

case "${1:-}" in
  -h|--help) usage; exit 0 ;;
  -*) usage >&2; exit 2 ;;
esac
if [ "$#" -gt 1 ]; then
  usage >&2
  exit 2
fi

script_dir="$(cd "$(/usr/bin/dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
app="${1:-$script_dir/Matia.app}"
if [ "$#" -eq 0 ] && [ ! -e "$app" ] && [ -d /Applications/Matia.app ]; then
  app=/Applications/Matia.app
fi
plist="$app/Contents/Info.plist"
if [ "$(/usr/bin/uname -s)" != Darwin ]; then
  printf '请在 macOS 运行。Windows 诊断步骤见《已知问题》。\n' >&2
  exit 2
fi
bundle_id="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$plist" 2>/dev/null || true)"
if [ "$bundle_id" != com.matia.editor ]; then
  printf '找不到 Matia.app。请将两个诊断脚本与 Matia.app 放在同一目录，或传入应用路径。\n' >&2
  exit 2
fi

version="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$plist" 2>/dev/null || true)"
build="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' "$plist" 2>/dev/null || true)"
resources="$app/Contents/Resources"
commit=未知
if [ -r "$resources/Matia-Bundle.txt" ]; then
  candidate="$(/usr/bin/awk '$1 == "commit:" { print $2; exit }' "$resources/Matia-Bundle.txt")"
  if [[ "$candidate" =~ ^[0-9a-f]{7,64}$ ]]; then
    commit="$candidate"
  fi
fi
app_sha=缺失
if [ -f "$app/Contents/MacOS/matia-bin" ]; then
  app_sha="$(/usr/bin/shasum -a 256 < "$app/Contents/MacOS/matia-bin")"
  app_sha="${app_sha%% *}"
fi
abi_sha=缺失
if [ -f "$resources/libmatia_abi.dylib" ]; then
  abi_sha="$(/usr/bin/shasum -a 256 < "$resources/libmatia_abi.dylib")"
  abi_sha="${abi_sha%% *}"
fi

umask 077
report_dir="$(/usr/bin/mktemp -d "${TMPDIR:-/tmp}/Matia-Diagnostics.XXXXXXXX")"
report="$report_dir/Matia-诊断.txt"
{
  printf 'Matia 本地诊断\n'
  printf '系统：macOS %s（%s，%s）\n' "$(/usr/bin/sw_vers -productVersion)" \
    "$(/usr/bin/sw_vers -buildVersion)" "$(/usr/bin/uname -m)"
  printf '应用版本：%s（构建 %s）\n' "${version:-未知}" "${build:-未知}"
  printf '源码提交：%s\nApp 可执行文件 SHA-256：%s\nABI SHA-256：%s\n' "$commit" "$app_sha" "$abi_sha"
  printf '\n近 7 天 Matia 崩溃摘要（最多 3 条）\n'
  # 只提取 Matia 系统崩溃报告的时间与异常类型。
  /usr/bin/perl - "$HOME/Library/Logs/DiagnosticReports" <<'PERL'
use strict;
use warnings;
use JSON::PP qw(decode_json);
use POSIX qw(strftime);

my ($dir) = @ARGV;
my @reports;
if (opendir my $entries, $dir) {
    for my $name (readdir $entries) {
        next unless $name =~ /\A matia (?:-bin)? [_-] .* \. (?:ips|crash) \z/ix;
        my $path = "$dir/$name";
        next if -l $path || !-f $path;
        my @info = stat $path;
        next unless @info && time - $info[9] <= 7 * 24 * 60 * 60 && $info[7] <= 2_000_000;
        push @reports, [$path, $info[9]];
    }
    closedir $entries;
}

my $printed = 0;
for my $report (sort { $b->[1] <=> $a->[1] } @reports) {
    my ($path, $mtime) = @$report;
    open my $input, '<:raw', $path or next;
    my $exception;
    if ($path =~ /\.ips\z/i) {
        my $header = eval { decode_json(scalar <$input>) };
        next unless ref $header eq 'HASH' && ($header->{bundleID} // '') eq 'com.matia.editor';
        my $body = eval { local $/; decode_json(scalar <$input>) };
        $exception = $body->{exception}{type}
            if ref $body eq 'HASH' && ref $body->{exception} eq 'HASH';
    } else {
        my $matched = 0;
        while (<$input>) {
            last if /^(?:Thread \d|Binary Images:)/;
            $matched = 1 if /^Identifier:\s+com\.matia\.editor\s*$/;
            $exception = $1 if /^Exception Type:\s+(EXC_[A-Z_0-9]+)\b/;
        }
        next unless $matched;
    }
    $exception = '未知' unless defined $exception && $exception =~ /\AEXC_[A-Z_0-9]{1,40}\z/;
    printf "- %s %s\n", strftime('%Y-%m-%d %H:%M:%S UTC', gmtime $mtime), $exception;
    last if ++$printed == 3;
}
print "该目录内暂无可摘要的 Matia 崩溃报告。\n" unless $printed;
PERL
} > "$report"
printf '%s\n' "$report"
