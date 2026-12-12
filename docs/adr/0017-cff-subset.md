# ADR-0017: 自研 CFF 子集器，保留 **CID** 编号而不是 GID / A Hand-Written CFF Subsetter

- **日期 / Date**：2026-12-12
- **状态 / Status**：已接受
- **关联 / Related**：TD-08（字体未子集化）、TD-21（已修的压缩）、`docs/dev/engine-capability-spec.md` §4.2 级 3、ADR-0001（排版引擎不许套壳）、`deny.toml`
- **任务 / Task**：T-003（D-02：继续降 PDF 体积）

## 1. 背景 / Context

S1 的样板 PDF 是 **Type3**：每个 `(gid, 字号)` 一份 `/CharProc` 流，流里是内联的轮廓路径。
TD-21（CharProc 去重 + 自研 DEFLATE）把 1.82 MB/页 压到 **142,173 B/页**（3 页 426,520 B），
但到此为止了——实测的账摊开是这样（`out/i2/lesson-3p.pdf`，3 页 / 4848 字形 / 575 个唯一 gid）：

| 成分 | 压缩后 | 解压后 | 说明 |
|---|---|---|---|
| 页面内容流 ×3 | 21,052 | 104,097 | 只有 `TJ` 定位，已经没什么可压 |
| Type3 `/CharProcs` ×593 | **325,816** | 876,633 | **字形几何，占 76%** |
| ToUnicode CMap ×3 | 7,967 | 7,967 | 故意不压（可诊断性） |
| 字体/页字典 | 15,108 | — | `/Widths` + `/Differences` |
| xref + 对象外壳 | ≈56,000 | — | **593 个独立流**的 `N 0 obj`/`stream`/`endstream`/xref 行 |

两个结构性事实决定"再怎么调也降不下去"：

1. **`/CharProc` 必须是独立流**（PDF 的 CharProc 就是流对象）。LZ 字典无法跨流共享，
   每流 30–60 B 的头部 + zlib 头尾 + 20 B 的 xref 行是**逐字形**的固定成本，
   593 个流白交 ≈ 56 KB。
2. **轮廓是"画出来的"，不是"嵌进去的"**。Type3 的几何不可能被阅读器复用、不能被
   系统字体引擎命中，也无法参与任何字体级优化（子集、subr 共享、hinting 缓存）。

所以体积的地板不在压缩率，而在**字形数据的表达形式**：同一批轮廓，写成 CFF 的
Type2 charstring（可以调 subr、可以被阅读器当字体缓存）比写成 PDF 路径算子小得多，
而且**只有一份**——不再是 593 个流。

`pdffonts` 当前输出（`sub=no` 说明根本没有子集化）：

```
name  type    encoding  emb sub uni  object ID
F0    Type 3  Custom    yes no  yes  9  0
...
```

## 2. 选项 / Options

| 选项 | 体积（3 页） | 依赖 | 结论 |
|---|---|---|---|
| A 现状：Type3 + CharProc 去重 + Flate | 426 KB（142 KB/页） | 0 | 已到顶，见 §1 |
| B 只压 ToUnicode / 换 Deflate 级别 | −6 KB | 0 | 杯水车薪，不动结构 |
| C 第三方子集器（`klippa` / `subsetter` / `harfbuzz-subset`） | ~160 KB | vendor 或 git | **不可用**，见 §4 |
| D 自研 CFF 子集 + Type0/Identity-H | **≈160 KB（≈53 KB/页）** | `read-fonts`（树内） | **采用** |
| E 自研 CFF 子集，CFF 内部 GID **原样保留**（未用 gid 填 `endchar`） | ≈315 KB（105 KB/页） | `read-fonts` | 不达标，见 §3.2 |

## 3. 决定 / Decision

> **PDF 的码空间（CID）冻结成原字体 gid；CFF 内部的 GID 重新密排。**
> `subset_cff()` 只重建 `CharStrings INDEX` + `charset` + `FDSelect`，其余字节原样搬运。

### 3.1 为什么必须"保留编号"（而且保留的是 CID）

文本层的正确性依赖一条链：

```
页面内容流里的 2 字节码  ──Identity-H──▶  CID  ──charset──▶  GID  ──charstring──▶  轮廓
        │
        └──/ToUnicode──▶  UTF-16（可检索/可复制）
```

`/ToUnicode` 的左侧是**码**，`/W` 的下标是 **CID**。如果我们把编号改掉，
这两张表就得跟着重写；重写就要重新对齐 575 个 `(gid, 字符)` 映射——**这正好是
S1 硬承诺的 99.96% 保真度赖以存在的地方**，动它就是拿保真度换体积。

