# Matia 产品开发文档 v1.0

 > 版本：v1.3　日期：2026-12-12
> 定位：**工程执行手册**。PRD 回答"做什么"，本文回答"怎么建"。
> 决策：**35 条工程决策（〔ED01〕–〔ED35〕）**，全部由项目所有者拍板。
> 上游：《Matia-产品需求文档 v2.0》（28 章 / 55 条决策 / **140 人月**）

> **⚠️ 2026-12-14 第二批转向（最新，与本文冲突时以本节为准）**：技术栈由"全 Rust + egui"改为
> **Rust 内核 + Flutter 单壳**（ADR-0025）；内核服务化五域（ADR-0026）；插件能力模型（ADR-0027）。
> 受影响的本文内容：§1〔ED01〕/〔ED03〕技术栈、§10 模块契约（新增 graphics/image/anim/kernel/abi crate）、
> §12 扩展点（插件五域能力）、§22 导出器（三产物不变）、§26 性能预算（新增图形/动画预算）、
> §30 版本矩阵（ABI v3）。**工程决策 ED01–ED35 的"纪律"部分继续有效**（确定性、H1–H4、
> 依赖方向、质量红线）；只把"壳用什么"换成 Flutter。最新设计以三篇 ADR 与
> `docs/dev/flutter-shell-spec.md` / `docs/dev/kernel-architecture.md` / `docs/dev/plugin-capability-model.md` 为准。
>
> **D-23 补充（2026-12-14，与上文同等效力）**：手机小屏**只读预览**（D-23.2）；插件**全平台能力对等 65 方法**、
> 重活宿主 RPC（D-23.6）；动画 **Flash 式开放规范** `docs/dev/mta-animation-spec.md`（D-23.5）；
> 插件可定义**素材库/属性/约束** `docs/dev/asset-library-spec.md`（D-23.4）；图像引擎补完善、
> 默认 UI 只暴露插图处理（D-23.3）；交付顺序**先桌面 → 移动 → 鸿蒙**（D-23.8）。

## 变更记录

| 版本 | 变更 | 依据 |
|---|---|---|
| v1.3 | 增补 §26–§32（模块契约 / 扩展点 / 错误码 / 性能预算 / 版本矩阵 / 增量重排 / 接口稳定性） |
| v1.2 | 增补 §21–§25（交付切片 / 导出器接口 / 布局两 pass / 契约测试 / 范围冻结）；来源 `docs/dev/architecture-review-2026-12.md` |
| v1.1 | 架构审计后修正 18 条（〔ED18〕–〔ED35〕）：崩溃策略、面板输入、多窗口模型、三端一致性判据、差分测试范围、开源流程、覆盖率门形态、基线环境、性能门形态、排期缓冲、NAPI 所有权、移动端渲染、回归用例强制、真稿保密、符号归档、格式语料库、签名策略 | `Matia-架构审计记录.md` |
| v1.0 | 首版（17 条决策 + 18 章） | — |

---

## 0. 与 PRD 的分工

| | PRD v2.0 | 开发文档 v1.0 |
|---|---|---|
| 回答 | 做什么（功能、验收、范围） | 怎么建（仓库、流水线、质量门、协作） |
| 读者 | 你、未来工程师 | 你、接手的人、外包方（本文可整份外发） |
| 变更触发 | 需求变 | 流程变 |

**维护规则**：本文只写"流程与工程约束"。任何功能规格改动只改 PRD；本文引用 PRD 章节号，不复制内容。

---

## 1. 十七条工程决策

| # | 决策点 | 选择 | 硬约束 |
|---|---|---|---|
| 〔ED01〕 | 仓库形态 | **单仓 monorepo** | core/presenter/4 壳/测试/模板同 workspace；core 到 M3 才发 crates.io |
| 〔ED02〕 | 分支模型 | **主干开发 + release/mX** | main 常绿；功能分支 ≤ 3 天；无 develop |
| 〔ED03〕 | CI 平台 | **全用 GitHub Actions** | 桌面矩阵 + ubuntu 装 DevEco 构鸿蒙；不买机器 |
| 〔ED04〕 | 测试结构 | **金字塔 6:3:1 + 视觉回归** | 单元 60 / 集成 30 / E2E 10 |
| 〔ED05〕 | AI 边界 | **AI 全面写，人 review** | 安全网必须全在自动化门上（§7） |
| 〔ED06〕 | 发布方式 | **手动下载安装包**（M1–M2） | 不做自动更新、不上商店 |
| 〔ED07〕 | 基线审批 | **只能人工批准** | 视觉基准入库需签名 + sha256；AI 只能产出候选基线 |
| 〔ED08〕 | 覆盖率门槛 | **引擎 85% / 其他 70%** | 低于阈值阻断合入 |
| 〔ED09〕 | 任务管理 | **GitHub Issues + Projects** | 先开工单；PR 必须 `fix #ID` |
| 〔ED10〕 | 技术文档 | **ADR + rustdoc** | 关键决策一份 ADR；公开 API 必写 doc comment |
| 〔ED11〕 | 外包 | **不外包，全自己做** | 文档只写"单人可达路径" |
| 〔ED12〕 | 鸿蒙环境 | **先模拟器** | M3 用模拟器开发；真机门槛见 〔ED17〕 |
| 〔ED13〕 | AI 追溯 | **不追溯** | 放弃"谁写的"，改用三重客观门（§7.1） |
| 〔ED14〕 | 算法真值 | **xelatex 差分测试** | 只在测试里调 TeX，不进产品（不违反 PRD 铁律 6） |
| 〔ED15〕 | 开发节奏 | **日构建 + 周计划/周回顾** | 每夜构建，周五回顾 + 周构建 |
| 〔ED16〕 | 依赖升级 | **月度批量 + 安全当天** | 每月第一个周一；cargo-audit 高危当天修 |
| 〔ED17〕 | 鸿蒙真机 | **先云真机，M4 再买** | 真机到位后才做鸿蒙一致性验收 |
| 〔ED18〕 | 崩溃策略 | **unwind + 分离调试符号**（废弃 `panic="abort"`） | 崩溃前必须来得及写 autosave；日志必须能还原函数名 |
| 〔ED19〕 | 面板文本输入 | 仅三处用**原生控件**（文件名/查找替换/属性数值框），其余面板不提供自由文本 | egui 文本控件对中文 IME 支持不足 |
| 〔ED20〕 | 多窗口 | **每窗口独立 presenter 实例** | 隔离彻底，代价是资源要显式共享（见 ED24） |
| 〔ED21〕 | 三端一致性判据 | **三比**：布局树逐字节 + PDF 文本层坐标 + 整页像素 | hash 相同不能证明 PDF 相同 |
| 〔ED22〕 | 差分测试范围 | **只比"应一样"的部分**（纯西文/纯汉字无标点）+ 不变量验差异 | 与 ctex 全量对齐会抹掉核心卖点 |
| 〔ED23〕 | 开源流程 | **真开公开仓库**（主仓定时镜像 core） | 私有仓里的"开源"不存在 |
| 〔ED24〕 | 多窗口资源 | **单进程多窗口 + 共享缓存池**（字体/GPU/AI key/最近文件共享；文档/撤销栈/视口独立） | 否则字体缓存与 GPU 上下文多份，内存翻倍 |
| 〔ED25〕 | 覆盖率 | **"必须验证清单"**取代行覆盖率门；行覆盖只作趋势参考 | AI 全写下，行覆盖必然被"假测试"刷绿 |
| 〔ED26〕 | 视觉基线环境 | **固定 Docker 镜像**生成与校验基线 | 跨平台 poppler 渲染本就有像素差 |
| 〔ED27〕 | 性能门 | **绝对阈值 + 趋势报告**（不做相对劣化阻断） | 干净 CI runner 上不存在 `--baseline main` |
| 〔ED28〕 | 排期 | **+40% 缓冲 = 140 人月**，各 M 验收日后移 | 自研引擎返工率 30–50% |
| 〔ED29〕 | NAPI 帧数据 | **双缓冲 + 显式归还** | 所有权不清 = FFI 事故 |
| 〔ED30〕 | 移动端渲染 | **只渲染当前页 + 下一页**，字形图集 ≤32MB + LRU | PRD 要求手机 ≤500MB |
| 〔ED31〕 | Bug 回归 | **sev:1/2 必须附回归用例**才允许关闭 | 同一排版 bug 反复出现是本项目最大浪费 |
| 〔ED32〕 | 真实稿件 | **仓里只放脱敏仿稿**，客户真稿永不进 git | 公开仓 + 客户稿 = 版权事故 |
| 〔ED33〕 | 崩溃日志与符号 | 本地日志 + **符号归档私有存储**（不进仓） | 分离符号后需要还原入口 |
| 〔ED34〕 | 格式语料库 | 每个 `format_version` 存 3 个样本进 `bench/corpus/` | 无样本无法验证向后兼容 |
| 〔ED35〕 | 签名公证 | **M1–M2 不签名不公证**，发布页写"右键→打开" | Windows EV 证书需企业资质 |

### 1.1 三条冲突与缓解（必须执行，不许糊）

**冲突 A：〔ED05〕（AI 全写）+ 〔ED13〕（不追溯）**
没有"谁写的"可追责。**替代方案是三道客观门**（v1.1 已按审计结论更换形态）：
1. **差分测试**（〔ED14〕〔ED22〕）：只比"应一样"的部分，差异部分用不变量验；
2. **基线人工审批 + 固定镜像**（〔ED07〕〔ED26〕）：基准由你签字入库，且在钉死版本的 Docker 内生成；
3. **必须验证清单**（〔ED25〕，取代原"覆盖率 85%"）：每个 module 的"必须验证的不变量"全部有对应测试名。

> 铁律：**在没有追溯的前提下，任何"AI 说改好了"都不算数，只有这三道门绿灯才算数。**

**冲突 B：〔ED12〕（先模拟器）+ 〔ED17〕（M4 才买真机）**
模拟器测不出：输入法候选窗、EGL surface 行为、多窗口。**缓解**：M3 阶段三端一致性验收只对桌面成立；鸿蒙一致性验收整体推到 M4 真机到位后，M3 只做两条冒烟（能画第一帧 + 能输入中文）。

**冲突 C：〔ED11〕（不外包）+ 140 人月 + 24 个月资金**
每完成一个 M，必须回看 PRD §26.3 裁剪方案；触发即裁剪，不申请延期。

---

## 2. 仓库与目录结构

