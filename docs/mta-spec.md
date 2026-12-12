# `.mta` 文档格式规范 v3（公开，当前版本）

> 本规范**对外公开**（PRD 铁律 5 / ADR-0007）。任何人可以实现读写器，无需授权。
> 变更遵循"只加不删"；完整字段定义见《Matia-产品需求文档 v2.0》附录 B。

## 1. 容器

`.mta` 是一个 **ZIP** 文件（推荐 DEFLATE，兼容 STORE）。

| 条目 | 必需 | 说明 |
|---|---|---|
| `manifest.json` | ✅ | 版本、标题、加密标记、必需特性 |
| `content.json` | ✅ | 语义树 |
| `styles.json` | — | 文档级样式表 |
| `resources/**` | — | 字体（仅在显式嵌入时）/ 位图 |
| `history/**` | — | 版本快照与操作日志 |
| `meta/checksums.txt` | — | sha256 清单（只防损坏，不防篡改） |

## 2. manifest.json

```json
{
  "format_version": 3,
  "engine_version": "0.1.0",
  "created": "2026-12-11T00:00:00Z",
  "modified": "2026-12-11T00:00:00Z",
  "title": "文档标题",
  "author": "AUTHOR_NAME",
  "template": "jiaofu-16k-2col",
  "encrypted": false,
  "checksums": "meta/checksums.txt",
  "features_required": ["footnote", "crossref", "math", "exercise", "multicolumn"]
}
```

- `format_version`：整数，当前 **3**；引擎至少能读 `当前 - 2`（即 1、2、3）
- `features_required`：读者不支持其中任一特性时**必须拒绝打开**，不得静默降级。读取器（编辑器 / 壳层）在打开时必须执行本检查；CLI 的 `verify --strict` 提供同一判据供脚本使用
- `encrypted: true` → 整个 zip 用 AES-256-GCM，密钥由口令经 Argon2id 派生

## 3. content.json（语义树）

节点必须有唯一 `id`（`前缀-4位序号`），顺序即文档顺序，空子节点写 `[]` 不得省略。

**v3 起**：每个节点必须有 `text`（叶子节点为内容，容器为空串）与可选 `props`。

```json
{
  "root": {
    "id": "doc-0001", "type": "Document", "text": "",
    "children": [
      { "id": "sec-0002", "type": "Section",
        "props": { "page_size": "16K", "columns": 2, "margins": [25,25,25,25] },
        "children": [
          { "id": "h-0003", "type": "Heading", "props": { "level": 1 },
            "children": [ { "id": "t-0004", "type": "Text", "text": "第一章" } ] }
        ] }
    ]
  }
}
```

### 三条硬规则

1. **未知 `type` 必须原样保留**并标记"不可编辑"，不得丢弃
2. `props` 中未定义字段保留，不得剔除
3. 序列化时 JSON 键按 Unicode 码点排序、长度用**定点整数**（1/1000 pt）、`content.json` 内不含时间戳

## 4. 版本迁移

| 从 | 到 | 动作 |
|---|---|---|
| v1 | v2 | 自动升级（补 `columns: 1` 等默认值），升级前写 `.mta.bak` |
| v2 | v3 | 自动升级：每个节点补 `text: ""`（v2 无此字段） |

> **权威来源**：`crates/matia-core/src/doc/mod.rs` 的 `SUPPORTED_FORMAT` 常量。本文件若与代码不一致，以代码为准。
| v2 | v1 | 拒绝，提示"文档由更新版本创建" |

历史样本见 `bench/corpus/formats/v<N>/`（每个版本 3 个样本，永久保留）。

## 5. 最小实现建议（第三方读写器）

1. 用任意 zip 库读 `manifest.json`（先检查 `format_version`）
2. 用任意 JSON 库读 `content.json`；**不要**假设节点类型封闭
3. 写回时保持键序与定点整数，否则同一文档会产生不同字节
