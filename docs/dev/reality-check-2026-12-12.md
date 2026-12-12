# 现状实话核查（2026-12-12）

> 本文的目的不是唱衰，是**防止后续开发建立在错误的自我认知上**。
> 每个数字都可用文末命令复算。写这份文档的直接原因：仓库里 0 行 GUI，
> 而对外描述是"所见即所得编辑器"。

---

## 一、仓库真实构成（2026-12-12 晚复核，数字已更新）

```
crates/matia-core       16589 行  排版引擎（断行/KP/分页/轮廓/渲染器/容器）
crates/matia-desktop     2664 行  桌面壳（egui/eframe 0.34.3，打开 .mta → 看排版 → 导出 PDF）
crates/matia-cli         2017 行  命令行（typeset/build/verify/dump-doc/bench/gates）
crates/matia-ffi         1760 行  C ABI（帧缓冲）
crates/matia-i18n         568 行  五语言文案（256 键 × 5）
crates/matia-presenter    546 行  撤销栈、命令表
                          ─────
                        24144 行
crates/matia-core/src/shape/      0 行   ★待建（HarfBuzz 适配，ADR-0018）
crates/matia-plugin/              0 行   ★待建（插件引擎，ADR-0019）
```

**复算**：`for d in crates/*/; do printf "%-24s %s 行\n" "$(basename $d)" "$(find $d -name '*.rs' | xargs wc -l | tail -1 | awk '{print $1}')"; done`

**与上一版（本文件初稿）的三处差异，逐条更正**：

| 项 | 初稿写的 | 今天实测 | 说明 |
|---|---|---|---|
| GUI | 「0 行，没有 `crates/matia-desktop`」 | **`crates/matia-desktop` 2664 行**，eframe 0.34.3 + glow | **初稿这一条已过期**。壳存在，但 `shells/` 目录仍不存在、`harmony/` 仍不存在 |
| 总行数 | 12285 | **24144** | 引擎与壳都在长 |
| shaping | 「只有 cmap + advance」 | **仍只有 cmap + advance**（`harfbuzz` 0 命中） | 未变，但**天花板已移除**（ADR-0018） |

**eframe 版本里藏着一个与本次转向直接相关的钉子**：`crates/matia-desktop/Cargo.toml` 把 eframe **钉在 0.34.3**，
原因写在注释里——「eframe 0.35+ 的 `epaint` 依赖 **harfrust**，而 `deny.toml` 的 `[bans]` 明确禁 harfrust/rustybuzz/swash」。
**ADR-0018 移除了这四个 ban（T-20）**，所以这条钉子**有可能拔掉**；但另一条钉子还在：
`rust-toolchain.toml` 钉 1.92.0，而 eframe 0.36+ 要 rustc 1.95。→ **升级仍是"要改两条、各有 ADR"的事，不是顺手升。**

---

## 二、能力边界（实测）

| 能做的 | 证据 |
|---|---|
| 段落 + 标题排版（KP 断行、禁则、孤寡行、网格对齐） | `macOS typeset` 14 页 / 69 块 / 21892 字形，1.65s |
| PDF / SVG / HTML 三种导出 | 同一份 layout 驱动，字形位置一致 |
| PDF 文字可搜索可复制 | 三页样张序列比对 99.96%（4846/4848） |
| 五语言界面文案 | 256 键 × 5 语言，构建期校验 |

| 不能做的 | 实情 |
|---|---|
| 表格 / 图 / 公式 / 目录 / 脚注 / 索引 | `layout::paragraphs()` 只认 4 类节点；B1 的 2363 节点里 1560 个（66%）被丢弃 |
| 打开含上述内容的文档 | 报 `MT-1005`（诚实拒绝，2026-12-12 起） |
| ~~阿拉伯文 / 印度文正文~~ | **限制已解除，但没实现**：ADR-0018 改用 HarfBuzz → 见 T-21…T-23。今天仍排成散字母（`harfbuzz` 0 命中） |
| ~~西文 kerning / 连字~~ | **限制已解除，但没实现**：同上 → T-22 |
| ~~竖排~~ | **限制已解除一半**：HarfBuzz 提供 `vert/vrt2`，但**坐标轴模型仍是我们的活**（T-40），且卡 props 通道 |
| 段落级 bidi（UAX#9） | **HarfBuzz 不负责**（它只按 run 整形）→ 要接 `unicode-bidi`（T-41） |
| 数学公式 | 需要数学语义层，不是排版问题（**转向不影响这条**） |
| **插件能力** | **0 行**：`crates/matia-plugin` 不存在，`grep -rni plugin crates/` = 0 命中 → ADR-0019 五条验收一条都不过 |

> **一句话**：`shaping` 三行从「不能做」变成了「能做但没做」。
> 这个区别很大——**「不能做」是天花板，「能做但没做」是工期**。别把第二列读成第一列。

---

## 三、性能与体积（release 实测）

| 指标 | 文档预算 | 实测 | 差距 |
|---|---|---|---|
| 排版速度 | 30 ms/页（100 页 3000ms） | **118 ms/页**（14 页 1646ms） | **超 4 倍** |
| PDF 体积 | 未定义 | **2.4 MB/页** | 100 页 **240 MB** |
| 二进制 | — | release 1.0 MB | 良好 |
| 撤销栈 | 64 MiB 上限 | 单步 < 1 MB | 已修（TD-09） |

**这两条是当前最硬的交付障碍**：
- 240MB 的 PDF 邮件发不出、印刷厂不收、手机打不开
- 118ms/页 意味着打字后重排有明显延迟（一页文档约 0.1–0.2s）

---

## 四、排期（引自 `architecture-review-2026-12.md`，未改）

