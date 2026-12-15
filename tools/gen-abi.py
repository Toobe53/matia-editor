#!/usr/bin/env python3
"""ABI v3 函数清单校验 + dart:ffi 绑定桩生成（MIG-0-a）。

单一真源：abi/v3/functions.txt（12 组、约 60 个代表函数，只增不删）。
旧路径 docs/dev/abi-functions.txt 保留作兼容回退：新路径不存在时自动改用它。
本脚本只做两件事（标准库、无网络、输出确定性）：

    --check                 校验清单：条目/总行数 55..65、函数名唯一且 matia_ 前缀、
                            组名在白名单内且每组至少一条、签名与线程标记可解析、
                            且能完整生成 dart:ffi 绑定桩（内存中，不落盘）。
    --emit-dart [PATH]      生成 dart:ffi 绑定桩：不给 PATH（或 PATH 为 -）写 stdout，
                            给 PATH 则写文件。生成物由调用方决定是否入库，本脚本不写仓库。

用法：
    python3 tools/gen-abi.py --check
    python3 tools/gen-abi.py --emit-dart            # stdout
    python3 tools/gen-abi.py --emit-dart /tmp/matia_abi_v3.dart
    python3 tools/gen-abi.py --manifest /tmp/bad.txt --check   # 负控制：坏清单必须退 1

退出码：0 = 清单一致且可生成；1 = 清单漂移/无法生成；2 = 用法错误（argparse）。
"""
from __future__ import annotations

import argparse
import re
import sys
from dataclasses import dataclass, field
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_MANIFEST = ROOT / "abi" / "v3" / "functions.txt"
LEGACY_MANIFEST = ROOT / "docs" / "dev" / "abi-functions.txt"
MANIFEST_LABEL = "abi/v3/functions.txt"

# 验收区间：条目数与文件总行数都必须落在 55..65（约 60 个代表函数）。
MIN_ENTRIES = 55
MAX_ENTRIES = 65
MIN_LINES = 55
MAX_LINES = 65

# 12 组（顺序即清单推荐顺序/生成物分组顺序）。未知组 = 漂移。
GROUPS = (
    "生命周期",
    "文档",
    "排版/页面",
    "帧/纹理",
    "命令",
    "查询/事件",
    "导出",
    "图形",
    "图像",
    "动画",
    "插件",
    "诊断/设置",
)
THREADS = ("sync", "async")

NAME_RE = re.compile(r"^matia_[a-z][a-z0-9_]*$")
PARAM_RE = re.compile(r"^[a-z][a-z0-9_]*$")
POINTER_RE = re.compile(r"^\*(const|mut)\s+([A-Za-z0-9_]+)$")

# 类型 -> (dart:ffi native 类型, Dart 类型)
SCALARS = {
    "void": ("ffi.Void", "void"),
    "i32": ("ffi.Int32", "int"),
    "u32": ("ffi.Uint32", "int"),
    "u64": ("ffi.Uint64", "int"),
    "usize": ("ffi.UintPtr", "int"),
}
# 指针目标 -> dart:ffi 元素类型（const/mut 在 Dart 侧都映射成 Pointer<T>）。
POINTER_TARGETS = {
    "u8": "ffi.Uint8",
    "u32": "ffi.Uint32",
    "u64": "ffi.Uint64",
    "MatiaHandle": "MatiaHandle",
    "FrameView": "FrameView",
}


@dataclass
class Entry:
    group: str
    name: str
    ret: str
    params: list[tuple[str, str]] = field(default_factory=list)
    thread: str = "sync"
    lineno: int = 0


def _type_ok(t: str, allow_void: bool) -> bool:
    if t in SCALARS:
        return allow_void or t != "void"
    m = POINTER_RE.match(t)
    return bool(m and m.group(2) in POINTER_TARGETS)


