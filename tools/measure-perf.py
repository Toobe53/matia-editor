#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""S-07 性能测量装置：把「语料 + matia-cli」变成一个可判红绿的 JSON 测量结果。

依据：
  - `docs/dev/spec-gaps.md` **S-07**（D-20 裁决：语料 **≥1500 字形/页**；
    单形态导出 **≤30 ms/页**；翻页 **≤50 ms**）；
  - `docs/dev/work-split.md` **T-032 / T-056**（测量口径与密度下限）；
  - `docs/dev/perf-measurement.md`（本装置的口径、降级路径与负控制说明）。

## 判据（本脚本自己实现的只有一条硬门）

| 项 | 判据 | 行为 |
|---|---|---|
| 语料密度 | `glyphs ÷ pages ≥ 1500`（D-20） | **硬门**：低于下限 → **exit 1**，不许判绿 |
| 导出/翻页耗时 | 30 ms/页 / 50 ms（D-20，**仅供参考**） | `report`/`warn` 输出，**不阻断**；门禁接入待 T-032/T-056 |

为什么密度必须是硬门：`matia bench` 的合成语料只有约 637 字形/页，在稀疏语料上
30 ms/页 可以永远绿——"页"这个分母不钉死，预算就是橡皮图章（S-07 原文）。

## 降级口径（CLI 现状，`matia-cli --help` 实测）

matia-cli 现有子命令：
  `build` / `dump-doc` / `verify` / `bench-check` / `lines` / `typeset` / `bench` / `gates`

- **没有**"_layout-only（排版-only）_ 入口"能读任意语料：
  - `bench` 只测**自合成稀疏语料**（约 637 字形/页），不接受 `--corpus`；
  - `build` = 解析 + 排版 + **单形态 PDF 导出**；
  - `typeset` = 一次排版 + **PDF/HTML/SVG 三份导出 + 写盘**。

所以本脚本如实记录**两个不同口径**，并在 JSON 里用 `*_scope` 字段标注：
  - `layout_ms_per_page`：当前降级为 `typeset` 墙钟 ÷ 页数——**含三份导出与写盘**。
    不是纯排版时间；纯排版要等 `matia bench --corpus`（T-032/T-056 的 `page-layout` 行）。
  - `export_pdf_ms_per_page`：`build` 墙钟 ÷ 页数——排版 + **仅 PDF** 一次导出
    （三形态里唯一能单独测的；仍不含"只导出不排版"的入口）。
  - `render_ms_per_page`：**无逐页渲染入口** → 记 `null` + `render_scope` 说明。
    matia-desktop 的 `--smoke-test` 能光栅化 1 页但需要另外编译桌面壳，本脚本不隐式
    依赖它；`docs/dev/perf-measurement.md` 写了怎么手工补这个数。

## 用法

    python3 tools/measure-perf.py --matia target/debug/matia-cli \\
        --corpus out/perf-corpus/lesson-20p.txt

    # 机器可读 JSON 写到文件（stdout 仍然打印同一份 JSON）
    python3 tools/measure-perf.py --matia ... --corpus ... --out out/perf/report.json