所以冻结编号是对的。**但"编号"在 CFF 里有两种，不能混为一谈**：

| 编号 | 谁看得见 | 能不能重排 |
|---|---|---|
| **CID**（`charset` 的值） | PDF：Identity-H 的码、`/W` 的下标、`/ToUnicode` 的左侧 | **不能**（重排就得改 ToUnicode/`/W`） |
| **GID**（`CharStrings INDEX` 的下标） | **只有 CFF 自己**；PDF 通过 `charset` 间接寻址 | **可以**（`charset` 就是为此存在的） |

`charset` 的定义就是 `GID → CID` 的映射表。既然它存在，就可以让
`GID` 密排（0..575）而 `CID` 仍是原字体的 gid（3、9、63059…）。
PDF 侧看到的一切（码 = CID = 原 gid）**一字节不变**，`/ToUnicode` 与 `/W` 的语义也不变。

### 3.2 为什么不能连 CFF 内部的 GID 一起保留（这条是实测否决的）

引擎能力规格 §4.2 的原始设想是"未用 gid 的 charstring 换成 1 字节 `endchar`，只重建
`CharStrings INDEX`"。**实测否决**：`CharStrings INDEX` 的偏移数组是
`(nGlyphs + 1) × offSize` 字节，而样张用到的最大 gid 是 **63059**（Source Han Serif SC 共 65535 个 gid，
中文码位散落在全表）。保留编号 ⇒ `nGlyphs = 63060` ⇒ 偏移数组 `63061 × 3 = 189,183 B`，
再叠加 63059 个 `endchar`（压缩后≈0）+ 575 份真 charstring。用 `fontTools --retain-gids`
量同一批 gid：

```
retain_gids=False: CFF=162,286  flate=140,072
retain_gids=True : CFF=412,317  flate=278,957   ← 2.25× 非压缩、2.0× flate
```

3 页合计会变成 ≈315 KB = **105 KB/页**，**不达 ≤60 KB/页的目标**（超 75%）。
所以"保留 gid"的收益（ToUnicode 不用改）用 `charset` 就能拿到，不必付偏移数组的钱。

### 3.3 顺带消灭的东西

CID = 原 gid ⇒ 2 字节码空间（65536 格）⇒ `pdf_text.rs` 的 **255 码位分仓机制**
（`CODES_PER_BANK`、`bank_count`、多 `/F0../F2` 字体字典、跨仓 `TJ` 断流）**整体不再需要**：
575 个字形永远不会溢出 65536 格。旧机制是 3 页样张 65.5% 保真的元凶（TD-11），
它的消失不是"顺手删代码"，而是**保真度从"靠分仓兜住"变成"结构上不可能溢出"**。

> 本次不删 `pdf_text.rs` 的 `TextLayer`（Type3 仍是 glyf 字体的兜底路径，见 §5），
> 但 Type0 路径不再依赖它。删分仓是 T-004 的事。

## 4. 为什么不引第三方子集器 / Why Not A Library