def parse_manifest(path: Path) -> tuple[list[Entry], int, list[str]]:
    """解析清单。返回 (条目, 文件行数, 错误列表)。不抛异常给调用方。"""
    errors: list[str] = []
    entries: list[Entry] = []
    try:
        raw = path.read_text(encoding="utf-8")
    except OSError as exc:
        return [], 0, [f"无法读取清单 {path}: {exc}"]

    # 与 wc -l 对齐：行数 = 换行符个数（末尾缺换行时也按最后一行算）。
    line_count = raw.count("\n") + (0 if raw.endswith("\n") else 1)
    seen: dict[str, int] = {}

    for lineno, raw_line in enumerate(raw.splitlines(), start=1):
        line = raw_line.rstrip("\r")
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        fields = [f.strip() for f in line.split("\t")]
        if len(fields) != 5:
            errors.append(
                f"{path.name}:{lineno}: 需要 5 列（group/name/ret/args/thread），实际 {len(fields)} 列"
            )
            continue
        group, name, ret, args_raw, thread = fields

        if group not in GROUPS:
            errors.append(f"{path.name}:{lineno}: 未知组 {group!r}")
        if not NAME_RE.match(name):
            errors.append(f"{path.name}:{lineno}: 函数名 {name!r} 不合法（必须 matia_ 前缀 + 小写蛇形）")
        if name in seen:
            errors.append(f"{path.name}:{lineno}: 重名 {name}（首次出现在第 {seen[name]} 行）")
        else:
            seen[name] = lineno
        if not _type_ok(ret, allow_void=True):
            errors.append(f"{path.name}:{lineno}: 返回类型 {ret!r} 不合法")
        if thread not in THREADS:
            errors.append(f"{path.name}:{lineno}: thread 标记 {thread!r} 不合法（只允许 sync/async）")
        if thread == "async" and ret != "u64":
            errors.append(f"{path.name}:{lineno}: async 函数必须返回 u64 任务句柄（{name} 返回 {ret}）")

        params: list[tuple[str, str]] = []
        if args_raw != "-":
            if not args_raw:
                errors.append(f"{path.name}:{lineno}: args 为空（无参数请写 -）")
            for chunk in args_raw.split(","):
                piece = chunk.strip()
                if ":" not in piece:
                    errors.append(f"{path.name}:{lineno}: 参数 {piece!r} 缺少 name:type")
                    continue
                pname, ptype = (s.strip() for s in piece.split(":", 1))
                if not PARAM_RE.match(pname):
                    errors.append(f"{path.name}:{lineno}: 参数名 {pname!r} 不合法")
                if pname in {p for p, _ in params}:
                    errors.append(f"{path.name}:{lineno}: 参数名重复 {pname}")
                if not _type_ok(ptype, allow_void=False):
                    errors.append(f"{path.name}:{lineno}: 参数 {pname} 的类型 {ptype!r} 不合法")
                params.append((pname, ptype))

        entries.append(Entry(group, name, ret, params, thread, lineno))

    if not MIN_ENTRIES <= len(entries) <= MAX_ENTRIES:
        errors.append(
            f"函数条目数 {len(entries)} 不在 {MIN_ENTRIES}..{MAX_ENTRIES}（约 60）之间"
        )
    if not MIN_LINES <= line_count <= MAX_LINES:
        errors.append(f"文件总行数 {line_count} 不在 {MIN_LINES}..{MAX_LINES} 之间")

    present = {e.group for e in entries}
    for g in GROUPS:
        if g not in present:
            errors.append(f"缺少组 {g}（12 组必须各有代表函数）")
    return entries, line_count, errors


def _dart_type(t: str, native: bool) -> str:
    if t in SCALARS:
        return SCALARS[t][0 if native else 1]
    m = POINTER_RE.match(t)
    assert m is not None, f"未校验的类型 {t!r}"
    target = POINTER_TARGETS[m.group(2)]
    return f"ffi.Pointer<{target}>"


def _dart_signature(e: Entry, native: bool) -> str:
    ret = _dart_type(e.ret, native)
    params = ", ".join(f"{_dart_type(t, native)} {n}" for n, t in e.params)
    return f"{ret} Function({params})"