```
matia/                                  # 单仓 monorepo（〔ED01〕）
├── Cargo.toml                          # workspace 根
├── rust-toolchain.toml                 # 钉死 Rust 版本（见 §4.3）
├── .cargo/config.toml                  # 目标三元组与构建别名
├── .github/
│   ├── workflows/{ci,visual,ohos,fuzz,nightly}.yml
│   ├── ISSUE_TEMPLATE/{task,bug,adr}.yml
│   └── pull_request_template.md
├── crates/
│   ├── matia-core/                     # 开源 Apache-2.0（〔ED01〕）
│   │   ├── src/{font,line,page,doc,render,verify}/
│   │   └── benches/
│   ├── matia-presenter/                # 闭源：命令/工作区/撤销/AI patch
│   ├── matia-ffi/                      # C ABI + NAPI 导出
│   ├── matia-cli/                      # matia build / verify（M1 验收工具）
│   └── matia-i18n/                     # 五语言文案（ED 见 PRD §20）
├── shells/
│   ├── shell-desktop/                  # eframe + muda + rfd
│   ├── shell-ohos/                     # ArkTS 工程 + eframe-ohos 后端
│   ├── shell-android/
│   └── shell-ios/
├── templates/                          # .mtat 模板（T1–T10）
├── rules/                              # GB/T 7714 / GB/T 9704 规则库
├── assets/fonts/                       # OFL 字体（思源/霞鹜/Noto）
├── bench/
│   ├── b1-stress-book/                 # B1 压力书
│   ├── b3-govdoc/ b3-thesis/           # B3 国标与学位论文
│   └── oracle/                         # xelatex 差分测试用 .tex（〔ED14〕）
├── baselines/                          # 视觉回归基准（人工批准，〔ED07〕）
│   ├── desktop/{b1,b2,b3}/
│   └── MANIFEST.sha256                 # 基线签名清单
├── docs/
│   ├── adr/                            # 架构决策记录（〔ED10〕）
│   ├── mta-spec.md                     # .mta 格式规范（公开）
│   └── dev/{test-strategy,ci,ai-workflow}.md
└── tools/
    ├── bless-baseline.sh               # 人工批准基线（〔ED07〕）
    ├── diff-xelatex.sh                 # 差分测试（〔ED14〕）
    └── check-coverage.sh               # 覆盖率门（〔ED08〕）
```

**目录规则**：
1. `crates/matia-core` 是唯一可被外部依赖的 crate；其余 `publish = false`。
2. `shells/*` 禁止出现文档模型与布局逻辑（PRD 铁律 A1）。
3. `baselines/` 只能通过 `tools/bless-baseline.sh` 修改（CI 会校验 MANIFEST.sha256）。

---

## 3. 分支与提交规范（〔ED02〕）

### 3.1 分支

| 分支 | 用途 | 生命周期 |
|---|---|---|
| `main` | 常绿，可随时构建 | 永久 |
| `feat/<slug>` | 单个功能或修复 | ≤ 3 天，超过必须拆分 |
| `release/mX` | 里程碑冻结 | M 结束即归档 |
| `hotfix/<slug>` | 仅修已发布版本的严重缺陷 | 从 release 拉，修完回并 main |

**规则**：main 必须经 PR 合入，禁止直推（单人开发也一样——因为 AI 会大段改代码，你需要"先在分支上验证再合入"的机会）。

### 3.2 提交信息

```
<type>(<scope>): <subject>

<body 可选：为什么这么改，而不是怎么改（怎么改看 diff）>

fix #123
```

- `type` ∈ `feat|fix|docs|test|refactor|perf|chore|bench`
- `scope` ∈ `core.font|core.line|core.page|core.doc|core.render|presenter|ffi|cli|shell.desktop|shell.ohos|i18n|ci|docs`
- **不要求**标注 AI 生成（〔ED13〕），但 body 里必须写"改了哪个不变量"（见 §9.3）

### 3.3 PR 检查单（模板见附录 C）

合并前必须在 PR 描述里逐项勾选：
```
- [ ] 关联 issue（fix #N）
- [ ] 8 道质量门全绿（§7）
- [ ] 新增/修改行为有对应测试
- [ ] 若改了排版输出：附上 B1 第 N 页的 before/after 截图
- [ ] 若改了公开 API：更新 rustdoc + 必要时写 ADR
- [ ] 若改了依赖：附 cargo-deny 结果
```

---

## 4. 构建体系

### 4.1 workspace 关键配置

```toml
# Cargo.toml（根）
[workspace]
resolver = "2"
members = ["crates/*", "shells/shell-desktop"]

[workspace.package]
version = "0.1.0"
edition = "2021"
license = "Apache-2.0"
rust-version = "1.83"

[workspace.dependencies]
serde = { version = "1", features = ["derive"] }
serde_json = { version = "1", features = ["preserve_order"] }
zip = "2"
tracing = "0.1"

[profile.release]
lto = "thin"
codegen-units = 1
# 〔ED18〕不再 panic=abort：PRD §23.2 要求崩溃前能写 autosave，§25.7 要求日志含调用栈
panic = "unwind"
debug = "line-tables-only"      # 保留行号表，构建后 objcopy 抽出 .debug 侧面文件
strip = "none"

[profile.bench]
inherits = "release"
debug = true
```

### 4.2 Feature 开关（编译期裁剪，控制安装包体积）

| feature | 作用 | 默认 |
|---|---|---|
| `export-pdf` | PDF 导出 | on |
| `export-docx` | Word 导出 | on |
| `export-pptx` | PPT 导出 | on |
| `export-epub` | EPUB 导出 | on |
| `export-html` | 单文件 HTML | on |
| `ai` | AI/MCP 层 | on |
| `latex-import` | LaTeX 模板转译 | off（M3 起开） |
| `fonts-bundled` | 内置字体（否则用系统字体） | on |

### 4.3 工具链钉死

```toml
# rust-toolchain.toml
[toolchain]
channel = "1.83.0"          # 固定版本，升级走 〔ED16〕 月度窗口
components = ["rustfmt", "clippy", "llvm-tools-preview"]
targets = ["aarch64-apple-darwin", "x86_64-apple-darwin",
           "x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu",
           "loongarch64-unknown-linux-gnu"]
```

### 4.4 构建别名

```toml
# .cargo/config.toml
[alias]
b1  = "run -p matia-cli -- build bench/b1-stress-book/book.mta -o out/b1.pdf"
chk = "fmt --all --check"
lint = "clippy --workspace --all-targets -- -D warnings"
cov = "llvm-cov --workspace --summary-only"

[target.aarch64-unknown-linux-ohos]
rustflags = ["-C", "link-arg=-lhilog_ndk.z"]
```

---

## 5. CI 流水线（〔ED03〕）

### 5.1 `ci.yml`（桌面矩阵，可直用）

```yaml
name: ci
on:
  push: { branches: [main, 'release/**'] }
  pull_request: { branches: [main] }

jobs:
  lint:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@1.83.0
        with: { components: rustfmt, clippy }
      - run: cargo fmt --all --check
      - run: cargo clippy --workspace --all-targets -- -D warnings
      - run: cargo deny check licenses advisories bans

  test:
    strategy:
      fail-fast: false
      matrix:
        os: [ubuntu-latest, macos-14, windows-latest]
    runs-on: ${{ matrix.os }}
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@1.83.0
      - uses: Swatinem/rust-cache@v2
      - run: cargo test --workspace --all-features
      - name: coverage gate
        if: matrix.os == 'ubuntu-latest'
        run: |
          cargo install cargo-llvm-cov --locked
          cargo llvm-cov --workspace --lcov --output-path lcov.info
          ./tools/check-coverage.sh lcov.info
      - uses: actions/upload-artifact@v4
        if: failure()
        with: { name: test-logs-${{ matrix.os }}, path: target/debug/**/*.log }
```

### 5.2 `visual.yml`（视觉回归 + 差分测试）

```yaml
name: visual
on:
  pull_request:
  schedule: [{ cron: '0 18 * * *' }]   # 每夜（北京时间 02:00）

jobs:
  golden:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@1.83.0
      - name: install tex oracle
        run: sudo apt-get update && sudo apt-get install -y texlive-xetex texlive-lang-chinese poppler-utils
      - name: build B1
        run: cargo run -p matia-cli -- build bench/b1-stress-book/book.mta -o out/b1.pdf
      - name: rasterize
        run: pdftoppm -gray -r 100 out/b1.pdf out/b1   # 必须是灰度 PGM：pixel-diff 只读 P5
      - name: compare with baselines
        run: |
          # 两条正交判据（ADR-0020）：几何（墨迹包围盒 ≤1px）+ 视觉（σ=3 模糊后 |Δ|>32 占比 ≤0.05%）
          python3 tools/pixel-diff.py out/b1 baselines/desktop/b1 \
            --geom-tol 1 --blur-sigma 3 --blur-radius 9 --pix-tol 32 --vis-ratio 0.0005
      - name: xelatex differential test
        run: ./tools/diff-xelatex.sh bench/oracle/stress.tex out/b1.pdf
      - name: verify baseline manifest untouched
        run: sha256sum -c baselines/MANIFEST.sha256
```

**关键**：最后一步 `sha256sum -c baselines/MANIFEST.sha256` —— 任何人（包括 AI）改了 `baselines/` 而没走人工批准流程，CI 立刻红（〔ED07〕 的强制点）。

### 5.3 `ohos.yml`（鸿蒙构建）

```yaml
name: ohos
on:
  push: { branches: ['release/**'] }
  workflow_dispatch:

jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - name: setup DevEco SDK
        run: |
          echo "DEVECO_SDK_HOME=$HOME/ohos-sdk" >> $GITHUB_ENV
          ./tools/fetch-ohos-sdk.sh "${{ secrets.OHOS_SDK_URL }}"   # 内网/镜像地址
      - name: rust target
        run: rustup target add aarch64-unknown-linux-ohos
      - name: build native
        run: cargo build -p matia-ffi --target aarch64-unknown-linux-ohos --release
      - name: build hap
        run: |
          cd shells/shell-ohos
          ./hvigorw --mode module -p product=default assembleHap --no-daemon
      - uses: actions/upload-artifact@v4
        with: { name: matia-ohos-hap, path: shells/shell-ohos/entry/build/**/*.hap }
```

> 说明：`tools/fetch-ohos-sdk.sh` 从 `secrets.OHOS_SDK_URL` 拉 SDK 包（SDK 体积大且需授权，不入库）。首次可用手动上传 artifact 做缓存。

### 5.4 `fuzz.yml`（〔ED14〕 之外的安全网）

```yaml
name: fuzz
on: { schedule: [{ cron: '0 20 * * 5' }] }   # 每周五夜跑
jobs:
  fuzz:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@nightly
      - run: cargo install cargo-fuzz --locked
      - run: |
          for t in mta_parse font_parse cls_translate pdf_emit; do
            cargo fuzz run $t -- -max_total_time=1800
          done
```

---

## 6. 测试策略（〔ED04〕）

### 6.1 金字塔

| 层 | 占比 | 内容 | 放在哪 |
|---|---|---|---|
| 单元 | 60% | 断行代价函数、定点数运算、字形定位、序列化、列宽算法、编号重置 | `crates/*/src/**/*_test.rs` |
| 集成 | 30% | 命令执行 → patch → 重排 → 导出；`.mta` 往返；转译器 | `crates/*/tests/` |
| 端到端 | 10% | `matia build` B1/B2/B3；三端一致性骨架 | `tests/e2e/` |
| 视觉回归 | 附加 | 逐页像素比对 + 差分测试 | `baselines/` |

### 6.2 覆盖率：改为"必须验证清单"（〔ED25〕，取代原〔ED08〕行覆盖率门）

**为什么改**：〔ED05〕是"AI 全面写代码"。行覆盖率是最好刷的指标——AI 会被门槛推着写一堆"跑得过但断言为空"的测试。所以 v1.1 把门换成**不可刷的形态**：每个 module 维护 `docs/verify/<module>.md`，列"必须验证的不变量"，CI 校验每条都有同名测试。

