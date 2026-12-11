# 字体清单（OFL / Apache-2.0）

> 商业发行**只允许**使用本文件列出的字体（开发规范 §9；PRD §7.4）。
> 严禁捆绑方正、汉仪、微软雅黑、宋体等商业字体。

| 用途 | 字体 | 许可证 | 文件 | sha256 |
|---|---|---|---|---|
| 正文中文 | 思源宋体 SC（Source Han Serif SC） | OFL-1.1 | `SourceHanSerifSC-Regular.otf` | `PENDING_SHA256` |
| 标题中文 | 思源黑体 SC（Source Han Sans SC） | OFL-1.1 | `SourceHanSansSC-Regular.otf` | `PENDING_SHA256` |
| 装饰/封面 | 霞鹜文楷（LXGW WenKai） | OFL-1.1 | `LXGWWenKai-Regular.ttf` | `PENDING_SHA256` |
| 回退/测试 | Noto Sans CJK SC | OFL-1.1 | （仅测试用，不内置） | — |

## 落地步骤（spike D1）

```bash
cd assets/fonts
# 下载（示例地址，实际以官方发布页为准）
curl -LO <SOURCE_HAN_SERIF_URL>
curl -LO <SOURCE_HAN_SANS_URL>
curl -LO <LXGW_WENKAI_URL>
shasum -a 256 *.otf *.ttf | tee SHA256SUMS
```

下载后把 sha256 填进上表、删除 `PENDING_SHA256`。

## 校验

`cargo deny` 不检查字体文件，所以用仓库内脚本兜底：

```bash
cd assets/fonts && shasum -a 256 -c SHA256SUMS
```