退出码：0 绿（密度达标；耗时只报告） / 1 红（密度不足或测量失败） / 2 用法/前置条件错误。
"""

import argparse
import hashlib
import json
import os
import platform
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
import zipfile

#: 仓库根（tools/ 的上一级）。默认字体、默认产物的相对路径都相对它解析。
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

#: D-20 硬门：语料字形密度下限（字形/页）。**不许改**（改阈值需 ADR-0012）。
DENSITY_MIN = 1500

#: D-20 参考阈值（report/warn only；门禁接入待 T-032/T-056）。
EXPORT_MS_PER_PAGE_LIMIT = 30
PAGE_FLIP_MS_PER_PAGE_LIMIT = 50
#: budget.rs PAGE_LAYOUT（排版 30 ms/页，PRD §23.1 / 产品边界 §4.3）——同样只报告。
LAYOUT_MS_PER_PAGE_LIMIT = 30

EXIT_OK = 0
EXIT_RED = 1
EXIT_USAGE = 2

#: 外部命令超时（秒）。20 页 typeset 实测 <1s，给足冷启动余量。
CMD_TIMEOUT = 600

DEFAULT_FONT = os.path.join(ROOT, "assets/fonts/SourceHanSerifSC-Regular.otf")

RE_TYPESET = re.compile(r"排版完成：(\d+)\s*页\s*/\s*(\d+)\s*块\s*/\s*(\d+)\s*个字形")
RE_BUILD = re.compile(r"已导出 .*?（(\d+)\s*页\s*/\s*(\d+)\s*块\s*/\s*(\d+)\s*字形\s*/\s*(\d+)\s*字节）")
RE_BENCH = re.compile(r"page-layout\s+实测\s+(\d+)\s*ms\s*/\s*上限\s+(\d+)\s*ms")


class MeasureError(Exception):
    """测量失败（子进程红、输出不认识、产物缺失）——exit 1，不静默吞。"""


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def run_cmd(cmd, cwd=None):
    """跑一条命令，返回 (returncode, stdout, stderr, elapsed_ms)。超时也明确失败。"""
    t0 = time.perf_counter()
    try:
        proc = subprocess.run(
            cmd,
            cwd=cwd,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            timeout=CMD_TIMEOUT,
        )
    except FileNotFoundError:
        raise MeasureError("找不到可执行文件：%s" % cmd[0])
    except subprocess.TimeoutExpired:
        raise MeasureError("命令超时（>%ds）：%s" % (CMD_TIMEOUT, " ".join(cmd)))
    elapsed_ms = (time.perf_counter() - t0) * 1000.0
    return (
        proc.returncode,
        proc.stdout.decode("utf-8", "replace"),
        proc.stderr.decode("utf-8", "replace"),
        elapsed_ms,
    )


def sysctl(name, default=None):
    try:
        out = subprocess.run(
            ["sysctl", "-n", name], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=5
        )
        if out.returncode == 0:
            return out.stdout.decode("utf-8", "replace").strip()
    except (OSError, subprocess.TimeoutExpired):
        pass
    return default


def machine_info():
    """机器信息：性能数字必须绑定环境（bench-machine.md 的规矩）。"""
    mem = sysctl("hw.memsize")
    try:
        mem_bytes = int(mem) if mem else None
    except ValueError:
        mem_bytes = None
    cpu = sysctl("machdep.cpu.brand_string") or platform.processor() or None
    try:
        rustc = subprocess.run(
            ["rustc", "--version"], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=10
        ).stdout.decode().strip()
    except (OSError, subprocess.TimeoutExpired):
        rustc = None
    return {
        "hostname": platform.node(),
        "os": platform.platform(),
        "machine_arch": platform.machine(),
        "cpu_brand": cpu,
        "ncpu": int(sysctl("hw.ncpu", "0") or 0) or os.cpu_count(),
        "memsize_bytes": mem_bytes,
        "memsize_gib_round": round(mem_bytes / (1 << 30), 1) if mem_bytes else None,
        "rustc": rustc,
        "python": platform.python_version(),
    }


def check_prereqs(args):
    """前置检查：缺东西就 exit 2 并说清楚怎么装，不许静默降级。"""
    problems = []
    if not os.path.isfile(args.matia):
        problems.append("找不到 --matia 指向的 CLI：%s" % args.matia)
    elif not os.access(args.matia, os.X_OK):
        problems.append("--matia 不可执行：%s" % args.matia)
    if not os.path.isfile(args.corpus):
        problems.append("找不到 --corpus 语料：%s" % args.corpus)
    elif os.path.getsize(args.corpus) == 0:
        problems.append("--corpus 是空文件：%s" % args.corpus)
    if not os.path.isfile(args.font):
        problems.append(
            "找不到字体：%s\n"
            "      跑 bash scripts/bootstrap.sh 拉字体，或显式 --font <otf>" % args.font
        )
    if problems:
        for p in problems:
            print("measure-perf: ❌ " + p, file=sys.stderr)
        return EXIT_USAGE

    help_out = run_cmd([args.matia, "--help"])[1]
    for sub in ("typeset", "build"):
        if sub not in help_out:
            print(
                "measure-perf: ❌ 这个 matia-cli 没有 `%s` 子命令（--help 里找不到），"
                "本脚本的口径依赖它；先确认 CLI 版本（HEAD 提交）" % sub,
                file=sys.stderr,
            )
            return EXIT_USAGE
    return EXIT_OK


def parse_pages_glyphs(stdout, pattern, cmd_desc):
    m = pattern.search(stdout)
    if not m:
        raise MeasureError(
            "%s 的输出里找不到「页数/字形数」（输出格式变了？）。stdout 尾部：\n%s"
            % (cmd_desc, "\n".join(stdout.strip().splitlines()[-5:]))
        )
    return int(m.group(1)), int(m.group(3))


def pdf_pages(path):
    """用 pdfinfo 独立复核页数（不信任引擎自己报的数）。缺 pdfinfo 时返回 None。"""
    if not shutil.which("pdfinfo"):
        return None
    try:
        out = subprocess.run(
            ["pdfinfo", path], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=30
        ).stdout.decode("utf-8", "replace")
    except (OSError, subprocess.TimeoutExpired):
        return None
    m = re.search(r"^Pages:\s+(\d+)$", out, re.M)
    return int(m.group(1)) if m else None


def measure_typeset(args, tmpdir, runs):
    """`matia typeset` 口径：一次排版 + PDF/HTML/SVG 导出 + 写盘（降级口径）。"""
    outdir = os.path.join(tmpdir, "typeset")
    samples = []
    pages = glyphs = None
    pdf = None
    for i in range(runs):
        rc, out, err, ms = run_cmd(
            [args.matia, "typeset", args.corpus, "--font", args.font, "--outdir", outdir]
        )
        if rc != 0:
            raise MeasureError(
                "matia typeset 失败（exit %d）：\n%s" % (rc, "\n".join(err.strip().splitlines()[-8:]))
            )
        p, g = parse_pages_glyphs(out, RE_TYPESET, "matia typeset")
        if pages is None:
            pages, glyphs = p, g
        elif (p, g) != (pages, glyphs):
            raise MeasureError(
                "matia typeset 各轮结果不一致：第 1 轮 %d 页/%d 字形，第 %d 轮 %d 页/%d 字形"
                "（排版不确定 → 测量无效）" % (pages, glyphs, i + 1, p, g)
            )
        pdf = os.path.join(outdir, os.path.splitext(os.path.basename(args.corpus))[0] + ".pdf")
        if not os.path.isfile(pdf) or os.path.getsize(pdf) == 0:
            raise MeasureError("matia typeset 没写出非空 PDF：%s" % pdf)
        samples.append(ms)
    got = pdf_pages(pdf)
    if got is not None and got != pages:
        raise MeasureError(
            "PDF 实际页数（pdfinfo=%d）≠ 引擎报告页数（%d）：密度分母不可信" % (got, pages)
        )
    return {
        "runs": runs,
        "samples_ms": [round(s, 2) for s in samples],
        "median_total_ms": round(statistics.median(samples), 2),
        "ms_per_page": round(statistics.median(samples) / pages, 2),
        "pages": pages,
        "glyphs": glyphs,
        "pdf_bytes": os.path.getsize(pdf),
        "pdf_pages_pdfinfo": got,
    }


def write_mta(corpus_text, path):
    """把 typeset 语料（`paragraphs_from_text` 口径）写成 .mta 容器，供 `matia build` 用。

    格式与 `bench/a10-minimal/make_book.py` 逐字节同源（format_version 3，
    manifest 不声明 features_required——本版本支持集为空，声明了会被特性门拒绝）。
    只写进临时目录，**不落仓库**。
    """
    blocks = []
    for para in corpus_text.split("\n\n"):
        t = para.strip()
        if not t:
            continue
        blocks.append(t)

    def esc(s):
        return s.replace("\\", "\\\\").replace("\t", "\\t").replace("\n", "\\n")

    nodes = []
    nodes.append(("doc-0001", "Document", "-", "0", ""))
    for i, block in enumerate(blocks):
        if block.startswith("# "):
            kind, text = "Heading", block[2:].strip()
            nid = "h-%04d" % (i + 1)
        else:
            kind, text = "Paragraph", block
            nid = "par-%04d" % (i + 1)
        # 父节点字段是**节点下标**（根 = 0），不是节点 id——见 doc::Tree::from_canonical。
        nodes.append((nid, kind, "0", "0", text))
    canonical = "format_version\t3\n" + "".join(
        "%s\t%s\t%s\t%s\t%s\n" % (i, k, p, u, esc(t)) for (i, k, p, u, t) in nodes
    )
    manifest = json.dumps(
        {
            "format_version": 3,
            "engine_version": "0.1.0",
            "created": "2026-12-13T00:00:00Z",
            "modified": "2026-12-13T00:00:00Z",
            "title": "S-07 性能语料（measure-perf 临时容器）",
            "author": "measure-perf",
            "template": "jiaofu-a4-math",
            "encrypted": False,
        },
        ensure_ascii=False,
        sort_keys=True,
        indent=2,
    ) + "\n"
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_STORED) as zf:
        info = zipfile.ZipInfo("manifest.json", date_time=(2026, 12, 13, 0, 0, 0))
        info.compress_type = zipfile.ZIP_STORED
        zf.writestr(info, manifest.encode("utf-8"))
        info = zipfile.ZipInfo("content.canonical", date_time=(2026, 12, 13, 0, 0, 0))
        info.compress_type = zipfile.ZIP_STORED
        zf.writestr(info, canonical.encode("utf-8"))


def measure_build(args, tmpdir, runs):
    """`matia build` 口径：解析 + 排版 + 仅 PDF 一次导出（仍是排版+导出合成口径）。"""
    mta = os.path.join(tmpdir, "corpus.mta")
    with open(args.corpus, encoding="utf-8") as f:
        write_mta(f.read(), mta)
    samples = []
    pages = glyphs = pdf_bytes = None
    pdf = os.path.join(tmpdir, "build", "out.pdf")
    for i in range(runs):
        rc, out, err, ms = run_cmd([args.matia, "build", mta, "-o", pdf, "--font", args.font])
        if rc != 0:
            raise MeasureError(
                "matia build 失败（exit %d）：\n%s" % (rc, "\n".join(err.strip().splitlines()[-8:]))
            )
        m = RE_BUILD.search(out)
        if not m:
            raise MeasureError(
                "matia build 的输出里找不到「页数/字形数/字节数」。stdout 尾部：\n%s"
                % "\n".join(out.strip().splitlines()[-5:])
            )
        p, g, b = int(m.group(1)), int(m.group(3)), int(m.group(4))
        if pages is None:
            pages, glyphs, pdf_bytes = p, g, b
        elif (p, g) != (pages, glyphs):
            raise MeasureError("matia build 各轮结果不一致：%d/%d vs %d/%d" % (pages, glyphs, p, g))
        samples.append(ms)
    got = pdf_pages(pdf)
    if got is not None and got != pages:
        raise MeasureError(
            "build 产物 PDF 实际页数（pdfinfo=%d）≠ 引擎报告页数（%d）" % (got, pages)
        )
    return {
        "runs": runs,
        "samples_ms": [round(s, 2) for s in samples],
        "median_total_ms": round(statistics.median(samples), 2),
        "ms_per_page": round(statistics.median(samples) / pages, 2),
        "pages": pages,
        "glyphs": glyphs,
        "pdf_bytes": pdf_bytes,
        "pdf_pages_pdfinfo": got,
    }


def bench_crosscheck(args):
    """`matia bench` 的 layout-only 数（自合成稀疏语料）——只作机器参照，不作 S-07 判据。"""
    try:
        rc, out, err, ms = run_cmd(
            [args.matia, "bench", "--font", args.font, "--size", "100", "--rounds", "3"]
        )
    except MeasureError as e:
        return {"available": False, "note": "跑不起来：%s" % e}
    m = RE_BENCH.search(out)
    if not m:
        return {
            "available": False,
            "note": "输出里找不到 page-layout 行（exit %d）；尾部：%s"
            % (rc, " / ".join(out.strip().splitlines()[-2:])),
        }
    pages = glyphs = None
    mm = re.search(r"测量：(\d+)\s*页\s*/\s*(\d+)\s*字形", out)
    if mm:
        pages, glyphs = int(mm.group(1)), int(mm.group(2))
    return {
        "available": True,
        "layout_only_ms_per_page": int(m.group(1)),
        "limit_ms": int(m.group(2)),
        "exit_code": rc,
        "synthetic_pages": pages,
        "synthetic_glyphs": glyphs,
        "synthetic_glyphs_per_page": round(glyphs / pages, 1) if pages and glyphs else None,
        "note": "自合成稀疏语料（约 637 字形/页），layout-only，仅作机器相互参照；"
        "不满足 S-07 密度下限 → 不能当 S-07 判据",
    }


def render_measurement():
    """逐页渲染入口：现状没有。返回 null + 口径说明（不许拿别的数冒充）。"""
    return {
        "render_ms_per_page": None,
        "render_scope": "unavailable",
        "render_note": (
            "matia-cli 没有逐页渲染入口（typeset/build 只导出矢量；bench 只排版）。"
            "可选替代：cargo run -p matia-desktop -- --smoke-test 会光栅化第 1 页并打印 "
            "layout ms / R3 画布 ink，但那是桌面壳（需单独编译），本脚本不隐式依赖。"
            "详见 docs/dev/perf-measurement.md §5「已知局限」。"
        ),
    }


def human_summary(report):
    d = report
    print(
        "measure-perf: 语料 %s（%d 页 / %d 字形 → %.1f 字形/页，D-20 下限 %d）"
        % (
            os.path.basename(d["corpus"]["path"]),
            d["pages"],
            d["glyphs"],
            d["glyphs_per_page"],
            DENSITY_MIN,
        ),
        file=sys.stderr,
    )
    print(
        "  layout(typeset 口径, 含三份导出): %.2f ms/页（中位 %.1f ms / %d 页）"
        % (d["layout_ms_per_page"], d["layout"]["median_total_ms"], d["pages"]),
        file=sys.stderr,
    )
    print(
        "  export-pdf(build 口径, 排版+PDF): %.2f ms/页（中位 %.1f ms / %d 页）"
        % (d["export_pdf_ms_per_page"], d["export_pdf"]["median_total_ms"], d["export_pdf"]["pages"]),
        file=sys.stderr,
    )
    print("  render: 无逐页渲染入口（null，见 render_note）", file=sys.stderr)
    verdict = "GREEN" if d["density_ok"] else "RED"
    print(
        "  判定：%s（密度硬门%s；耗时只报告：导出限 %d ms/页、翻页限 %d ms/页，"
        "门禁接入待 T-032/T-056）"
        % (
            verdict,
            "通过" if d["density_ok"] else "不足，必须 exit≠0",
            EXPORT_MS_PER_PAGE_LIMIT,
            PAGE_FLIP_MS_PER_PAGE_LIMIT,
        ),
        file=sys.stderr,
    )


def build_report(args, tmpdir):
    corpus_sha = sha256_file(args.corpus)
    matia_sha = sha256_file(args.matia)
    ts = measure_typeset(args, tmpdir, args.runs)
    build = measure_build(args, tmpdir, args.runs)
    if ts["pages"] != build["pages"] or ts["glyphs"] != build["glyphs"]:
        raise MeasureError(
            "typeset 与 build 两条链的排版结果不一致：typeset %d 页/%d 字形，build %d 页/%d 字形"
            "（同一语料必须排出同一结果，否则口径不可比）"
            % (ts["pages"], ts["glyphs"], build["pages"], build["glyphs"])
        )
    pages = ts["pages"]
    glyphs = ts["glyphs"]
    density = glyphs / pages if pages else 0.0
    density_ok = density >= DENSITY_MIN

    report = {
        "tool": "measure-perf",
        "tool_version": "1",
        "timestamp_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "machine": machine_info(),
        "entry": {
            "matia_cli": os.path.abspath(args.matia),
            "matia_cli_sha256": matia_sha,
        },
        "corpus": {
            "path": os.path.abspath(args.corpus),
            "bytes": os.path.getsize(args.corpus),
            "sha256": corpus_sha,
            "flavor": "dense" if "sparse" not in os.path.basename(args.corpus) else "sparse",
        },
        "font": {"path": os.path.abspath(args.font), "sha256": sha256_file(args.font)},
        "pages": pages,
        "glyphs": glyphs,
        "glyphs_per_page": round(density, 1),
        "density_min_glyphs_per_page": DENSITY_MIN,
        "density_ok": density_ok,
        # ---- 三个耗时口径（键名按任务书；scope 说明真实测量范围）----
        "layout_ms_per_page": ts["ms_per_page"],
        "layout_scope": "DEGRADED: matia typeset wall-clock ÷ pages = 一次排版 + "
        "PDF/HTML/SVG 三份导出 + 写盘；matia-cli 没有 layout-only 入口能读任意语料"
        "（bench 只测自合成稀疏语料，不接受 --corpus）。纯排版口径待 T-032/T-056 的 "
        "`matia bench --corpus`。",
        "layout": ts,
        "export_pdf_ms_per_page": build["ms_per_page"],
        "export_pdf_scope": "matia build wall-clock ÷ pages = 解析 + 排版 + 仅 PDF 一次导出"
        "（含排版的合成口径；CLI 没有 export-only 入口）。",
        "export_pdf": build,
        **render_measurement(),
        "synthetic_layout_only": bench_crosscheck(args),
        "thresholds": {
            "density_min_glyphs_per_page": {
                "value": DENSITY_MIN,
                "source": "D-20 / docs/dev/spec-gaps.md S-07",
                "enforcement": "hard (exit≠0)",
            },
            "export_ms_per_page": {
                "value": EXPORT_MS_PER_PAGE_LIMIT,
                "source": "D-20（单形态导出 ≤30 ms/页）",
                "enforcement": "report-only：门禁接入待 T-032/T-056，本脚本不阻断",
            },
            "layout_ms_per_page": {
                "value": LAYOUT_MS_PER_PAGE_LIMIT,
                "source": "budget.rs PAGE_LAYOUT / PRD §23.1；D-20 同值 30 ms/页",
                "enforcement": "report-only：门禁接入待 T-032/T-056，本脚本不阻断",
            },
            "page_flip_ms_per_page": {
                "value": PAGE_FLIP_MS_PER_PAGE_LIMIT,
                "source": "D-20（翻页 ≤50 ms；egui 内部计时 100 次中位数）",
                "enforcement": "report-only：本装置无逐页渲染入口，render_ms_per_page=null",
            },
        },
        "verdicts": {
            "density": "pass" if density_ok else "fail",
            # 数值只报告；note 明确写"不阻断"
            "layout_report": "pass" if ts["ms_per_page"] <= LAYOUT_MS_PER_PAGE_LIMIT else "warn",
            "export_pdf_report": (
                "pass" if build["ms_per_page"] <= EXPORT_MS_PER_PAGE_LIMIT else "warn"
            ),
            "gate": "density-only（耗时门禁接入待 T-032/T-056，本脚本不阻断）",
        },
        "exit_code": EXIT_OK if density_ok else EXIT_RED,
    }
    return report


def main(argv):
    ap = argparse.ArgumentParser(
        description="S-07 性能测量：语料密度硬门（≥1500 字形/页，D-20）+ 耗时报告"
    )
    ap.add_argument("--matia", required=True, help="matia-cli 可执行文件路径")
    ap.add_argument("--corpus", required=True, help="性能语料 .txt（bench/perf-corpus/gen.py 产物）")
    ap.add_argument("--font", default=DEFAULT_FONT, help="字体 .otf（默认仓内思源宋体）")
    ap.add_argument("--runs", type=int, default=3, help="每种口径重复轮数，取中位数（默认 3）")
    ap.add_argument("--out", default=None, help="把 JSON 写到该文件（stdout 仍打印）")
    ap.add_argument("--keep", action="store_true", help="保留临时目录（排障用，打印路径）")
    args = ap.parse_args(argv)
    if args.runs < 1:
        ap.error("--runs 必须 ≥ 1")
    args.font = os.path.abspath(os.path.expanduser(args.font))

    rc = check_prereqs(args)
    if rc != EXIT_OK:
        return rc

    tmpdir = tempfile.mkdtemp(prefix="matia-measure-perf-")
    try:
        try:
            report = build_report(args, tmpdir)
        except MeasureError as e:
            print("measure-perf: ❌ 测量失败：%s" % e, file=sys.stderr)
            err = {
                "tool": "measure-perf",
                "ok": False,
                "error": str(e),
                "timestamp_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
            }
            print(json.dumps(err, ensure_ascii=False, indent=2))
            return EXIT_RED
        human_summary(report)
        payload = json.dumps(report, ensure_ascii=False, indent=2)
        if args.out:
            os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
            with open(args.out, "w", encoding="utf-8", newline="\n") as f:
                f.write(payload + "\n")
        print(payload)
        return report["exit_code"]
    finally:
        if args.keep:
            print("measure-perf: 临时目录保留在 %s" % tmpdir, file=sys.stderr)
        else:
            shutil.rmtree(tmpdir, ignore_errors=True)


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