```
## line（断行）
- [ ] 禁则字符不出现在行首（test_kinsoku_head_all_chars）
- [ ] 禁则字符不出现在行尾（test_kinsoku_tail_all_chars）
- [ ] 同段落同栏宽两次排版结果相同（test_line_deterministic）
- [ ] 行宽误差 ≤ 0.5%（test_line_width_tolerance）
- [ ] 连续标点总宽 ≤ 1em（test_punct_compress_consecutive）

## page（分页）
- [ ] 孤行阈值 0/1/2 三档行为正确（test_widow_levels）
- [ ] 跨页表格断点前后各 ≥ 2 行（test_table_span_min_rows）
- [ ] 同文档两次排版页数相同（test_paginate_deterministic）
```

**CI 规则**：`tools/check-verify-list.sh` 解析清单里的测试名，去 `cargo test -- --list` 里找；**缺一条即红**。清单本身纳入 review——AI 可提议新增，**不能删除**条目（删条要写 ADR）。行覆盖率保留为周报趋势指标，不再作合入门禁。以下脚本降级为趋势参考：

```bash
#!/usr/bin/env bash
# tools/check-coverage.sh
set -euo pipefail
LCOV="${1:-lcov.info}"
core=$(awk -F: '/^SF:.*crates\/matia-core/{f=1} /^SF:/{if($2 !~ /matia-core/) f=0}
  f&&/^LF:/{lf+=$2} f&&/^LH:/{lh+=$2}
  END{printf "%.2f", (lf?lh*100/lf:0)}' "$LCOV")
other=$(awk -F: '/^SF:/{f=($2 !~ /matia-core/)} f&&/^LF:/{lf+=$2} f&&/^LH:/{lh+=$2}
  END{printf "%.2f", (lf?lh*100/lf:0)}' "$LCOV")
echo "core=$core%  other=$other%"
awk -v c="$core" 'BEGIN{exit !(c<85)}' && { echo "FAIL: core coverage < 85%"; exit 1; }
awk -v o="$other" 'BEGIN{exit !(o<70)}' && { echo "FAIL: other coverage < 70%"; exit 1; }
echo "coverage gate passed"
```

**强制排除清单**（写进 `#[coverage(off)]` 或 llvm-cov ignore）：生成的 FFI 绑定、`main.rs`、`vendor/`、纯数据 const。**不允许**排除业务逻辑——排除项要在 PR 里逐条说明理由。

### 6.3 差分测试（〔ED14〕，替代"追溯"的第一道门）

**目标**：给断行与分页找一个客观的"标准答案"。

```
bench/oracle/stress.tex   （与 B1 压力书内容一致）
  → xelatex 编译 → oracle.pdf
  → 提取：每页内的"行首字符索引序列" + "页首块 ID"
  → 与 matia 的 LayoutResult 对比
  → 输出：断行差异表 / 分页差异表
```

```bash
#!/usr/bin/env bash
# tools/diff-xelatex.sh  <oracle.tex> <matia.pdf>
set -euo pipefail
TEX="$1"; PDF="$2"; TMP=$(mktemp -d)
xelatex -interaction=nonstopmode -output-directory "$TMP" "$TEX" >/dev/null
pdftotext -layout "$TMP/$(basename "${TEX%.tex}").pdf" "$TMP/oracle.txt"
pdftotext -layout "$PDF" "$TMP/matia.txt"
python3 tools/line-diff.py "$TMP/oracle.txt" "$TMP/matia.txt" --max-mismatch 0.02
```

**判定（〔ED22〕收窄范围，原"全量对齐 98%"作废）**：

| 语料 | 比什么 | 通过线 |
|---|---|---|
| `plain-latin.tex`（纯西文） | 每行断点字符索引 | 一致率 ≥ 98% |
| `plain-han.tex`（纯汉字无标点） | 每行断点字符索引 | 一致率 ≥ 98% |
| `typography-probe.tex`（含中文标点/中西混排） | **不比断点**，只比不变量 | 行宽误差 ≤ 0.5%；禁则违规 0；栏高平衡差 ≤ 1 行 |

**为什么**：卖点就是"标点挤压/中西文间距比 ctex 更细"。全量对齐 98% 等于抹平差异化；真做出差异化则该阈值必不达标。**"应一样的"用 TeX 当真值，"故意不同的"用不变量当真值。**

### 6.4 视觉基线审批（〔ED07〕，替代"追溯"的第二道门）

```bash
#!/usr/bin/env bash
# tools/bless-baseline.sh  —— 只有人能跑（CI 不允许调用）
set -euo pipefail
DOC="${1:?usage: bless-baseline.sh b1|b2|b3}"
echo "即将用 out/$DOC 覆盖 baselines/desktop/$DOC，请逐页看图确认"
read -r -p "确认？(yes/no) " ok; [ "$ok" = "yes" ] || exit 1
rsync -a --delete "out/$DOC/" "baselines/desktop/$DOC/"
find "baselines/desktop/$DOC" -type f -name '*.png' -print0 | sort -z \
  | xargs -0 sha256sum > "baselines/MANIFEST.sha256.new"
sed -i.bak "/$DOC/d" baselines/MANIFEST.sha256 || true
cat "baselines/MANIFEST.sha256.new" >> baselines/MANIFEST.sha256
sort -u baselines/MANIFEST.sha256 -o baselines/MANIFEST.sha256
rm -f baselines/MANIFEST.sha256.new baselines/MANIFEST.sha256.bak
echo "已更新基线，请把 baselines/ 与 MANIFEST.sha256 一起提交"
```

**三条硬规则**：
1. AI 可以**生成**候选图到 `out/`，但**不能**写 `baselines/`；
2. CI 用 `sha256sum -c` 校验基线清单，未走人工流程的改动直接失败；
3. 每次审批必须在该 PR 里贴出"变了哪几页、为什么变"；
4. **基线只在固定 Docker 镜像内生成**（〔ED26〕）：`docker/visual/Dockerfile` 钉死 poppler / 字体 / lcms 版本，本地与 CI 用同一镜像；镜像升级 = 重新审批全部基线（在镜像 tag 里记账）。

### 6.5 Fuzz 目标（四类）

| 目标 | 输入语料 | 通过线 |
|---|---|---|
| `mta_parse` | 畸形 zip / 超深嵌套 JSON / 大节点 | 24h 无 panic |
| `font_parse` | 随机字体文件 | 24h 无 panic |
| `cls_translate` | 随机 `.cls`（含恶意构造） | 24h 无 panic |
| `pdf_emit` | 极端文档（10 万节点） | 24h 无 OOM/panic |

---

## 7. 质量门（8 道 + G2b 子项，合入前必须全绿）

| # | 门 | 命令 | 不通过的后果 |
|---|---|---|---|
| G1 | 格式 | `cargo fmt --all --check` | 阻断 |
| G2 | 静态检查 | `cargo clippy --workspace --all-targets -- -D warnings` | 阻断 |
| **G2b** | **项目自有静态规则** | `bash tools/check-code-rules.sh`（禁 `f64` in line/page、禁 `unwrap/expect/panic!/println!` in core、禁 `unsafe`、禁裸 `Box::leak`） | 阻断 |
| G3 | 许可与安全 | `cargo deny check licenses advisories bans` | 阻断 |
| G4 | 单元 + 集成测试 | `cargo test --workspace --all-features` | 阻断 |
| G5 | **必须验证清单** | `./tools/check-verify-list.sh`（清单每条都有同名测试） | 阻断（〔ED25〕） |
| G6 | **差分测试（收窄）** | `./tools/diff-xelatex.sh` × plain-latin / plain-han / typography-probe | 阻断（〔ED14〕〔ED22〕） |
| G7 | **视觉基线未被动过** | Docker 内 `sha256sum -c baselines/MANIFEST.sha256` | 阻断（〔ED07〕〔ED26〕） |
| G8 | 性能绝对阈值 | `matia bench-check`（§12.2 绝对阈值表） | 阻断（〔ED27〕） |

### 7.1 为什么是这三道门（G6/G7/G5）替代"追溯"

因为 〔ED05〕 + 〔ED13〕 放弃了"谁写的"，所以必须有三样东西能独立证明"代码是对的"：

| 门 | 证明什么 | 不能作弊的原因 |
|---|---|---|
| G6 差分 | 断行/断页与 TeX 一致 | 标准答案来自外部（xelatex），不是自己造的 |
| G7 基线 | 版面没偷偷变 | 基线由人签字 + sha256 校验，AI 改不了 |
| G5 验证清单 | 关键不变量都被验过 | 清单条目只增不删，测试名对不上就红（〔ED25〕） |

**铁律**：任何一次"赶进度先跳过 G6/G7"，等于这套流程失效，记一条 ADR 说明风险后再跳过——**必须在 PR 里留下这条 ADR 的链接**。

---

## 8. 代码规范

### 8.1 格式与 lint

```toml
# rustfmt.toml
max_width = 100
edition = "2021"
group_imports = "StdExternalCrate"
imports_granularity = "Module"
```

clippy 额外允许清单（其余一律 `-D warnings`）：`too_many_arguments`、`type_complexity`（排版算法确实需要多参数）。

### 8.2 错误处理边界

| 层 | 用什么 | 规则 |
|---|---|---|
| `matia-core` | `thiserror` 定义具体错误枚举 | **禁止 `unwrap`/`expect`/`panic!`**（测试里可用） |
| `matia-presenter` | `thiserror` + 上下文 | 命令失败返回 `Result<Patch>`，不 panic |
| `shells/*` | `anyhow` 收集上下文 | 顶层统一转成用户可读的 `MT-xxxx`（PRD 附录 D.2） |

**禁止**：`core` 里出现 `println!`（用 `tracing`）；`core` 里出现文件 IO（由上层注入）。

### 8.3 `unsafe` 政策

默认禁止。例外必须：
1. 有 `// SAFETY:` 注释说明前置条件；
2. 有对应 ADR；
3. 有覆盖该路径的测试；
4. 每个 `unsafe` 块必须能在 code review 里被单独指出来。

**允许的例外（仅这些）**：FFI 边界（`matia-ffi`）、SIMD 加速（如将来需要）、OS 系统调用封装（打印/公证）。

### 8.4 定点数（PRD §5.4 的工程落地）

```rust
/// 所有排版长度用 1/1000 pt 的定点整数，禁止浮点（PRD 铁律 A3）。
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Length(pub i32);   // 单位：1/1000 pt

impl Length {
    pub const ZERO: Length = Length(0);
    pub const fn from_pt(pt: i32) -> Self { Length(pt * 1000) }
    pub const fn from_pt_milli(milli: i32) -> Self { Length(milli) }
    pub const fn mm_to_length(mm: i32) -> Self { Length(mm * 2835) }  // 1mm ≈ 2.835pt
    pub fn to_pt_f64(self) -> f64 { self.0 as f64 / 1000.0 }          // 只允许在渲染边界用
}
```

**CI 检查**：`crates/matia-core/src/{line,page}/**` 内出现 `f32`/`f64` 直接失败（G2 的一部分）。

---

## 9. AI 协作工作流（〔ED05〕 + 〔ED13〕）

### 9.1 允许与禁止

