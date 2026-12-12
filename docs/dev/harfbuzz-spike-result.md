# HarfBuzz 接入 spike 结论（T-20）

> 状态：**已通过**（2026-12-12，M1）。三件事都做了实测，数据在下面，复现命令在文末。
> 前置：ADR-0018 §3.3.0（`engine-capability-spec.md`）；代码：`crates/matia-core/src/shape/spike.rs`
> + `crates/matia-core/tests/shape_spike.rs`（9 条测试全绿）。

## 0. 一句话结论

**能编、能排阿语、中文在 1/8pt 网格上与 cmap 路径逐 milli 相同** —— 但 spike 推翻了两条写在
ADR/规范里的前提假设，[第 4 节](#4-两条被实测推翻的前提) 是这份文档最该被读的部分。

| 项 | 结论 | 证据 |
|---|---|---|
| 编进仓库 | ✅ `harfrust 0.16.2`（纯 Rust），`cargo tree` 与已有 `read-fonts 0.47` **同一份**，不引入第二套字体栈 | §1 |
| 阿拉伯文连写 | ✅ 11 码点 → 10 字形，与 HarfBuzz 官方 `arabic-fallback-shaping.tests` 第 1 行**逐字形完全一致**（gid / cluster / advance / offset 四项） | §2 |
| 中文几何等价 | ✅ 10.5pt（仓库正文默认）下 50 字形的 gid 与 advance **逐 milli 相同**；⚠️ 非 1/8pt 网格的尺寸下 **cmap 路径自己偏 1–15 milli**，不是 HarfBuzz 的锅 | §3 |
| 定点换算 | ✅ `hb266_to_milli` 10000 个随机 i32 **逐位等于**浮点参考；⚠️ 规范里"往返误差 ≤1 milli"数学上不可能，真上界是 8 | §4 |

## 1. Step 1：三个候选的实测

环境：macOS 26.3 / Apple Silicon (arm64) / `rustc 1.92.0`（`rust-toolchain.toml` 钉死）/
Xcode CLT clang 17。每个候选各建一个**独立的临时 crate**（`/tmp/m1-spike/sizebench/<候选>`，
release + `lto="thin"` + `codegen-units=1`，与仓库 `[profile.release]` 一致），
且**真的调用它的整形 API**（否则链接器把库丢掉，测出来的二进制大小是假的）。

| 候选 | 版本 | 编得过 | 从零 release 构建 | 产物二进制 | 二进制增量 | `cargo tree` 行数 | 需要的系统依赖 |
|---|---|---|---|---|---|---|---|
| （基线：只有仓库已有的 skrifa/read-fonts） | 0.50 / 0.47 | ✅ | 39.2 s | 472 040 B | — | 39 | 无 |
| `harfbuzz_rs` | 3.0.1（+`harfbuzz-sys` 0.8） | ✅ | **104.8 s** | 1 504 312 B | **+1.03 MB** | 7 | **C++ 编译器**：`cc` 把内置的 libharfbuzz C++ 源码现场编译（无需系统装 `libharfbuzz.so`，但必须能编 C++） |
| `harfrust` | 0.16.2 | ✅ | 76.5 s | 1 615 672 B | **+1.14 MB** | 38 | **无**（纯 Rust） |
| `rustybuzz` | 0.20.1 | ✅ | 12.6 s¹ | 1 145 832 B | **+0.67 MB** | 14 | **无**（纯 Rust，自带 `ttf-parser`） |

¹ `rustybuzz` 的 demo 不依赖 skrifa（它自带 `ttf-parser`），所以从零构建最快；
但那条路意味着仓库里**并存两套字体表解析器**（`read-fonts` + `ttf-parser`），
体积省下的 0.47 MB 换的是"同一份字体被两个库解析出两种结果"的风险。

**进仓库后的增量**（`CARGO_TARGET_DIR=target/m1`）：`cargo clean -p harfrust` 后
release 重建 `matia-core` 并重链全部下游 = **62.9 s**（debug 首次跑测试含编译 harfrust = 19.0 s）；
全 workspace release 冷构建 2 m 48 s，`matia-cli` = 1 388 984 B。

**⚠️ 今天的"仓库二进制增量"其实是 0，别拿 §1 表的 +1.14 MB 当发行版体积。**
`matia-cli` 里查不到任何 harfrust **代码**符号（`nm --defined-only | grep -c harfrust` = 0，
只有 3 行 debug-map 记录）：唯一引用它的是 `shape/spike.rs`，而 spike 只有测试在用，
链接器把整块丢了。真实增量要等 T-22 把它接进 `line/`/`layout/` 才出现。

### 决定：用 `harfrust`，不用 ADR 首选的 `harfbuzz_rs`

ADR-0018 写的是"优先 `harfbuzz_rs`，若构建/分发受限则退 `harfrust`"。spike 的判定是
**推翻条件已经命中**，理由按权重排序：

1. **鸿蒙交叉编译是硬阻塞——已实测，不是推论。** 两个候选各跑一次
   `cargo check --target aarch64-unknown-linux-ohos`（`RUSTUP_TOOLCHAIN=1.92.0`）：

   - `harfbuzz_rs 3.0.1`：**失败**。`harfbuzz-sys` 的 build.rs 用 `cc` 现场编 C++，
     交叉编译必然撞在缺 OHOS sysroot 上：
     ```
     cargo:warning=.../clang/17/include/inttypes.h:24:15: fatal error: 'inttypes.h' file not found
     error occurred in cc-rs: ... "c++" ... "--target=aarch64-unknown-linux-ohos" ...
                         "-c" "harfbuzz/src/harfbuzz.cc"
     ```
   - `harfrust 0.16.2`（**整个 `matia-core`**）：**通过**，
     `Finished dev profile ... in 11.41s`（read-fonts / skrifa / harfrust / matia-core 全部 check 通过）。

   ADR-0018 §"推翻条件"第一行就是这一条，判定命中。
2. **不引入第二套字体解析栈。** `harfrust 0.16.2` 依赖 `read-fonts ^0.47` —— 与本 crate
   已钉的 `read-fonts 0.47` / `skrifa 0.50` **同一份**（`cargo tree` 里 read-fonts 只出现一次）。
   `harfbuzz_rs` 和 `rustybuzz` 都会带进第二套（前者 C++ 自己解析，后者 `ttf-parser`）。
   这直接决定 T-24 缓存键、T-23 簇语义能不能和 `outline.rs` 共用同一份字形表。
3. **版本对齐 HarfBuzz 上游主版本。** `harfrust` README 声明 "Matches HarfBuzz 15.2.0"，
   本机 Homebrew `hb-shape` 正好是 **15.2.0** —— 官方 `.tests` 期望值可以直接用它核对
   （§2 就是这么做的），差分不掉进"版本不同所以数不一样"的泥潭。
4. **能力覆盖的缺口可以量化，不是"不知道"。** `harfrust` 明确不做 graphite、不做
   FreeType/CoreText 集成、不支持部分 experimental 特性；这三项本仓库都不需要
   （我们不做 graphite 字体、字体自带轮廓、不做 boring-expansion）。
   `vert/vrt2` 竖排变体是 font 表驱动的 OpenType 特性，`harfrust` 的 OpenType shaper 走同一套
   GSUB，不属于它缺失的三项。
5. 代价（诚实记账）：`harfrust` 的**已知缺陷清单**是上游 `HARFBUZZ.md`；
   它是 0.x 版本，API 会breaking。缓解：`shape/` 是唯一使用点，换库只影响本目录（ADR-0018 第 6 项的
   架构承诺），且 `#[deny(missing_docs)]` 迫使每次升级都重新读一遍签名。

> 若日后鸿蒙侧拿到了可用的交叉 C++ 工具链、且需要 `vert/vrt2` 之外只有 libharfbuzz 才有的能力
> （graphite / 某些 experimental），再回到本 ADR 重议；**不许**退到自研 shaping。

## 2. Step 2：阿拉伯文连写验证

### 字体：用什么、从哪来、能不能商用

| 项 | 值 |
|---|---|
| 文件 | `crates/matia-core/tests/data/hb-arabic-fallback.ttf`（6 332 B） |
| 字体内部名 | **Droid Arabic Naskh Regular**（`upem = 2048`） |
| 来源 | HarfBuzz 官方测试套件：`test/shape/data/in-house/fonts/df768b9c257e0c9c35786c47cae15c46571d56be.ttf`（raw.githubusercontent.com，原样下载，未改一字节） |
| `sha256` | `584bce118fc2ad4e15ba4f7ceb36bddcb8b7972c91212dbcf0fb5b1ff11a139f` |
| **授权** | **Apache-2.0**（Droid 字体族）。可以随仓库走、可以进发行版。 |

**为什么不用 `assets/fonts/` 里的两个思源**：思源宋体/黑体 SC 的 cmap 里没有阿拉伯文
（`grep` 不到 U+0600–U+06FF 的字形），拿它测阿语只会得到一屏 `.notdef`。
**为什么不用系统字体**：`/System/Library/Fonts/` 下确实有 `GeezaPro.ttc` / `Al Nile.ttc` /
`Baghdad.ttc` 等阿语字体，实测都能排（`السلام عليكم` 12 码点 → 11 字形，有连字），
但它们是 **Apple 专有授权** —— 可用于本机验证，**不可进仓库、不可进发行版**。
所以仓库内的阿语回归用 Apache-2.0 的 HarfBuzz 测试字体；系统字体只在本文档里作为旁证。

### 期望值从哪来（不是"跑一遍存下来"）

取自 HarfBuzz 官方 `test/shape/data/in-house/tests/arabic-fallback-shaping.tests` **第 1 行**：

```text
../fonts/df768b9c….ttf;;U+0633,U+064F,U+0644,U+064E,U+0651,U+0627,U+0651,U+0650,U+0645,U+062A,U+06CC;
[uni06CC.fina=10+1655|uni062A.medi=9+868|uni0645.init=8+1098|uni0650=2@148,0+0|uni0651=2@187,736+0|
 uni064E=2@883,1259+0|uni0651=2@922,736+0|uni06440627.fina=2+1470|uni064F=0@629,-10+0|uni0633.init=0+1585]
```

gid 由 `hb-shape --font-funcs=ot --no-glyph-names --output-format=json` 独立核对
→ `[22,20,8,16,17,14,17,11,15,4]`，与上面的字形**名**一一对应。

### 实测结果（`harfrust`，字号取 2.048pt 使 `scale == upem == 2048`，输出数值即设计单位）

| # | gid | cluster | advance | offset | 官方字形名 | 形态 |
|---|---|---|---|---|---|---|
| 0 | 22 | 20 | 1655 | (0,0) | `uni06CC.fina` | **fina** |
| 1 | 20 | 18 | 868 | (0,0) | `uni062A.medi` | **medi** |
| 2 | 8 | 16 | 1098 | (0,0) | `uni0645.init` | **init** |
| 3 | 16 | 4 | 0 | (148,0) | `uni0650` | mark |
| 4 | 17 | 4 | 0 | (187,736) | `uni0651` | mark |
| 5 | 14 | 4 | 0 | (883,1259) | `uni064E` | mark |
| 6 | 17 | 4 | 0 | (922,736) | `uni0651` | mark |
| 7 | 11 | 4 | 1470 | (0,0) | `uni06440627.fina` | **fina**（lam-alef 连字，2 码点→1 字形） |
| 8 | 15 | 0 | 0 | (629,-10) | `uni064F` | mark |
| 9 | 4 | 0 | 1585 | (0,0) | `uni0633.init` | **init** |

- **11 个码点 → 10 个字形**（连写发生）；4 个 mark 的 advance = 0、只靠 offset 贴基字
  —— 这正是 ADR-0018 第 2 项"advance 与位置分离"的直接证据。
- 形态计数：`init` ×2、`medi` ×1、`fina` ×2、`isol` ×0（全连写文本里不该出现 isol）。
- **四项全等**：gid / advance / x_offset / y_offset 与官方期望**逐项相同**。
- 簇索引的差异说清楚：官方 `.tests` 用 `--unicodes=` 喂码点，cluster 是**码点下标**
  （10,9,8,2,…）；`harfrust` 吃 `&str`，cluster 是 **UTF-8 字节下标**。这 11 个码点全是 2 字节，
  所以字节簇 = 码点簇 × 2 = `[20,18,16,4,…]`。这不是实现差异，是 ADR-0018 第 3 项
  "cluster 是字节索引"的既定语义 —— **T-23 的禁则按簇判定必须按这个下标切 `&text[..]`**。

## 3. Step 3：中文几何等价

样本：`docs/sample/lesson.txt` 里前 **50 个汉字**
（`第三章二次函数二次函数的图像是一条抛物线…在…用法当`），字体 `assets/fonts/SourceHanSerifSC-Regular.otf`
（OFL-1.1，`upem = 1000`）。逐字比 `outline::glyph_for` + `outline::advance`。

| 字号 | 在 1/8pt 网格？ | gid 序列 | advance | 行宽（50 字） |
|---|---|---|---|---|
| 10.5 pt = 10 500 milli（**仓库正文默认**） | ✅（10 500 = 672/64） | 全等 | **逐 milli 全等** | 525 000 milli-pt |
| 11.0 pt = 11 000 milli | ✅ | 全等 | **逐 milli 全等** | 550 000 milli-pt |
| 10.0 pt = 10 000 milli | ✅ | 全等 | **逐 milli 全等** | 500 000 milli-pt |
| 12.345 pt = 12 345 milli | ❌ | 全等 | HarfBuzz = 精确值；**cmap 偏 −1 milli** | — |
| 12.3 pt = 12 300 milli | ❌ | 全等 | HarfBuzz = 精确值；**cmap 偏 −3 milli** | — |
| 9.9 pt = 9 900 milli | ❌ | 全等 | HarfBuzz = 精确值；**cmap 偏 −9 milli** | — |

**"精确值"的定义**：`round(设计单位 × size_milli / upem)`（整数有理运算）。
`harfrust` 在 `scale = size_milli` 下给出的就是这个值，**零误差**。

### 差在哪：不是 HarfBuzz 应用了 kern，是**cmap 路径自己就是 26.6 量化**

两个独立原因，必须分开记账：

1. **拉丁字母会被 kern 改变（这是 ADR-0018 想要的效果，不是 bug）。**
   思源宋体对 `(A,V)` 有 kern：`A` 的 advance 在 cmap 路径是 7539 milli，
   默认特性下 HarfBuzz 给 **6153**（压掉 1386）；加 `kern=0` 后**回到 7539**。
   → 这条同时是中文等价测试的**负控制**：如果整形根本没生效，这个数不会变。
   **⚠️ 后果：ADR-0018 验收第 2 条"中英混排样张 PDF 与改前几何不变"在默认特性下必然不成立**
   —— 只要行里有拉丁字母，几何就会变（变好，但确实变了）。T-25 必须先定
   "中文文本默认开不开 kern/liga"，再谈"几何不变"。

2. **纯中文也会差 1–15 milli，但错的是 cmap 路径。**
   `outline::advance` 走 `skrifa::GlyphMetrics::advance_width`，其结尾是
   `self.fixed_scale.apply(advance)`，而 `Size::fixed_linear_scale` 的注释明写
   "FreeType computes a 16.16 scale factor that converts to **26.6**"
   （`skrifa-0.50/src/instance.rs:52-59`）。也就是说 **cmap 路径把 ppem 截断到 1/64pt**
   （`floor(size_pt × 64)`，不是四舍五入）：
   - 9.9pt → `floor(633.6) = 633` → 633/64 = 9.890625pt，比 9.9 少 9.375 milli；
   - 12.3pt → `floor(787.2) = 787` → 少 3.125 milli；
   - 10.5pt → `672` 整除 → **0 误差**（这就是为什么仓库默认字号下"等价"成立）。
   5–20pt 扫 1501 档（步长 0.01pt）：**1440 档有偏差，最大 15 milli（@5.14pt），
   且 0 档偏大** —— 偏差是**单边**的（cmap 永远偏小）。40 字一行 @9.9pt 会短 0.375pt。

   **结论：ADR-0018 验收第 2 条"任意尺寸几何不变"做不到，因为参考路径自己不稳。**
   正确的门是：① 在 **1/8pt 网格**上断言逐 milli 相等（今天已绿）；
   ② 其它尺寸用**黄金样张 + ADR-0011 第 1 层像素比对**兜，不要断言"数学等价"。

## 4. 两条被实测推翻的前提

### 4.1 "HarfBuzz 内部是 26.6 定点" —— 不是。26.6 是调用方选的

`hb_font_set_scale(font, S, S)` 之后，HarfBuzz 输出的是 `round(设计单位 × S / upem)`，
一个**普通整数**。"26.6" 只在把 `S` 设成 `字号(pt) × 64` 时才出现。实测（思源宋体 `A`，
设计单位 718，@10.5pt）：

| `S` 的取法 | HarfBuzz 输出 | 换成 milli | 与精确值 7539 的差 |
|---|---|---|---|
| `S = 10 500`（= `size_milli`） | 7539 | **7539** | **0** |
| `S = 672`（= 10.5 × 64，即 26.6 路线） | 482 | 7531（`hb266_to_milli(482)`） | **−8** |

**所以 `shape/` 的正确约定是 `S = size.milli()`，不是 `S = size×64` 再 `hb266_to_milli`。**
后者的误差来自 HarfBuzz 先把 `du×S/upem` 舍入到 1/64pt（半格 = 7.8125 milli）。

**而且这个坑纯中文用例抓不到**：CJK advance 恰好 1em，10.5pt 下 `672` 整除，
两条路都是 10 500 —— 只有**西文字形**（任意 advance）才能暴露。
→ T-22 的验收用例必须含拉丁/阿语，纯中文回归是**盲的**。

`hb266_to_milli` 仍然保留（STD-A16 单实现不变）：外部若给了 1/64pt 的值（比如
HarfBuzz 默认 `scale=upem` 时别人自己乘过 64），还是要用它换算。只是**生产主路径不走它**。

### 4.2 "往返误差 ≤ 1 milli"（`engine-capability-spec` §3.3.1 判据 2）—— 数学上不可能

`milli_to_hb266` 的量化步长是 `1000/64 = 15.625` milli，半格 7.8125。
往返误差上界是 **8 milli**，实测（`|x| ≤ 16e6`，步长 997）最大 **8**。
判据该改成"≤ 8"。**代码是对的，判据写错了** —— 别为了让测试变绿去改公式。

## 5. Step 4：定点换算对拍

`hb266_to_milli` 是 T-21（`shape/units.rs`）的实现，spike **不复写**，只做对拍：

| 检查 | 结果 |
|---|---|
| `23 → 359`（任务书定值） | ✅ `(23×1000+32)/64 = 359` |
| `64 → 1000` / `-64 → -1000` / `0 → 0` | ✅ |
| `±1 → ±16`（半格进位，远离零） | ✅ |
| **10000 个伪随机 i32 vs 浮点参考** | ✅ **10000/10000 逐位相等**，最大偏差 **0** milli（其中 9361 个落在饱和区） |
| 饱和：`i32::MAX/MIN`、`±137 438 954` | ✅ 饱和不回绕；`±137 438 953` 仍在安全区内（= ∓2 147 483 641） |
| 往返：`|x| ≤ 16e6` | 最大 8 milli（见 §4.2） |

## 6. 对后续任务的难度评估（做完才敢说的话）

| 任务 | 原估 | 实际难度 | 判断依据 |
|---|---|---|---|
| **T-21** 单位换算 | 已在做（M2） | **低** | spike 已把实现路径验完；唯一要改的是两条文档前提（§4.1 的 `S` 约定、§4.2 的上界 8）。1 人日以内。 |
| **T-22** `Token` 吃 `x_offset/y_offset` + `advance` 与位置分离 | 中 | **中，但比预估多两块隐藏工作量** | ① 结构性改动本身不难（`Token` 加两字段、`place_line` 用 `adv` 而非 cmap 宽度）；② **难在"几何不变"的门**：cmap 路径与 HB 路径在非 1/8pt 网格上必然差 1–15 milli，所以"改前改后逐字节相同"这条门**做不出来**，必须先改验收口径（黄金样张 + 1/8pt 网格断言）；③ 西文的 kern 会让行宽变化，样张必然要重新 bless —— 这是**产品决策**（T-25），不是工程细节。**估 3–4 人日，其中一半花在定口径上。** |
| **T-23** 禁则按簇判定 | 中 | **中偏高** | 簇是**字节**下标（spike 已实测确认），所以 `tokenize_items` 的整个下标空间要从"字符下标"换成"字节区间"，而 `BreakToLine`/行号映射、`ToUnicode` 反向映射都依赖它；阿语 RTL 还会让"字形顺序 ≠ 文本顺序"，禁则判断必须**按文本逻辑序**而不是按输出序。另外 `cluster` 在 ligature 里会重复（实测 cluster 4 有 4 个字形）——"一个 token 一个 Box"的契约要重写成"一个**簇**一个 Box"。**估 3–5 人日，风险在 RTL 与 mark 附着的回归面。** |

另外两条**给规划者的硬提示**：

1. **缓存键（T-24）必须含 `size_milli`，不能只含字号 pt 的浮点形式** —— 否则 10.5 与 10.5000001
   会共键，而 §3 已证明尺寸对 advance 的影响是 milli 级的。
2. **`f32` 不许再出现在新的整形边界上**：spike 的 `shape/spike.rs` 里 f32/f64 命中数 = 0，
   全部整数；`harfrust` 的 `ShaperFont::set_scale(i32)` 天然支持。

## 7. 复现

```bash
export CARGO_TARGET_DIR=target/m1

# 9 条 spike 测试（阿语官方用例 / 中文等价 / 定点对拍 / kern 负控制 / 26.6 陷阱）
cargo test -p matia-core --test shape_spike -- --nocapture

# 官方期望值的独立核对（需要 homebrew harfbuzz，本机 15.2.0）
hb-shape --font-funcs=ot --no-glyph-names \
  crates/matia-core/tests/data/hb-arabic-fallback.ttf \
  --unicodes=U+0633,U+064F,U+0644,U+064E,U+0651,U+0627,U+0651,U+0650,U+0645,U+062A,U+06CC

# 26.6 陷阱的直接复现（A @10.5pt：7539 / 482 / 7531）
S=assets/fonts/SourceHanSerifSC-Regular.otf
hb-shape --font-funcs=ot --no-glyph-names --font-size=10500 "$S" --unicodes=U+0041
hb-shape --font-funcs=ot --no-glyph-names --font-size=672   "$S" --unicodes=U+0041
```

## 8. 这次 spike **没**做的事（口径纪律：已决定 ≠ 已支持）

- **没有**把 shaping 接进 `line/` / `layout/` / `page/` / `render/`。今天生产路径仍然是 cmap。
  `grep -rn 'harfrust' crates/*/src --include=*.rs` **只命中 `shape/spike.rs`**（4 处，全是 use/类型）；
  `shape/mod.rs` 与 `shape/units.rs` 命中 0。
- **没有**做 features 开关（T-25）、缓存（T-24）、竖排 `vert/vrt2`、变体选择。
- **没有**跑 `cargo deny check bans` —— 本机没装 `cargo-deny`（`which cargo-deny` 为空），
  `make gates` 也不含这一步。`deny.toml` 的 bans 已按 ADR-0018 清空，但**这条门仍需在装了
  cargo-deny 的机器/CI 上实际跑一次**才算验证。
- 阿语只用**官方测试字体**验了官方用例 + 旁证（系统 Geeza Pro 上 `السلام عليكم` 12 码点→11 字形）；
  **没有**引入任何阿语生产字体 —— 那需要走 `assets/fonts/FONTS.md` 的授权流程（OFL 的
  Noto Naskh Arabic 是可选候选，实测该字体对 `لا` **不做** lam-alef 连字，是分解形态，
  验收时要按字体而非按语言写断言）。

## 9. 协作备注（并行开发）

- `shape/mod.rs` 由 T-21（M2）主笔；T-20 只往里面加了 `pub mod spike;` 一行。两个任务在同一棵树上，
  提交顺序由 M2 先提、T-20 后提，避免"HEAD 有 `pub mod spike;` 但 `spike.rs` 未跟踪"的断编译态。
- `tools/api-surface.txt`（R8 公开面基线）由 spike **手工插 3 行**（`shape/spike.rs` 的
  `new` / `shape` / `units_per_em`），**没有**跑 `--gen-api-surface`：该脚本按 key 去重输出，
  而 `matia-core/render/cff.rs postscript_name` 在基线里有两行（`impl` 方法 + 自由函数同名），
  重新生成会让它变成"新增"，把 R8 误判成红。
