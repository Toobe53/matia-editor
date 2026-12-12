# 现状实话核查（2026-12-12）

> 本文的目的不是唱衰，是**防止后续开发建立在错误的自我认知上**。
> 每个数字都可用文末命令复算。写这份文档的直接原因：仓库里 0 行 GUI，
> 而对外描述是"所见即所得编辑器"。

---

## 一、仓库真实构成

```
crates/matia-core        9071 行  排版引擎（断行/KP/分页/轮廓/渲染器）
crates/matia-cli         1792 行  命令行（typeset/build/verify/dump-doc/bench/gates）
crates/matia-i18n         568 行  五语言文案（256 键 × 5）
crates/matia-presenter    546 行  撤销栈、命令表
crates/matia-ffi          308 行  C ABI（帧缓冲）
                          ─────
                         12285 行
GUI（egui / eframe / ArkTS）      0 行
```

**没有 `crates/matia-desktop`，没有 `harmony/` 目录，Cargo.toml 里没有 egui/eframe 依赖。**

也就是说：**引擎做了一半，编辑器一行没写。**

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
| 阿拉伯文 / 印度文正文 | 自研 shaping 只有 cmap+advance，**无 GPOS/GSUB** → 阿拉伯文会排成散字母 |
| 西文 kerning / 连字 | 同上 |
| 竖排 | `vertical_metrics` 有，排版逻辑无，且需 `vert`/`vrt2`（GPOS/GSUB 范畴） |
| 数学公式 | 需要数学语义层，不是排版问题 |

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

---

## 五、三个必须由人拍板的问题

在回答之前，**后续开发不应该继续加功能**。

### 问题 1：GUI 由谁做、什么时候做？

现状：0 行。这是唯一能把"引擎"变成"产品"的一步，而 work-split 的 32 个任务里**没有一个 GUI 任务**。

选项：
- A. 先做 GUI 最小可用版（编辑区 + 工具栏 + 导出），3–4 个月，期间引擎不加新能力
- B. 先把引擎能力补全（表格/图/公式），GUI 推到 2027 下半年
- C. 并行：一人做 GUI、一人补引擎（当前协同基础设施已支持）

### 问题 2：240MB/100 页什么时候修？

不修则没有一个正式用户能用。修法（CFF 子集化）约 20 人日，但需先确认 `skrifa` 能否子集。

### 问题 3：13.4 个月缺口怎么补？

- 砍范围（做出取舍清单）
- 延期（钱够不够）
- 加人（协同基础设施已验证能支持 6 agent 并行）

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
```

---

## 七、这份文档的用法

- **后续 agent 开工前必读**，不要假设"这是个成熟编辑器"
- 任务卡里提到的"编辑器"一律指"待建的 GUI"，不是已存在的代码
- 任何"我们已经支持 X"的说法，先在 `docs/dev/engine-capability-spec.md` 的能力矩阵里找到对应行