| AI 可以做 | AI 不可以做 |
|---|---|
| 写新测试、改测试断言（G5/G6/G7 会验） | 改 `baselines/` 或 `MANIFEST.sha256` |
| 写 UI 与壳层代码 | 改 `tools/bless-baseline.sh` 的确认逻辑 |
| 写导出器、模板、i18n 文案 | 关闭/跳过任何一道质量门 |
| 写文档、ADR 草稿、Issue 拆分 | 修改 `rust-toolchain.toml` 的版本（走 〔ED16〕） |
| 内核算法**草稿**（必须逐行验） | 直接合并内核改动而不附差分测试结果 |

### 9.2 内核草稿规则

`crates/matia-core/src/{font,line,page}/` 的 AI 产出，合并前必须满足：

1. PR 描述里列出**改了哪个不变量**（例："行宽不变量：同一段落在相同栏宽下断点数不变"）
2. 附 G6 差分测试的前后对比（不一致率必须下降或持平）
3. 附 B1 第 N 页的 before/after 截图
4. 若引入新的算法分支（如"孤行控制的第二轮回看"），必须新增对应单元测试，覆盖率不得下降

### 9.3 AI 产出被拒的常见原因（写给自己看）

| 症状 | 真实原因 |
|---|---|
| 测试通过但版面变丑 | 断言写得不够（只断了"能跑"） |
| 大量 `unwrap` / `expect` | 模型倾向"先跑通" |
| 用一个 `f64` 绕开定点数 | 它不懂跨端一致性要求 |
| 改测试让旧断言通过 | **最危险**：这就是 G7 存在的原因 |
| 新增 3000 行工具函数 | 缺上下文，不知道项目已有同类实现 |

### 9.4 每次 AI 任务的 prompt 模板

```
上下文：仓库 matia，PRD v2.0 §X，本次任务 issue #N。
约束：
1. 长度只用 Length（定点 1/1000pt），禁止 f32/f64；
2. core 层禁止 unwrap/expect/println/文件 IO；
3. 改动必须附单元测试；若影响排版输出，说明期望的版面变化；
4. 不要修改 baselines/、tools/bless-baseline.sh、任何 workflow；
5. 完成后回答五个问题（见下）。
```
**五个必答问题**：改了哪个不变量？哪个测试证明它？基线是否需要变（如果需要，说明哪几页）？性能是否劣化？是否需要 ADR？

---

## 10. 模块与接口契约

### 10.1 crate 依赖 DAG（禁止反向依赖）

```
matia-cli ──► matia-core
matia-ffi ──► matia-presenter ──► matia-core
shell-*   ──► matia-ffi（只经 C ABI / NAPI，不直接依赖 presenter）
```

**规则**：`matia-core` 不依赖任何 UI crate；`matia-presenter` 不依赖 `eframe/egui` 的具体版本（只依赖 `egui::RawInput`/`FullOutput` 的数据结构，通过 `matia-core::ui_types` 抽象）。

### 10.2 `matia-core` 公开面（只暴露这些）

```rust
pub struct Engine;
impl Engine {
    pub fn load(bytes: &[u8]) -> Result<Document, LoadError>;
    pub fn layout(&self, doc: &Document, page: &PageSetup) -> Result<LayoutResult, LayoutError>;
    pub fn hit_test(&self, layout: &LayoutResult, point: Point) -> Option<NodeId>;
    pub fn export(&self, layout: &LayoutResult, fmt: ExporterId, opts: &ExportOpts) -> Result<Vec<u8>, ExportError>;
}

pub struct LayoutResult {
    pub pages: Vec<PageLayout>,      // 每页：栏、行、字形、浮动体
    pub deterministic_hash: u64,     // 供三端一致性比对（PRD §27.2 B 表）
}
```

**`deterministic_hash` 已降级为"快速冒烟指标"（〔ED21〕）**：只证明"布局树相同"，**不能**证明 PDF 里字形位置相同（字体子集顺序、栅格化、压缩都会变）。正式判据见 §18.4 三比。

### 10.3 NAPI/FFI 暴露面（鸿蒙与移动端）

```
// 双缓冲帧协议（〔ED29〕）：所有权与生命周期写死，避免 FFI 悬垂指针
matia_open(ptr, len) -> handle
matia_layout(handle) -> status
matia_acquire_frame(handle) -> const FrameView*   // 借出当前可读帧（A 或 B）
matia_present(handle) -> status                   // 提交渲染（壳层调用）
matia_release_frame(handle, const FrameView*)     // 归还；未归还不能写下一帧
matia_input(handle, event_json, len) -> status
matia_export(handle, fmt: u32, path: *const c_char) -> status
matia_free(handle)
```
**规则**：FFI 面只做数据编解码，不含业务判断（PRD 铁律 A1）。

---

## 11. 格式与版本治理

### 11.1 双版本号

| 版本 | 含义 | 谁改 |
|---|---|---|
| 应用版本 `0.x.y` | 功能与缺陷 | 发布时 |
| `format_version`（`.mta`/`.mtat`） | 数据格式 | 只有数据模型变更时 +1 |

### 11.2 迁移器规则

```rust
pub trait Migration { fn from(&self) -> u16; fn to(&self) -> u16; fn apply(&self, doc: &mut Value) -> Result<()>; }
```

1. 每次 `format_version` +1，必须新增一个 `Migration`，且有对应测试（v(n-1) 样例 → v(n) 正确结果）
2. 打开旧文件前先写 `.mta.bak`
3. 引擎至少能读 `当前 - 2`

### 11.3 兼容矩阵（CI 必须跑）

| 用例 | 期望 |
|---|---|
| v1 文档 → 当前引擎 | 自动升级，内容不丢 |
| 当前文档 → 旧引擎（模拟） | 明确拒绝并提示版本 |
| 未知节点类型 | 保留原样、标"不可编辑"、导出时原样写出 |

### 11.3.1 历史格式语料库（〔ED34〕）

`bench/corpus/formats/v<N>/` 每版固定 3 个样本，**永久保留、永不修改**：

| 样本 | 内容 | 用途 |
|---|---|---|
| `empty-v<N>.mta` | 空白文档 | 最简路径 |
| `typical-v<N>.mta` | 10 页典型（标题/表/图/公式/脚注） | 主路径 |
| `extreme-v<N>.mta` | 双栏 + 题库 + 交叉引用 + 大表格 | 复杂路径 |

CI 对每样本跑"打开 → 布局 → 导出 PDF"，任一步失败即红。"至少读 n-2 版本"才有样本可验。

---

## 12. 性能工程

### 12.1 基准套件

| 基准 | 测什么 | 频率 |
|---|---|---|
| `bench/layout` | B1 全量排版耗时、内存峰值 | 每次 PR（criterion） |
| `bench/line` | 单段 1000 字断行 | 每次 PR |
| `bench/font` | 1000 字形 shaping + 缓存命中 | 每次 PR |
| `bench/export` | PDF 导出 100 页（含子集化） | 每日 |

### 12.2 门禁阈值

| 指标 | 阈值 | 动作 |
|---|---|---|
| 指标 | 绝对阈值（〔ED27〕） | 动作 |
|---|---|---|
| B1 全量排版（100 页，桌面） | ≤ 3.0s | 阻断（G8） |
| 单段 1,000 字断行 | ≤ 1ms | 阻断 |
| 100 页 PDF 导出 | ≤ 10s | 阻断 |
| 常驻内存（100 页） | ≤ 800MB | 阻断 |
| 字形缓存命中率 | ≥ 90% | 警告 |
| 历史趋势 | 不阻断 | 夜构建写入 issue #1，月度人工回看 |

### 12.3 基准报告（每夜自动生成，追加到 issue #1）

```
## nightly bench 2026-12-15
layout B1   1.82s  (Δ -0.03s)
line 1000   0.74ms (Δ +0.01ms)
font 1000   2.10ms (Δ 0)
export PDF  6.4s   (Δ -0.2s)  size 3.1MB
mem peak    612MB
```

---

## 13. 发布工程（〔ED06〕）

### 13.1 版本号与产物

| 平台 | 产物 | 签名 |
|---|---|---|
| macOS | `.dmg`（universal: arm64 + x86_64） | **M1–M2 不签名不公证**，发布页注明「右键→打开」（〔ED35〕） |
| Windows | `.msi` / `.zip`（portable） | **不签名**（SmartScreen 会警告，发布页说明）；M3 后再评估 |
| Linux | `.AppImage` + `.deb` | 无 |
| 鸿蒙 | `.hap` | 华为自动签名（M3，上架必需） |

### 13.2 手动分发流程（M1–M2 不做自动更新）

```
1. 从 release/mX 拉出，跑完整 CI（含 G6/G7/G8）
2. 打 tag：v0.x.y
3. 构建各平台产物 → out/dist/
4. 生成校验清单：sha256sum out/dist/* > out/dist/SHA256SUMS
5. 上传到 GitHub Releases（附 CHANGELOG + 已知问题）
6. 在 README 更新"下载"表格
```

### 13.3 CHANGELOG 规则

沿用 Keep a Changelog：`Added / Changed / Fixed / Removed / Security`。**每条必须能对应到 issue 编号**。

### 13.4 回滚

任何 release 出问题：在 GitHub Releases 上标记 `deprecated`，并把上一个版本重新置顶；不删除旧产物（避免用户链接失效）。

---

## 14. 鸿蒙开发环境

### 14.1 版本钉死（写进 ADR-0003）

| 项 | 版本 | 说明 |
|---|---|---|
| DevEco Studio | `DEVECO_VERSION` | 装好后把版本号填进 ADR，团队（未来）统一 |
| HarmonyOS SDK | `API 12+` | `compileSdkVersion` 与 `compatibleSdkVersion` 写死在 `build-profile.json5` |
| hvigor | 随 DevEco 自带 | 不单独升级 |
| Rust target | `aarch64-unknown-linux-ohos` | `ohos-rs` 工具链 |
| 真机基线 | 手机 1 + 平板 1 + 二合一 PC 1 | 见 §14.3 |

### 14.2 三阶段环境（对应 〔ED12〕 + 〔ED17〕）

| 阶段 | 时间 | 环境 | 能验什么 | 验不了什么 |
|---|---|---|---|---|
| 一 | M3 前 3 个月 | 模拟器 | 布局断点、基本触摸、ArkTS 壳 | 输入法候选窗、EGL surface 细节、多窗口 |
| 二 | M3 后半 | 华为云真机 / 远程真机 | 输入法、渲染、性能初测 | 长时间稳定性、多窗口并发 |
| 三 | M4 起 | 自购三台真机 | 一致性验收（PRD §27.2 三张表） | — |

### 14.3 门槛（写成硬规则，不是建议）

- **M3 开工前**：模拟器跑通"XComponent 出第一帧 + ArkTS 能收到触摸"两条，否则不进入 M3。
- **M3 结束前**：云真机跑通"中文输入 100 字无丢键"，否则鸿蒙版降级为"只读 + 导出"（PRD §28 熔断线）。
- **M4 起**：三台真机必须到位，否则鸿蒙一致性验收不做，且 UI 上明确标注"鸿蒙版本为预览"。

---

## 15. 问题追踪与节奏（〔ED09〕 + 〔ED15〕）

### 15.1 Issue 类型与 label