def render_dart(entries: list[Entry]) -> str:
    """把清单渲染成 dart:ffi 绑定桩。纯函数、确定性：无时间戳、无文件系统顺序。"""
    out: list[str] = [
        "// GENERATED FILE — DO NOT EDIT.",
        f"// Source: {MANIFEST_LABEL} (matia ABI v3 frozen manifest, {len(entries)} functions).",
        "// Regenerate: python3 tools/gen-abi.py --emit-dart <path>",
        "// ignore_for_file: non_constant_identifier_names, camel_case_types",
        "",
        "import 'dart:ffi' as ffi;",
        "",
        "// Opaque C 对象占位：FrameView 的字段布局单独冻结，这里只生成桩。",
        "final class MatiaHandle extends ffi.Opaque {}",
        "",
        "final class FrameView extends ffi.Opaque {}",
        "",
        "class MatiaAbiV3 {",
        "  MatiaAbiV3(this.lib);",
        "",
        "  final ffi.DynamicLibrary lib;",
        "",
    ]
    current_group = None
    for e in entries:
        if e.group != current_group:
            current_group = e.group
            out.append(f"  // ---- {e.group} ----")
            out.append("")
        note = "async：返回 u64 任务句柄，结果经 matia_poll_event 轮询" if e.thread == "async" else "sync"
        out.append(f"  /// `{e.group}` · {note}")
        out.append(
            f"  late final _{e.name} = lib.lookupFunction<{_dart_signature(e, True)}, "
            f"{_dart_signature(e, False)}>('{e.name}');"
        )
        dart_ret = _dart_type(e.ret, False)
        arg_sig = ", ".join(f"{_dart_type(t, False)} {n}" for n, t in e.params)
        arg_names = ", ".join(n for n, _ in e.params)
        if dart_ret == "void":
            out.append(f"  void {e.name}({arg_sig}) {{")
            out.append(f"    _{e.name}({arg_names});")
            out.append("  }")
        else:
            out.append(f"  {dart_ret} {e.name}({arg_sig}) => _{e.name}({arg_names});")
        out.append("")
    out.append("}")
    out.append("")
    return "\n".join(out)


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(
        description="校验 matia ABI v3 函数清单并生成 dart:ffi 绑定桩（确定性、仅标准库）。",
        epilog="退出码：0 通过；1 清单漂移/无法生成；2 用法错误。",
    )
    ap.add_argument("--manifest", type=Path, default=None,
                    help=f"清单路径（默认 {MANIFEST_LABEL}；不存在时回退旧路径）")
    ap.add_argument("--check", action="store_true",
                    help="校验清单一致性及能否生成 dart:ffi 绑定桩")
    ap.add_argument("--emit-dart", nargs="?", const="-", default=None, metavar="PATH",
                    help="生成 dart:ffi 绑定桩；省略 PATH 或写 - 输出到 stdout")
    args = ap.parse_args(argv)
    manifest = args.manifest
    if manifest is None:
        manifest = DEFAULT_MANIFEST
        if not manifest.exists() and LEGACY_MANIFEST.exists():
            manifest = LEGACY_MANIFEST

    # 无动作时默认按 --check 处理，避免“什么都不做也绿”。
    check = args.check or args.emit_dart is None
    entries, line_count, errors = parse_manifest(manifest)

    dart = ""
    if not errors:
        try:
            dart = render_dart(entries)
            if dart.count("lookupFunction<") != len(entries):
                errors.append(
                    f"生成桩的 lookupFunction 数量 {dart.count('lookupFunction<')} != 条目数 {len(entries)}"
                )
        except Exception as exc:  # 生成失败也必须变成非 0，而不是半截桩
            errors.append(f"生成 dart:ffi 绑定桩失败: {exc}")

    if errors:
        for err in errors:
            print(f"❌ {err}", file=sys.stderr)
        print(f"gen-abi: FAIL {len(errors)} 项（{manifest}）", file=sys.stderr)
        return 1

    status = (
        f"gen-abi: OK {len(entries)} 个函数 / {line_count} 行 / {len(GROUPS)} 组，"
        f"dart:ffi 桩 {dart.count('lookupFunction<')} 个（{manifest}）"
    )

    if args.emit_dart is not None:
        if args.emit_dart == "-":
            sys.stdout.write(dart)
            if check:
                print(status, file=sys.stderr)
        else:
            target = Path(args.emit_dart)
            target.write_text(dart, encoding="utf-8")
            print(f"{status} -> {target}")
    elif check:
        print(status)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
