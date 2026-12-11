# 字体清单（OFL / Apache-2.0）

> 商业发行**只允许**使用本文件列出的字体（开发规范 §9；PRD §7.4）。
> 严禁捆绑方正、汉仪、微软雅黑、宋体等商业字体。

| 用途 | 字体 | 许可证 | 文件 | sha256 |
|---|---|---|---|---|
| 正文中文 | 思源宋体 SC（Source Han Serif SC） | OFL-1.1 | `SourceHanSerifSC-Regular.otf` | `ff80afff645eff9777f61f5969589eda3a439cb0e4bd0d0760c7b5124b5bbb67` |
| 标题中文 | 思源黑体 SC（Source Han Sans SC） | OFL-1.1 | `SourceHanSansSC-Regular.otf` | `f1d8611151880c6c336aabeac4640ef434fa13cbfbf1ffe82d0a71b2a5637256` |
| 装饰/封面 | 霞鹜文楷（LXGW WenKai） | OFL-1.1 | `LXGWWenKai-Regular.ttf` | `PENDING_SHA256` |
| 回退/测试 | Noto Sans CJK SC | OFL-1.1 | （仅测试用，不内置） | — |

## 当前状态（2026-12-11）

| 项 | 状态 |
|---|---|
| 生产字体文件 | ⚠️ **已入库 2/3**：思源宋体 SC（24.5MB）+ 思源黑体 SC（16.5MB）已取得并校验；霞鹜文楷（仅封面装饰用）待补 |
| S1（读真实度量） | ✅ **已用生产字体通过**（思源宋体 SC Regular），并与系统字体对照 |
| 交叉验证 | ✅ 两个独立实现结果完全一致：`skrifa`（Rust）vs `tools/ttf-metrics.py`（纯 struct 解析） |

S1 实测（**思源宋体 SC Regular**，upem=1000，10pt）：

| 字符 | gid | adv(units) | @10pt (1/1000pt) |
|---|---|---|---|
| 永 | 1894 | 1000 | 10000 |
| 中 | 1416 | 1000 | 10000 |
| ，(U+FF0C) | 744 | **1000** | 10000 |
| A | 36 | 693 | 6930 |
| 0 | 19 | 469 | 4690 |

> 附带确认：全角标点 advance = 1em，所以 PRD §6.3 的"挤压到 0.5em"不是优化而是**必需**。

## 落地步骤（spike D1）

```bash
bash tools/fetch-fonts.sh          # 自动按 github → jsdelivr 顺序尝试
bash tools/fetch-fonts.sh --verify # 校验 sha256
```

网络受限时的备选（本机实测 `registry.npmmirror.com` 可达）：见脚本开头的提示。

下载后把 sha256 填进上表、删除 `PENDING_SHA256`。

## 校验

`cargo deny` 不检查字体文件，所以用仓库内脚本兜底：

```bash
cd assets/fonts && shasum -a 256 -c SHA256SUMS
```


## 仓库体积提示

思源宋体 SC Regular 单文件 24.5MB。三个字重/字体全入库后仓库约 55MB。
建议启用 **Git LFS**（`git lfs track "assets/fonts/*.otf" "assets/fonts/*.ttf"`），
否则 clone 会变慢；若坚持不用 LFS，则把字体放到 Release 资产里，仓库只留 `SHA256SUMS`。