| 类型 | 前缀 | label |
|---|---|---|
| Epic | `[E]` | `epic` |
| Story / Task | `[T]` | `area:core` / `area:presenter` / `area:shell` / `area:export` |
| Bug | `[B]` | `bug` + `sev:1/2/3` |
| ADR | `[A]` | `adr` |
| 基准/技术债 | `[D]` | `debt` / `bench` |

**sev 定义**：`sev:1` 数据损坏或崩溃；`sev:2` 排版错误但可绕过；`sev:3` 体验问题。

**回归用例强制（〔ED31〕）**：`sev:1`/`sev:2` 的修复 PR 必须附一条能复现原 bug 的测试；没有则打 `label: regression-required`，**issue 不允许关闭**。测试命名 `test_reg_<issue号>_<简述>`，便于反查。

### 15.2 周节奏（〔ED15〕）

| 时间 | 动作 | 产出 |
|---|---|---|
| 每天早 | 看夜构建结果（G6/G7/G8 + 基准报告） | 若红，当天第一条工单就是修它 |
| 周一 | 从 `main` 开本周分支；把本周要做的事拆成 issue 并 estimate | Projects 看板更新 |
| 周三 | 中期自查：是否 ≤ 3 天没合入 | 拆分支或降范围 |
| 周五 | 回顾（4 问）+ 发周构建 | `docs/weekly/YYYY-WW.md` |
| 周五 | 拉 `release/mX`（若该周有发布） | 打 tag |

**周五回顾 4 问**（写进周报，20 行以内）：
1. 本周哪个门拦住了一次真实错误？（没有 = 门形同虚设）
2. 本周 AI 产出的代码里，有多少在被 review 时改过？改在哪类问题？
3. 有没有出现"先跳过 G6/G7"的冲动？为什么？
4. 下周如果不做事，最坏后果是什么？

### 15.3 夜构建报告

由 `nightly.yml` 自动追加到 issue #1，内容格式见附录 E。

---

## 16. 工程风险

| # | 风险 | 触发信号 | 应对 |
|---|---|---|---|
| ER01 | **AI 全写 + 不追溯 → 隐蔽 bug 无法定位** | 出现"排版错了但测试全绿" | 立刻补一条差分用例；并把该场景加入 B1 |
| ER02 | 模拟器先行 → 鸿蒙三坑晚发现 | M3 第 2 个月仍在模拟器 | 启动云真机；若仍卡，执行 PRD §28 熔断 |
| ER03 | 不外包 + 140 人月（含 40% 缓冲，〔ED28〕） | 用完缓冲仍延期 > 20% | 执行 PRD §26.3 裁剪，不申请延期 |
| ER04 | 依赖升级改变渲染输出 | 月度升级后 G7 红 | 逐个 crate 二分定位；不可回退的升级必须写 ADR |
| ER05 | GitHub Actions 分钟数耗尽 | 月中配额 < 30% | 降频：PR 只跑 linux，全矩阵只在 main |
| ER06 | `sha256sum -c` 基线清单冲突 | 两人（或 AI + 人）同时改基线 | 基线文件加锁：同一时间只允许一个 PR 触碰 |

---

## 17. 里程碑到 issue 的拆解

### 17.1 规则

1. 每个 M 拆成 6–10 个 Epic；每个 Epic ≤ 15 个 issue（超过就再拆）
2. 每个 issue 必须能在 **3 天内**完成——超了就拆
3. 每个 issue 的验收必须**可机器判定**（能跑命令，或能对比截图）
4. Epic 关闭条件 = 该 Epic 下所有 issue 关闭 + 一条 e2e 通过

### 17.2 M1（14 个月）完整拆解示例：60 个 issue

| # | Epic | Issue 标题 | 月 | 验收 |
|---|---|---|---|---|
| 1 | E1 底座 | 初始化 workspace（5 个 crate + 1 个壳） | 1 | `cargo build` 成功 |
| 2 | E1 | rust-toolchain 钉版本 + `.cargo/config.toml` | 1 | `rustup show` 显示 1.83.0 |
| 3 | E1 | rustfmt/clippy/cargo-deny 配置 | 1 | 三命令本地全绿 |
| 4 | E1 | `ci.yml`（矩阵 + 覆盖率门骨架） | 1 | PR 触发 CI 成功 |
| 5 | E1 | `tools/check-coverage.sh` + 阈值脚本 | 1 | 故意降覆盖率能红 |
| 6 | E1 | Issue/PR/ADR 模板入库 | 1 | 新建 issue 有模板 |
| 7 | E2 字体 | OpenType 表读取（cmap/hmtx/OS2/post） | 2 | 读出"永"的字形 ID 与步进 |
| 8 | E2 | glyf/CFF 轮廓解析 → 路径点列 | 2 | 单个汉字能画成 SVG |
| 9 | E2 | 字形缓存（LRU + 度量缓存） | 2 | 1000 字形命中率 > 90% |
| 10 | E2 | 字体回退链（缺字时按脚本回退） | 2 | 缺字场景给出明确错误 |
| 11 | E2 | 单位与定点数 `Length` 类型 + 测试 | 2 | `mm/pt/milli` 转换全绿 |
| 12 | E3 shaping | run 切分（中/英/数字/标点/空格） | 3 | 混排样本切分正确 |
| 13 | E3 | GSUB 基础（liga/clig/calt） | 3 | 英文连字 fi/fl 正确 |
| 14 | E3 | GPOS kern 应用 | 3 | 英文词内间距正确 |
| 15 | E3 | 中文标点特性（palt/halt） | 3 | 全角标点占 0.5em |
| 16 | E3 | 中西文 0.25em 间距合成 | 3 | 混排行宽误差 ≤ 0.5% |
| 17 | E3 | shaping 单测矩阵（20 组字体×文本） | 3 | 全绿 |
| 18 | E4 断行 | 断行帧（box/glue/penalty）数据结构 | 4 | 单测通过 |
| 19 | E4 | 动态规划断行 + active list | 4 | 1000 字 < 1ms |
| 20 | E4 | 三级断行点（hyphen/space/cjk） | 4 | 断言：中文断点不在禁则位 |
| 21 | E4 | 行首禁则表 + 行尾禁则表 | 5 | 禁则字符集单测 |
| 22 | E4 | 避头尾三级处理（挤压/移动/溢出） | 5 | B1 中文段落 0 违规 |
| 23 | E4 | 标点挤压（连续标点/括号/行首尾） | 5 | 200 段行宽偏差 ≤ 0.5% |
| 24 | E4 | 基线网格对齐 | 5 | 段落基线全部落网格 |
| 25 | E4 | 差分测试脚本 `diff-xelatex.sh` + `line-diff.py` | 5 | 与 xelatex 断行一致率 ≥ 98% |
| 26 | E5 页面 | 盒模型（Block/Inline/Float/Absolute） | 6 | 单测通过 |
| 27 | E5 | 分页贪心 + 保持规则 | 6 | B1 无孤行 |
| 28 | E5 | 孤行/寡行控制（回看 2 行） | 6 | 100 页 0 违规 |
| 29 | E5 | 浮动体放置（here/top/bottom/page） | 7 | 20 张图 0 重叠 |
| 30 | E5 | 图与题注绑定（keep-together） | 7 | 0 处分家 |
| 31 | E5 | 跨页表格（断行/表头重复/rowspan 续格） | 8 | 10 个跨页表全对 |
| 32 | E5 | 表格列宽算法（min/max/弹性） | 8 | 20 个表格无溢出 |
| 33 | E5 | 脚注区（本页底部/跨页续/溢出处理） | 9 | 脚注 100 条 0 错位 |
| 34 | E5 | 双栏容器（栏平衡 ±1 行） | 9 | 双栏样本平衡 |
| 35 | E5 | 跟栏脚注 | 9 | 脚注不跨栏 |
| 36 | E5 | 跨栏图（span-all） | 9 | 跨栏图定位正确 |
| 37 | E6 公式表格 | 接入 `ratex` → MathBox | 10 | 50 个公式渲染正确 |
| 38 | E6 | 公式基线对齐（depth 参与行高） | 10 | 含公式行高不乱 |
| 39 | E6 | 块级公式跨页处理（缩放 90% + 警告） | 10 | 超页高公式不丢内容 |
| 40 | E7 编号引用 | 自动编号（章/节/图/表/公式） | 11 | 改序后全对 |
| 41 | E7 | 目录生成（三级 + 页码） | 11 | 页码逐条相同 |
| 42 | E7 | 图目录 / 表目录 | 11 | 条目完整 |
| 43 | E7 | 交叉引用解析 + 悬空检测 | 11 | 0 悬空 |
| 44 | E7 | 页眉页脚（奇偶不同、章节名替换） | 11 | 奇偶页正确 |
| 45 | E8 导出 | PDF 写入器（页/字体/文本层） | 12 | 文本可检索 |
| 46 | E8 | 字体子集化 + 嵌入 | 12 | 3MB 以内、三阅读器不缺字 |
| 47 | E8 | 书签与大纲 | 12 | 书签可点 |
| 48 | E8 | 出血/裁切框 + CMYK（lcms2） | 12 | 印刷样本通过 |
| 49 | E8 | `matia verify`（六项检查命令） | 12 | 六项可单独跑 |
| 50 | E9 基准 | B1 压力书内容编写（100 页） | 13 | 覆盖全部边界 |
| 51 | E9 | B3 国标公文 + 学位论文样本 | 13 | 可编译 |
| 52 | E9 | 视觉基线首版（人工批准） | 13 | `MANIFEST.sha256` 入库 |
| 53 | E9 | 三套基准并入 CI（G6/G7） | 13 | CI 红/绿可复现 |
| 54 | E9 | 性能基准（criterion）+ 门禁 G8 | 14 | 劣化 10% 能红 |
| 55 | E9 | fuzz 四目标接入每周任务 | 14 | 24h 无崩 |
| 56 | E9 | 崩溃日志与 `MT-xxxx` 错误码 | 14 | 人为触发能读到日志 |
| 57 | E9 | M1 验收报告生成脚本 | 14 | 一条命令出报告 |
| 58 | E9 | 六项验收全过 | 14 | 全部绿 |
| 59 | E9 | M1 冻结：打 tag + 产物归档 | 14 | `v0.1.0` 可下载 |
| 60 | E9 | M1 回顾：是否触发裁剪（PRD §26.3） | 14 | 一份 ADR 结论 |

**M2–M6 用同样粒度拆**（每个 M 约 40–60 个 issue），拆解规则见 §17.1。

### 17.3 M2–M6 的 Epic 骨架（每格再按 §17.1 拆成 ≤ 3 天的 issue）