| 候选 | 事实 | 结论 |
|---|---|---|
| **`skrifa`** | 只读加载器（`read-fonts` 的表解析 + 轮廓提取 + 度量）。**API 里没有写出路径**——没有 `subset()`、没有序列化、没有 INDEX 写入器 | 不能 |
| **`klippa`（fontations 仓库版）** | 是 `hb-subset` 的 Rust 移植，支持 CFF/CFF2/glyf——**但它没以 lib 形态发布到 crates.io**。crates.io 上的 [`klippa` 0.2.6](https://crates.io/crates/klippa) 是**另一个 crate**：`Geometry clipper using rectangular window`（508 行，与字体无关） | 只能 vendor 或 path 依赖 |
| **`subsetter`** | 只支持 `glyf`（TrueType）；`assets/fonts/` 里的两份字体都是 CFF（`CFF ` 表） | 不可用 |
| **vendor / git 依赖** | `deny.toml`：`unknown-git = "deny"` + `unknown-registry = "deny"`。供应商代码入库还要背"`klippa` 是 hb-subset 血统，D12 的禁 HarfBuzz 是否覆盖子集器"这条裁决 | 为了一个 600 行的写表器付这个代价，不值 |

**已读的那一半就在树里**：`read-fonts 0.47.0`（`skrifa 0.50` 的传递依赖）带
`src/ps/cff/{index,dict,charset,fd_select}.rs`——INDEX 的 `count/get/size_in_bytes`、
DICT 的 `tokens()`、charset 与 FDSelect 的解析全都有。缺的只是**写**（约 300 行）和
**Type2 charstring 的 subr 展开**（`read-fonts` 没有 desubroutinizer，`ps::charstring::evaluate`
是"求值成轮廓命令"而不是"展开成字节流"）。

## 5. 实现轮廓（决定的技术内容）

```
输入：字体 bytes（FontRef::data）+ 用到的原始 gid 集合
输出：裸 CFF 表（不是整个 OTF）→ 直接进 /FontFile3 /Subtype /CIDFontType0C
```

1. **读**：`read_fonts::ps::cff::v1::Cff` → header / Name INDEX / Top DICT / String INDEX / Global Subr INDEX；
   Top DICT 取 `CharStrings`、`charset`、`FDArray`、`FDSelect`、`ROS`（必须是 CID-keyed）。
2. **展开 subr**：自写 Type2 token 走查器把 `callsubr`/`callgsubr` 原地替换成 subr 体
   （栈操作逐字保留；`hintmask`/`cntrmask` 的掩码字节数按"当前已声明 stem 数"复制）。
   为什么必须展开：原字体的 18 个 FD 各有 local subr，合计 **54,004 条 / 1,052,554 B**；
   只搬用到的 FD 也搬不完，全搬则子集比原字体小不了多少。展开后连 `GlobalSubrs` 一起清空。
   实测（`fontTools` 同一批 gid）：展开 **flate 123,640** 比留 subr 的 **140,072 更小**——CJK
   字形之间本来就有大量重复，展开后 DEFLATE 自己就能吃掉。
3. **重排**：`gid 0 = .notdef`，其余按原 gid 升序密排；
   `charset[new_gid] = 原 gid`（format 0，`1 + 2·n` 字节）；
   `FDSelect[new_gid] = 原 FDSelect[原 gid]`（format 0，`1 + n` 字节）；
   `FDArray` / 各 `Private DICT` 保留（去掉 `Subrs` 项），`FD` 归属不动。
4. **布局重建**：header + Name + **Top DICT（重写 6 个偏移）** + String + GlobalSubr(空) +
   charset + FDSelect + CharStrings INDEX + FDArray INDEX + 各 Private DICT。
   偏移用"先算再迭代"两遍收敛（DICT 里 int 的字节宽度随值变化，一遍算不准）。
5. **PDF 侧**：`/Type0` + `/Encoding /Identity-H` + `/DescendantFonts [CIDFontType0]`
   + `/FontFile3 /Subtype /CIDFontType0C` + `/W` 稀疏数组（只列用到的 CID）。

**刻意不写 `/CIDToGIDMap`**：PDF 32000-1 Table 116 明确它只对 `CIDFontType2` 有效。
`CIDFontType0` 的 CID→GID 由 CFF `charset` 承载。我们**恰恰**重排了 GID，
写 `/Identity` 会让实现不严谨的阅读器把 CID 当 GID 用——那是唯一一种能让这份 PDF
渲染错的方式，而不写就根本不存在这个歧义。

## 6. 降级风险 / Risk

**子集写错 = 字体渲染坏**，且坏法比"体积大"恶劣得多：

| 风险 | 症状 | 闸门 |
|---|---|---|
| charstring 展开时 `hintmask` 掩码长度算错 | 字形后半截乱线 / 整页空白 | 逐 gid **逐点**比对轮廓（`tests/pdf_subset.rs`），575 个 gid 全对才绿 |
| DICT 偏移写错 | 阅读器整份字体拒绝加载（`pdffonts` 报 `Syntax Error`） | `pdffonts` 必须 `emb=yes sub=yes uni=yes`；`pdftoppm` 必须能出图 |
| `charset` / `FDSelect` 与 charstring 顺序错位 | 字变成别的字（**最坏的一种：看起来能读，但字错了**） | `pdftotext` 必须与改前**逐字节相同**（`cmp`）；300 dpi 像素差 < 0.1% |
| 子集漏掉某个 gid | 该字变豆腐/空白 | 内容流字形码总数 == 排版字形实例数（已有断言）；轮廓比对覆盖全部用到的 gid |

**闸门是可执行的，不是承诺**：`cargo test -p matia-core --test pdf_subset` 的
`test_subset_outlines_match_original_point_by_point` 逐点比轮廓；
`scripts/sample.sh` 的序列比对守 99.96%；`cmp` 守逐字节相同。

**兜底**：库里 `layout_to_pdf` 保留 Type3 路径——字体**没有 `CFF ` 表**（TrueType/glyf，
将来的粗体字面可能走这条）时自动回退，行为与 ADR 之前完全相同。
即"子集器坏了"不会让任何一份 PDF 从"能出"变成"出不来"，只是体积回到 142 KB/页。

## 7. 后果 / Consequences

**实测（2026-12-12，`out/i2/`，`assets/fonts/SourceHanSerifSC-Regular.otf`）**

| 指标 | 改前（Type3） | 改后（Type0 + CFF 子集） |
|---|---|---|
| 3 页样张 | 426,520 B = **142,173 B/页** | **163,576 B = 54,525 B/页** |
| 12 页文档（样张 ×4） | 40 KB/页 量级 | **213,857 B = 17,821 B/页** |
| CFF 子集体积 | —（各自 593 条 CharProc 流） | **151,794 B**（578 字形，含 .notdef） |
| 流对象数 | 599 | **9** |
| `pdffonts` | `Type 3 / emb=yes **sub=no** / uni=yes` ×4 | `CID Type 0C / Identity-H / emb=yes **sub=yes** / uni=yes` ×1 |
| 字形位置（4848 个实例逐个模拟） | 基准 | **逐个相同（0 处差异）** |
| 文本层字符序列 | 4846/4848（99.96%） | **4846/4848（同）**；非空格字符逐字节相同 |

**正面**：体积 3.7× / 字体从 593 条流变 1 条、对象表从 599 降到 9；`sub=yes` 补齐了 C-08 在字体上的
唯一缺口；字形几何进入字体引擎（可缓存、可 hinting），不再是"一堆路径算子"。

**两条必须写下来的实测偏差**（都不是文字层退化，但会改变别人的比对基线）：

1. **300 dpi 像素差 6.7–7.3%**（阈值 0.1%）。原因不是几何：把两张 300 dpi 图各做 3 px 高斯模糊后，
   **差分 > 32 的像素占比 = 0.0000%**（最大差 30/255）；逐个字形位置模拟也 0 差异。差的是
   **栅格化路径**——Type3 是"路径填充"，Type0 是"字体光栅化"（hinting + 亚像素定位）。
   **这个阈值对"走真字体"这一改动本质上不可达**：任何把路径换成字形的实现都会得到同一量级。
2. **poppler 的默认（阅读顺序）抽取多出 531 个空格**（12,036 → 12,567 B）。
   非空格字符 4846 = 4846、顺序一致；`mupdf`（`mutool draw -F txt`）**逐字节相同**；
   `pdftotext -raw` 也不插空格。成因在 poppler 的 `TextPage::addChar`/`TextLine::coalesce`：
   它用"字符边界框 + 0.1 em 阈值"判断词边界，而本样张两端对齐后字间有 1.113 pt（0.106 em）的间隙，
   **恰好越过 0.1 em**；Type3 字体下同一间隙没触发，是 poppler 对不同字体类型的 advance 取值差异。
   若要连空白也逐字节相同，唯一干净的杠杆是**把 `TJ` 位移改写成 `Tc`（字符间距）**——
   poppler 会在算 gap 前把 `Tc` 扣掉；那要重写内容流的位移编码，属于独立一步（未做）。

**负面**

- 自研 ~600 行（子集器 + charstring 展开）要在仓库里长期维护；
  它服务的 CFF 特性面也仅限于 Source Han 这一族（CID-keyed、无 CFF2、无变体）。
  **不追求通用**：遇到 `ROS` 缺失、CFF2、CFF 里带 `Encoding`（非 CID）的字体一律**回退 Type3**，
  宁可体积大，也不猜。
- 子集是"一次 layout 一次"的确定性操作，但代价是每次导出多一次 ~575 个 charstring 的
  展开+压缩（实测见 T-003 交付报告；`budget::EXPORT_PDF` 不变）。

**需要监控**：`pdftotext` 字节数（S1 硬承诺 12,036 B）、`sub=yes`、
单页体积（`tests/pdf_size.rs` 从 300 KB 收紧到 **60 KB/页**）。

## 8. 如果这条被推翻

若阅读器兼容性出问题（非 identity `charset` 被某个查看器误读），退路是 **CID 也密排**：
`charset` 全 identity，`/ToUnicode` 与 `/W` 用"原 gid → 新 CID"的映射重写一次。
体积不变（charset 少 1,152 B），**代价是 ToUnicode 从"不用改"变成"重写一次"**——
也就是把 §3.1 想避免的那件事重新做一遍。这条路留着，但默认不走。