```
M1 需 22.7 人月 / 788 天 / 26.3 个月，计划 385 天 → 缺口 403 天 ≈ 13.4 个月
S1–S5 全做完 → 2028-06（吃掉 24 个月资金的 73%）
全部做完 → 84.9 个月
```

**钱在第 24 个月用完时，产品大概做到 S3。**

### 四之二、2026-12-12 转向给这些数字加了多少（**待决策**）

| 组 | 原始人日 | 按 PRD 系数放大（算法 1.1× / 非算法 2.5× / 40% 返工） |
|---|---|---|
| HarfBuzz 接入（T-20…T-25，ADR-0018） | 38 | ≈ 59 |
| 插件引擎第一阶段（T-30…T-34，ADR-0019） | 46 | ≈ 161 |
| 竖排 + bidi（T-40/T-41，可推迟） | 35 | ≈ 54 |
| **合计** | **119** | **≈ 274 人日 ≈ 12.5 人月** |

**净增 = 274 −（PRD §26.1 里原本给「自研 shaping」的人月）**。原预算本轮没有逐项核对，
所以这里**只给口径、不下结论**（详见 `docs/dev/product-boundary.md` §5.5）。

**但有一条可以现在就定**：**插件引擎的 46 人日（放大后 161）是净新增**，
没有对应的旧预算可扣——它是 ADR-0019 新开的战线。

---

## 五、三个必须由人拍板的问题

在回答之前，**后续开发不应该继续加功能**。

### 问题 1：GUI 由谁做、什么时候做？——**已部分回答：壳有了，编辑器还没有**

现状（2026-12-12 晚更正）：`crates/matia-desktop` **2664 行**，能打开 `.mta` → 看排版 → 导出 PDF（eframe 0.34.3 + glow）。
**但"编辑器"仍然没有**：`hit_test` / `DocCtx` / `CommandHandler` 全仓 0 命中，`shells/` 与 `harmony/` 目录不存在。
所以准确说法是「**只读预览壳已有，可编辑的编辑器 0 行**」——初稿写的「GUI 0 行」已过期，别再引。

选项：
- A. 先做 GUI 最小可用版（编辑区 + 工具栏 + 导出），3–4 个月，期间引擎不加新能力
- B. 先把引擎能力补全（表格/图/公式），GUI 推到 2027 下半年
- C. 并行：一人做 GUI、一人补引擎（当前协同基础设施已支持）

### 问题 2：240MB/100 页什么时候修？

不修则没有一个正式用户能用。修法（CFF 子集化）约 20 人日，但需先确认 `skrifa` 能否子集。

### 问题 3：13.4 个月缺口怎么补？——**转向后要重算，缺口只会更大**

原口径 13.4 个月不变，但 2026-12-12 加了两条新战线（§四之二）：

| 新战线 | 原始人日 | 放大后 |
|---|---|---|
| HarfBuzz 接入（ADR-0018） | 38 | ≈ 59 |
| 插件引擎第一阶段（ADR-0019，**净新增**） | 46 | ≈ 161 |

三条路仍然只有那三条，但**每条的量都变大了**：
- 砍范围（做出取舍清单）——现在要加一条："插件引擎是否推迟到 M2 之后？"（ADR-0019 说它是灵魂，推迟等于承认第一阶段不做差异化）
- 延期（钱够不够）
- 加人（协同基础设施已验证能支持 6 agent 并行；**但 `line/` 与 `presenter/commands.rs` 各只能一个 worker**，见 architecture-review §8.6）

---

## 六、复算命令

```bash
# 代码分布
for d in crates/*/; do printf "%-24s %s 行\n" "$(basename $d)" "$(find $d -name '*.rs' | xargs wc -l | tail -1 | awk '{print $1}')"; done
# GUI 是否存在
grep -r 'eframe\|egui' --include=Cargo.toml . || echo "无 GUI 依赖"
# 排版速度（release）
cargo build -q --release -p matia-cli
time ./target/release/matia-cli typeset /tmp/big.txt --font assets/fonts/SourceHanSerifSC-Regular.otf --outdir /tmp/perf
# PDF 体积
ls -la /tmp/perf/big.pdf
# 节点丢弃率
./target/release/matia-cli build bench/b1-stress-book/book.mta -o /tmp/x.pdf   # 必须报 MT-1005

# 转向的两条事实（2026-12-12 实测：都是 0 / 不存在）
grep -rn 'harfbuzz\|harfrust\|rustybuzz' crates/ --include=*.rs | wc -l    # → 0
ls crates/matia-core/src/shape 2>/dev/null || echo "shape/ 不存在"
grep -rni 'plugin' crates/ --include=*.rs | wc -l                            # → 0
ls crates/matia-plugin 2>/dev/null || echo "matia-plugin 不存在"

# eframe 与 ban 的耦合（转向后有可能解开，但 toolchain 仍卡着）
grep -n 'harfrust\|eframe' crates/matia-desktop/Cargo.toml
grep -n 'bans' -A8 deny.toml
```

---

## 七、这份文档的用法

- **后续 agent 开工前必读**，不要假设"这是个成熟编辑器"
- 任务卡里提到的"编辑器"一律指"待建的 GUI"，不是已存在的代码
- 任何「我们已经支持 X」的说法，先在 `docs/dev/engine-capability-spec.md` 的能力矩阵里找到对应行
- **「已决定采用」不算「已支持」**：HarfBuzz（ADR-0018）与插件引擎（ADR-0019）都是**决定在先、代码 0 行在后**。
  写文档/写 PR/口头汇报，一律用「已决定采用，接入见 T-xx」，不许用「已支持」
- 本文的**数字会过期**（初稿的 GUI=0 行已过期）。引用前先跑 §六 的复算命令，别引旧数