| M | Epic | 关键 issue 方向 | issue 量级 |
|---|---|---|---|
| M2 编辑器 | F1 presenter 命令系统 | 230 条命令分批注册、撤销栈、命令面板 | 18 |
| M2 | F2 桌面壳（三平台） | winit 窗口、原生菜单、文件对话框、文件关联 | 12 |
| M2 | F3 画布渲染 | 字形→egui mesh、虚拟页渲染、光标与选区、缩放 | 14 |
| M2 | F4 双栏 | 栏平衡、跟栏脚注、跨栏图、ColumnBreak | 8 |
| M2 | F5 题库 | 8 类节点、4 种编号、答案解析三模式、学生/教师版 | 12 |
| M2 | F6 多窗口与文档管理 | 多窗口、最近文件、autosave、崩溃恢复 | 8 |
| M2 | F7 打印与基础导出 | 系统打印 API、PDF/SVG/tex 导出收敛 | 10 |
| M2 | F8 模板 3 套 | T1 学位论文、T2 教辅、T3 讲义 | 6 |
| M3 鸿蒙+国际化 | G1 ArkTS 壳 + eframe-ohos | XComponent、EGL、输入映射、NAPI | 14 |
| M3 | G2 输入法代理 | 不可见 TextInput、组合态、候选窗定位 | 8 |
| M3 | G3 三端一致性 | deterministic_hash、命令表快照、跨端 PDF 对比 | 6 |
| M3 | G4 i18n 五语言 | 键提取、五语文案、阿语 RTL 镜像 | 10 |
| M3 | G5 单文件 HTML | 资源内联、断网可用、iOS Safari 验证 | 5 |
| M3 | G6 LaTeX 模板 L1 | geometry/titlesec/caption 解析 → .mtat | 8 |
| M4 导出+模板 | H1 Word 导出 | OOXML 写入、差异报告、样式映射 | 12 |
| M4 | H2 PPT 导出 | 原生对象、文本框定位、版式保护 | 8 |
| M4 | H3 EPUB 双模式 | 流式 + 固定版式、导出时选择 | 6 |
| M4 | H4 LaTeX 模板 L2 | booktabs/fancyhdr/enumitem/hyperref | 8 |
| M4 | H5 模板补至 10 套 | T4–T10 | 10 |
| M4 | H6 鸿蒙真机一致验收 | 三台真机、§27.2 三张表 | 6 |
| M5 专业功能 | J1 批注/修订/历史 | 三套数据模型 + UI + PDF 注释导出 | 16 |
| M5 | J2 无障碍 | accesskit、键盘全流程、对比度 | 8 |
| M5 | J3 LaTeX 模板 L3 | 静态可展开逻辑、未支持项报告 | 8 |
| M5 | J4 手写 | 点列回归、规整、矢量 | 8 |
| M5 | J5 安卓/iOS 壳 | 触摸 UI、生命周期、打包 | 10 |
| M6 生态 | K1 RTL/竖排 | ArabShaper、UBA、竖排布局 | 12 |
| M6 | K2 模板投稿 | 审核流程、版本管理、回滚 | 8 |

**合计**：M1 60 + M2 88 + M3 51 + M4 50 + M5 50 + M6 20 ≈ **319 个功能 issue**；叠加 v1.1 审计新增的 18 条修正（约 121 个工程 issue：Docker 基线、验证清单、三比工具、双缓冲、移动端渲染、语料库、符号归档、公开仓镜像、回归用例等）≈ **440 个 issue**，对应修订后的 **≈140 人月**。

**读法**：按每周 4 个 ≈ 110 周 ≈ 2.1 年；按每周 6 个 ≈ 73 周 ≈ 1.4 年。这正是"AI 加速后 84 个月 vs 你 24 个月资金"那个缺口的具体形状。**每周做不到 6 个，60 个月都打不住。**


---

## 18. 多窗口与多实例资源模型（〔ED20〕〔ED24〕〔ED29〕〔ED21〕）

### 18.1 进程与窗口模型

| 项 | 决定 |
|---|---|
| 进程数 | **1 个进程**，所有窗口在内 |
| 每窗口 | 一套 `matia-presenter`（文档 + 撤销栈 + 视口 + 布局结果） |
| 单实例锁 | `~/.matia/instance.lock`（桌面端）；第二个实例启动时把命令行参数（要打开的文件）转给已有实例后退出 |
| 窗口创建 | 用户"新建窗口"或双击另一个 `.mta` |
| 关闭 | 逐个询问未保存改动；可勾"对全部应用" |

### 18.2 共享 vs 独立（这是 ED20 与 ED24 的落地清单）

| 资源 | 共享 | 独立 | 理由 |
|---|---|---|---|
| 字体引擎 + 字形图集 | ✅ | | 一份图集几十 MB，每窗口一份会翻倍 |
| wgpu Device / Queue | ✅ | | 同进程只能有一个 GPU 上下文 |
| AI 配置与 key | ✅ | | 用户级设置 |
| 最近文件列表 | ✅ | | 用户级 |
| 界面语言 / 主题 | ✅ | | 用户级 |
| Document（语义树） | | ✅ | 隔离 |
| UndoStack | | ✅ | 各自撤销互不干扰 |
| Viewport（缩放/滚动/选区） | | ✅ | 各自独立 |
| LayoutResult（排版缓存） | | ✅ | 按文档缓存，不做跨窗口共享 |

### 18.3 NAPI 帧协议状态机（〔ED29〕）

```
壳层                                 Rust 侧
 ── matia_acquire_frame() ──────────► 返回 A 帧指针（读取窗口）
 绘制
 ── matia_present() ────────────────► 提交帧，标记 A 已消费
 ── matia_release_frame(A) ─────────► 归还 A，允许下一帧写 A
```

**硬规则**：
1. `acquire` 返回的指针**在 `release` 之前保证有效**；
2. 未 `release` 就再次 `acquire` → 返回 `MT-6003 帧未归还`，不阻塞；
3. 壳层在窗口销毁时必须 `release` 未归还的帧；
4. Rust 侧维护 A/B 两块 buffer 与原子版本号，**同一帧只写一次**。

### 18.4 三端一致性三比（〔ED21〕，取代"只比 hash"）

| 层 | 比什么 | 工具 | 通过线 |
|---|---|---|---|
| **1 布局** | `LayoutResult` 序列化后的**逐字节** | `matia dump-layout doc.mta > a.json`；`diff a.json b.json` | 字节完全相同 |
| **2 PDF 坐标** | 导出 PDF 的文本层逐字符坐标 | `matia verify-xplat a.pdf b.pdf --tol 0.01` | 坐标差 ≤ 0.01pt；断页索引序列相同 |
| **3 像素** | 整页栅格化后逐页，按两条判据（ADR-0020） | 在 §6.4 的 Docker 内 `pdftoppm -gray` + `tools/pixel-diff.py` | ① 几何（硬）：墨迹包围盒 左/右/上/下 端点差 ≤ 1px；② 视觉（软）：σ=3px 高斯模糊**后** `|Δ|>32` 的占比 ≤ 0.05% |

> **第三层为什么是一条阈值的两半**：0.1% 这个数有一个隐含前提——两张图走同一条栅格化路径。ADR-0017 把 Type3 换成 Type0/Identity-H 后几何完全一致（逐字形位置差 0、文本层逐字节相同），但栅格化路径变了，逐像素差 6.67%/7.29%/6.74%，旧阈值把**正确的实现**判红（ADR-0020 实测）。所以第三层拆成「位置对不对」（几何）与「看起来像不像」（视觉）两条正交判据，任一条红都算不一致。

**为什么三层都要**：布局相同但 PDF 不同，说明导出器有平台差异；PDF 坐标相同但像素不同，说明栅格化/抗锯齿有差异（这种差异印刷厂看得见）。**任一层红都算"不一致"。**

`deterministic_hash` 只用于第 1 层的**快速降级判断**（hash 不同 → 一定不一致，可跳过后面两层）。

### 18.5 同文档多开

| 场景 | 行为 |
|---|---|
| 双击已在某窗口打开的 `.mta` | **聚焦已有窗口**，不新开 |
| 用户明确"在新窗口打开同一文档" | 允许，但进入"只读跟随"模式（第二个窗口只读，避免互相覆盖） |
| 外部进程修改了文件 | `notify` 检测 → 提示"文件已变，重新加载 / 忽略" |

### 18.6 验收

| # | 项 | 通过线 |
|---|---|---|
| 1 | 三窗口同时编辑 | 各窗口撤销栈独立，互不干扰 |
| 2 | 内存 | 三窗口 100 页文档，总内存 ≤ 单窗口 × 1.6（共享生效） |
| 3 | 同文档二次打开 | 聚焦已有窗口，不新建 |
| 4 | 帧归还 | 故意不 release 时返回 MT-6003，UI 不卡死 |
| 5 | 三比 | 三端全绿，且任一层红时能定位到层 |

---

## 19. 崩溃、日志与符号（〔ED18〕〔ED33〕）

### 19.1 为什么不是 `panic="abort"`

| 需求（PRD） | abort 的后果 |
|---|---|
| §23.2 崩溃后恢复 30 秒内内容 | abort 直接杀进程，来不及写 autosave |
| §25.7 崩溃日志含调用栈 | abort 后无法 `catch_unwind`，只能靠系统 core dump |
| §14.3 崩溃恢复提示 | 同上 |

所以 v1.1 改 `panic = "unwind"`，并用 **split-debuginfo** 解决"包变大"的问题：发布包里剥离符号，符号单独归档。

### 19.2 崩溃处理链

```rust
// matia-cli / shell 启动时安装
std::panic::set_hook(Box::new(|info| {
    // 1) 立即把当前文档写入 autosave（尽力而为，失败也继续）
    let _ = autosave::write_emergency(&info);
    // 2) 写崩溃日志（含 backtrace）
    crash::write(info);
}));

// 顶层：核心命令在 catch_unwind 内执行，单条命令失败不拖垮整个应用
let result = std::panic::catch_unwind(AssertUnwindSafe(|| dispatch(cmd)));
if result.is_err() { show_toast("命令执行出错，已回滚（MT-7002）"); }
```

**边界**：只有"命令执行"与"渲染帧"包 `catch_unwind`；引擎内部函数不包（会让 unwind 传播路径难以推理）。

### 19.3 日志

| 项 | 规格 |
|---|---|
| 位置 | `~/.matia/logs/`（Linux/macOS）、`%APPDATA%\Matia\logs\`、鸿蒙应用沙箱 |
| 文件 | `app-<date>.log`（滚动保留 7 天）、`crash-<ts>.log`（保留最近 10 个） |
| 内容 | 版本、平台、traceback、最近 10 条命令、文档节点数；**不含文档内容与文件路径** |
| 上报 | 默认不上传；用户可"导出诊断包"（zip：日志 + 版本 + 环境） |

### 19.4 符号归档（〔ED33〕）

| 项 | 规格 |
|---|---|
| 生成 | 每次 release 构建后：macOS `dsymutil` → `.dSYM`；Linux `objcopy --only-keep-debug` → `.debug`；Windows `pdb` |
| 命名 | `matia-v<X.Y.Z>-<target>.debug` |
| 存放 | 私有对象存储（不进 git）；目录结构 `symbols/v<X.Y.Z>/<target>/` |
| 保留 | 最近 10 个 release（约 2 年） |
| 还原 | `tools/symbolize.sh <crash.log> <symbol-dir>` → 输出带函数名与行号的栈 |

### 19.5 崩溃后恢复

```
启动 → 检测 ~/.matia/autosave/*.autosave → 有残留？
  ├─ 是 → 弹窗"检测到未保存内容（3 分钟前）"→ [恢复] [查看] [丢弃]
  └─ 否 → 正常启动
恢复时：先写 <原文件>.mta.bak，再写入 autosave 内容，避免二次覆盖
```

### 19.6 验收

| # | 项 | 通过线 |
|---|---|---|
| 1 | 崩溃可捕获 | 人为 `panic!()`，日志有栈且带函数名（用符号还原后） |
| 2 | 内容可救 | kill -9 后重启，恢复到 30 秒内 |
| 3 | 符号还原 | `symbolize.sh` 能把地址还原成 `matia_core::line::break_paragraph` |
| 4 | 日志脱敏 | 日志里搜不到文档正文与用户路径 |

---

## 20. 移动端渲染与内存（〔ED30〕）

### 20.1 渲染窗口

| 平台 | 渲染页数 | 说明 |
|---|---|---|
| 桌面 | 当前页 ± 2 | 屏幕大、内存足 |
| 平板 | 当前页 + 下一页 | |
| **手机** | **当前页 + 下一页** | 〔ED30〕；快速滑动先出灰度占位再补全 |

**占位策略**：滑动时先绘制上一帧的缩略图（模糊），200ms 内未完成排版则显示"排版中…"骨架，**不允许白屏超过 300ms**。

### 20.2 字形图集预算

| 项 | 上限 |
|---|---|
| 字形图集（桌面） | 128MB |
| 字形图集（手机） | **32MB** |
| 淘汰策略 | LRU；命中率 < 90% 打点告警 |
| 超限降级 | 关闭 hinting + 降低亚像素精度（精度换内存） |

### 20.3 内存熔断

| 阈值 | 动作 |
|---|---|
| 450MB（手机） | 清空非当前页排版缓存，打点 `MT-6002 内存逼近上限` |
| 500MB（手机，PRD 上限） | 拒绝打开更多文档，提示"请先关闭其他文档" |
| 800MB（桌面） | 同上（桌面阈值） |

### 20.4 验收

| # | 项 | 通过线 |
|---|---|---|
| 1 | 100 页手机打开 | ≤ 8s，峰值 ≤ 500MB |
| 2 | 连续滑动 100 页 | 无 OOM、无白屏 > 300ms |
| 3 | 字形命中率 | ≥ 90% |
| 4 | 与桌面排版一致 | 同一文档手机与桌面导出 PDF，§18.4 三比全绿 |

---

## 21. 交付切片（2026-12 增补）

取代"纵向串行"排期：**每 2 周一个能给人看的成品**，任何一环延期都不归零。

| 切片 | 交付物 | 验收 | 依赖 |
|---|---|---|---|
| **S1 讲义页** | 3 页 A4 PDF（可打印） | `make sample` 出 PDF+PNG；三形态同源测试绿 | 已有 |
| **S2 双版式** | S1 + 16:9 演示 PDF | 每屏一块；块序列与 S1 相同 | `PageSetup::slide_16x9` 已有 |
| **S3 演示包** | S2 + `.mdeck`（离线播放/翻页/演讲者视图） | 断网可播；翻页 < 50ms | ADR-0016 |
| **S4 表格** | S3 + PDF 表格 + `.xlsx`/`.csv` | 逐格比对 0 差异 | §23 两 pass 布局 |
| **S5 中文细节** | S4 + 标点挤压/首行缩进/两端对齐 | 行宽误差 ≤0.5%；禁则违规 0 | — |

**真实人月与验收人（交付评审 2026-12-12 修正）**

| 切片 | 人月 | 天数 | 真实验收人 | 验收动作 | 现在 |
|---|---|---|---|---|---|
| S1 讲义 PDF | 2.9 | 111 | 教研组老师 + 打印店 | 实打 A4 双面；`pdffonts` 全嵌入；`pdftotext` 非空；页数=3 | ❌ |
| S2 双版式 | 0.5 | 19 | **没有人**（S2 是 S3 的中间件，不是交付物） | 合并进 S1 作为一行验收 | ⚠️ |
| S3 `.mdeck` | 2.1 | 25 | 讲课老师 | 拔网线双击 → 投屏全屏 → 讲稿 → 连翻 10 页 <50ms | ❌ |
| S4 表格+数据 | **5.6** | 190 | 教研员 | 开 `.xlsx` 改一格，与 PDF 逐格比对 | ❌ |
| S5 中文细节 | 4.8 | 183 | 排版审校 | 200 段行宽误差 ≤0.5%、禁则违规 0 | ❌ |
| **S1–S5 合计** | **15.9** | **529（17.6 月）** | | | **0 个通过** |

**判据**：一个切片如果没有"外部人做一次动作"，它只是可演示状态，**不是交付物**。

---

## 22. 导出器接口（`Exporter` trait，PRD 铁律 7 的兑现）

**现状问题**：三个渲染器是自由函数（`layout_to_pdf` / `all_pages_to_svg` / `to_single_html`），
加第 4 种输出就要复制"遍历页→块→字形"。计划里已有 10 种输出格式，必然失控。

```rust
pub trait Exporter {
    fn id(&self) -> ExporterId;              // "pdf" / "svg" / "html" / "mdeck" / "xlsx" …
    fn capabilities(&self) -> Capabilities;   // 装不下哪些文档特性（决定降级与警告）
    fn export(&self, res: &LayoutResult, opts: &ExportOpts) -> Result<Vec<u8>, ExportError>;
}
```

**三条要求**：

1. 新格式 = 新实现 + 注册，**内核零改动**；
2. `capabilities()` 必须能回答"这个格式装不下什么"（如 `.xlsx` 装不下分栏），UI 提前警告；
3. 所有 Exporter 共享同一份 `LayoutResult`（ADR-0011 第 1 层）。

**验收**：加一个"只输出块文本的 dummy exporter"时，不得修改 `render/` 之外任何文件。

---

## 23. 布局两 pass（表格 / 浮动体的前置）

现状：`layout_blocks` 一个函数干完"取段落 → shaping → 建 KP 项 → 断行 → 定位 → 分页"（约 260 行）；
加表格、浮动体、公式后会变成 800 行的怪物。

```
pass 1  block building : Tree/文本 → Vec<Box>     （段落/标题/表格/图/公式，各自成盒）
pass 2  block stacking : Vec<Box> → Page          （分页、孤行寡行、浮动体放置、脚注区）
```

**为什么必须拆**：

- 表格参与"盒子高度"计算，但**不参与断行**；
- 浮动体（PRD §7.3）只有在 pass 2 才有全局视野；
- 拆开后表格开发不碰断行，现有 65 条不变量作为护航。

**验收**：拆分前后 `make sample` 产出的 PDF **字节相同**（纯重构，零行为变化）。

---

## 24. 契约测试（改契约之前必须先绿）

| 契约 | 测试名 | 触发场景 |
|---|---|---|
| 版面参数 | `test_contract_page_setup_fields` | 改 `PageSetup` 任何字段 |
| 格式版本 | `test_contract_format_version_range` | 改 `format_version` / 可读范围 |
| 断行语义 | `test_contract_break_semantics` | 改 `Break` / `Item` 语义 |
| 坐标转换 | `test_contract_page_point` | 改 `layout::page_point` |

**规则**：PR 触及上表任一项，必须先让对应契约测试变绿，再改实现。

**依据**：2026-12 一轮内出现 3 处回归（16:9 用 mm 近似、parfillskip 豁免后 badness、升 v3 后版本门），
全部源于"改了契约但别处断言静默失效"。

---

## 25. 范围冻结

**M2 交付（2028-12）之前**：

1. **不新增输出形态**（现有 10 种：PDF/SVG/tex/HTML/docx/pptx/EPUB/`.mdeck`/`.xlsx`/`.csv`）；
2. **不新增文档节点类型**（现有 40 种）；
3. 要加，**先砍一个**（在 PRD §4 标明替换关系）。

**理由**：25 条开工决策 + 16 条 ADR + 65 条不变量，每加一项维护面线性增长；
单人 + AI 模式下，**范围是唯一真正的敌人**。

---

## 26. 模块契约表（每个模块"对外承诺什么"）

> 规则：**对外只承诺下表列出的东西**。其余一律 `pub(crate)`。
> 任何新增公开函数视为**接口变更**，需走 §32 的接口稳定性流程。

| 模块 | 对外承诺（类型 + 函数） | 不变量（不可违反） | 错误码段 | 禁止 |
|---|---|---|---|---|
| `geom` | `Length`（1/1000pt）、加减乘、`from_*` | 单位恒为 1/1000pt；无浮点 | — | 提供 `f64` 构造（除 `to_pt_f64` 只读） |
| `doc` | `Tree`、`Node`、`to_canonical`/`from_canonical`、`is_readable` | 可读范围 = 当前-2；序列化幂等 | MT-1001…1004 | 静默丢字段 |
| `line` | `tokenize`、`break_paragraph*`、`Break` | 断点落在合法位置；末行 parfillskip 豁免 | MT-2001 | f32/f64 |
| `layout` | `PageSetup`、`layout_blocks`、`layout_slides`、`page_point` | 字形数守恒；坐标只经 `page_point` | MT-2002/2003 | 自己算设备坐标 |
| `outline`/`font` | `glyph_path`、`advance_pt`、`glyph_for` | 同一字形两次取路径结果相同 | MT-3001…3003 | 引入 HarfBuzz 系 |
| `render` | `Registry`、`Exporter`、`Capabilities` | 新格式只经注册表接入 | MT-4001/4002 | 直接暴露具体导出函数给 CLI |
| `presenter` | 命令表、`undo_*`、`apply_txn` | 撤销后状态与文档一致 | — | 依赖 UI 类型 |
| `ffi` | `matia_*` C ABI、`FrameView` | 句柄隔离；帧必须 release | — | 泄漏状态到全局 |

---

## 27. 扩展点规则（唯一接入点）

**目标**：加一种东西时，**只改一个地方**。

| 要加的东西 | 唯一接入点 | 允许改的文件 | 验收判据 |
|---|---|---|---|
| 一种导出格式 | `render::registry::Registry::with_builtin()` | `render/<新格式>.rs` + registry 一行 | 不改 `render/` 之外任何文件 |
| 一种文档节点 | `doc::NodeKind` + `layout` 的组盒表 | `doc/mod.rs`、`layout.rs` | 节点 match 不散落（≤2 处） |
| 一种语言 | `matia-i18n` 的 key 表 | `crates/matia-i18n/src` | 五语言 key 数一致 |
| 一个平台壳 | `shells/<平台>` | 新目录 | core 零改动 |
| 一条质量规则 | `tools/check-code-rules.py` | 该脚本 | G2b 输出含规则号 |

**反例（当前状态需修正）**：节点类型 match 散落在 9 处（`doc`/`layout`/`presenter`/`cli`）。
M4（两 pass）拆分时一并收敛到 **1 个转换表**。

---

## 28. 错误码规范

**格式**：`MT-<类别><三位序号>`，如 `MT-1003`。实现见 `crates/matia-core/src/error.rs`。

| 段 | 类别 | 已分配 | 典型场景 |
|---|---|---|---|
| 1xxx | 文档读写 | 1001 读不到 / 1002 格式错 / 1003 版本不支持 / 1004 容器损坏 | 打开文件失败 |
| 2xxx | 排版 | 2001 无断点 / 2002 版心太矮 / 2003 块超页 | 窄栏排不下长词 |
| 3xxx | 字体 | 3001 读不到 / 3002 缺表 / 3003 缺字形 | 换字体后缺字 |
| 4xxx | 导出 | 4001 格式装不下 / 4002 写出失败 | 导出 PDF 时要求动效 |
| 5xxx | 内部 | 5001 不变量破坏 | 属于 bug，必须提 issue |

**三条规则**：

1. 编号**只增不改**，`test_error_codes_are_stable_and_unique` 钉死已分配编号；
2. `detail` 字段**不得含用户文档内容**（只放路径/字段名/数值）；
3. 用户可见文案由 UI 按编号取（i18n key = `error.MT-1003`），core 不写中文。

---

## 29. 性能预算（超了算 bug）

实现：`crates/matia-core/src/budget.rs`。**绝对阈值不随机器调整**（换机器不换阈值）。

| 预算项 | 上限 | 测法 |
|---|---|---|
| `b1-100p-total` | 3,000 ms | 100 页 B1 全量排版 |
| `page-layout` | 30 ms | 单页 |
| `paragraph-break` | 1 ms | 单段断行 |
| `incremental-relayout` | 16 ms | 改一字后按块重排（= 1 帧） |
| `export-pdf` | 10,000 ms | 100 页导出 |

**规则**：新增功能若使任一预算超限，**按 bug 处理**，不得改阈值了事（改阈值需改 PRD §23.1 并出 ADR）。

---

## 30. 版本矩阵与废弃策略

| 对象 | 当前版本 | 可读/兼容范围 | 谁来管 | 升级路径 |
|---|---|---|---|---|
| `.mta` 文档 | `format_version = 3` | **3, 2, 1**（当前-2） | `doc::SUPPORTED_FORMAT` | v1→v2→v3 自动迁移，升级前写 `.mta.bak` |
| `.mdeck` 发布包 | `deck_format_version`（未定，ADR-0016） | 当前-1 | `render` | 由 `.mta` 重建，不做就地升级 |
| 模板 `.mtat` | 待定（M2） | 当前-1 | presenter | 同上 |
| 公开 API（core） | 0.x 不承诺；1.0 起语义化 | **废弃后保留 2 个 minor** | `CHANGELOG.md` | 弃用标注 `#[deprecated(since=...)]` + 迁移说明 |

**废弃流程（三步，缺一不可）**：
1. 在 `CHANGELOG` 的 `Deprecated` 段写"何时删、替代品是什么"；
2. 代码打 `#[deprecated]`，编译期可见；
3. **两个 minor 之后**才可删除。

---

## 31. 增量重排（按块）

**决策**：改一个字 → 只重排被改的**块**，其余复用上次结果。

```rust
/// 块级缓存键：块内容哈希 + 影响排版的全部参数
pub struct BlockKey { content_hash: u64, setup_hash: u64, font_hash: u64 }

pub struct LayoutCache { /* 块键 → 已排好的 Block */ }
impl LayoutCache {
    /// 只重排失效块；返回是否有变化
    pub fn relayout(&mut self, blocks: &[(BlockKind, String)], ...) -> bool;
}
```

**失效规则**（必须同时满足才复用）：

1. 块文本未变；
2. `PageSetup`（宽高/字号/行距/边距）未变；
3. 字体文件哈希未变。

**已知边界**：块复用后，后续块的**分页位置**可能整体位移——所以"只重排一块"仍要重做 pass 2 的堆叠（O(块数)，远小于重排全部文本）。这正是 §23 拆两 pass 的第二个理由。

**验收**：`test_incremental_matches_full`——随机改 20 处，增量结果与全量重排**字节相同**。

---

## 32. 接口稳定性契约

| 规则 | 说明 |
|---|---|
| R1 | 模块对外只见 `trait` 与值类型；自由函数降为 `pub(crate)`，除 §26 表中列出的 |
| R2 | trait 方法**只增不改**；新增必须给默认实现（else 破坏实现者） |
| R3 | 公开类型的字段**只增不删**；删=破坏性变更，走 §30 三步 |
| R4 | 错误码只增不改语义 |
| R5 | 任何公开 API 变更必须在 `CHANGELOG` 的 `Changed`/`Removed` 段落出现 |

**当前待办**：core 有 49 个 `pub fn`、0 个 trait（体检结果）。
按 R1，`layout`/`doc`/`render` 三个模块需在 M1 结束前收窄为 trait 门面（`LayoutEngine`、`DocumentCodec`、`Exporter`）。
`Exporter` 已完成（§22）；其余两个排入 M1 后半段。

---

## 33. 附录：模板

### A. ADR 模板（`docs/adr/NNNN-title.md`）

```markdown
# ADR-NNNN: <决策标题>

- 日期：YYYY-MM-DD
- 状态：提议 / 已接受 / 已废弃
- 关联：PRD §X / issue #N

## 背景
（为什么现在必须做这个决定；不做的后果）

## 选项
1. 选项 A：……（优点/缺点/成本）
2. 选项 B：……
3. 选项 C：……

## 决定
选 X，因为……

## 后果
- 正面：
- 负面：
- 需要监控的信号：
```

### B. Issue 模板

```markdown
## 要做什么
（一句话）

## 为什么
（对应 PRD 章节 / 用户场景）

## 验收（必须可机器判定）
- [ ] 命令/测试：`……`
- [ ] 通过线：……

## 影响面
- [ ] core  [ ] presenter  [ ] shell  [ ] export  [ ] docs
- 是否影响排版输出：是/否
- 是否可能触发 G7（基线变化）：是/否
```

### C. PR 模板

```markdown
## 关联
fix #N

## 改了什么（一句话）
## 改了哪个不变量
## 测试
- [ ] 新增/修改单测：……
- [ ] G6 差分：一致率 __%（前 __%）
- [ ] 截图：B1 第 __ 页 before / after

## 质量门自检（8 道）
- [ ] G1 fmt  [ ] G2 clippy  [ ] G3 deny  [ ] G4 test
- [ ] G5 coverage  [ ] G6 diff  [ ] G7 baseline  [ ] G8 perf

## 风险
（是否引入了不可回退的依赖升级 / 是否跳过某道门及原因）
```

### D. 夜构建报告格式

```
## nightly 2026-12-15
build   ✅  3 平台
test    ✅  1284 passed / 0 failed
cov     ✅  core 86.3% / other 71.9%
diff    ✅  断行一致 98.7% / 分页 99.4%
visual  ✅  B1 100 页 0 差异
bench   ✅  layout 1.82s / line 0.74ms / export 6.4s
fuzz    ⏳  本周未到期
```

### E. 周报模板（`docs/weekly/YYYY-WW.md`）

```markdown
# YYYY-WW 周报
## 完成
- #N ……
## 未完成 / 阻塞
- #N 原因：…… 下一步：……
## 门是否拦住过错误
- 例：G6 差分发现中文标点挤压导致行宽 +1.2%
## AI 产出被 review 改动的地方
- 例：3 处 unwrap、1 处跳过定点数
## 下周计划（≤ 5 条）
1. ……
```

### F. 差分测试报告格式

```
## diff report  stress.tex  vs  out/b1.pdf
断行不一致：7 / 612 行 (1.14%)  ✅ (阈值 2%)
分页不一致：1 / 100 页 (1.00%)  ✅ (阈值 1%)
明细：
 - p12 l3: oracle "……函数" / matia "……函" （差异原因：中西文间距 0.25em vs 0.2em）
 - p37 分页：oracle 在表 3-2 后断页，matia 提前一行（fits 计算差异）
```

### G. 开工时要先写的 8 个 ADR

| 编号 | 标题 | 为什么现在写 |
|---|---|---|
| ADR-0001 | 为什么自研排版引擎而不是嵌入 TeX/Typst | PRD 铁律 1，未来所有"要不要引第三方"的争论都以它为锚 |
| ADR-0002 | 为什么所有长度用 1/1000pt 定点整数 | PRD 铁律 A3，跨端一致性的地基 |
| ADR-0003 | 为什么选全 Rust + egui，以及鸿蒙工具链钉死到哪个版本 | 对应 ED01/ED03/ED14 |
| ADR-0004 | 为什么 xelatex 只做测试 oracle、不进产品 | 划清 ED14 与 PRD 铁律 6 的边界 |
| ADR-0005 | 为什么视觉基线只能人工批准 | 替代 ED13（不追溯）的核心机制 |
| ADR-0006 | 三壳架构：为什么功能只能写在 presenter | PRD 铁律 A1，跨端一致性的组织保证 |
| ADR-0007 | `.mta` 为什么是 zip 且规范公开 | PRD 铁律 5 + `〔D32〕` |
| ADR-0008 | 为什么 AI 全面写但不追溯，以及它的三个替代门 | 把 ED05 + ED13 的风险写成可检查的规则 |
| ADR-0009 | 为什么放弃 `panic="abort"` 改 unwind | 〔ED18〕：崩溃要能救内容、日志要能还原函数名 |
| ADR-0010 | 多窗口为什么是"单进程 + 共享缓存池" | 〔ED20〕〔ED24〕：隔离彻底且不让字体图集与 GPU 上下文翻倍 |
| ADR-0011 | 三端一致性为什么要三比而不是比 hash | 〔ED21〕：hash 相同不能证明 PDF 字形位置相同 |
| ADR-0012 | 差分测试为什么只比"应一样"的部分 | 〔ED22〕：全量对齐 ctex 会抹平中文排版差异化 |
| ADR-0013 | 为什么用"必须验证清单"取代行覆盖率门 | 〔ED25〕：AI 全写下，行覆盖率必然被假测试刷绿 |

### H. 常见任务操作手册（照着做，不用再想）

| 任务 | 步骤 |
|---|---|
| **新增一套模板** | 1) `templates/<id>/manifest.json` + `styles.json` 2) 在 `matia-cli` 注册模板 ID 3) 写 `tests/template/<id>_compile.rs` 4) 跑 `cargo b1` 验证 5) 若影响基线 → 走 §6.4 人工审批 |
| **新增一种导出格式** | 1) 实现 `Exporter` trait（PRD §16.1）2) 在 `exporter_registry` 注册 3) 加 feature flag（§4.2）4) 写"能力矩阵"：该格式装不下哪些特性 5) 加 e2e：导出后用目标软件打开校验 |
| **新增一种界面语言** | 1) `crates/matia-i18n/i18n/<lang>.toml` 2) 跑 `cargo test -p matia-i18n` 校验键集合一致 3) 若语言是 RTL → 检查镜像布局 4) 截图三档断点 |
| **新增一条合规规则** | 1) `rules/<ruleset>.toml` 加 rule（check + fix 函数名）2) 在 `matia-core::verify` 实现 check 3) 写正例/反例单测 4) 跑 B3 基准 |
| **修改视觉基线** | 1) 本地 `cargo b1` 2) 逐页看图 3) `./tools/bless-baseline.sh b1`（需输入 yes）4) 提交 `baselines/` + `MANIFEST.sha256` 5) PR 里贴"变了哪几页、为什么" |
| **升级依赖** | 1) 只在每月第一个周一做（ED16）2) `cargo update -p <crate>` 3) 跑完整 8 道门 4) 若 G7 红 → 二分定位到具体 crate 5) 不可回退的升级写 ADR |
| **加一个 fuzz 目标** | 1) `fuzz/fuzz_targets/<name>.rs` 2) 加进 `fuzz.yml` 的循环 3) 本地跑 10 分钟确认无 panic 4) 把触发过的 crash 转成回归用例 |
