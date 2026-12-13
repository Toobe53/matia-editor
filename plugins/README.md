# Matia 示例插件（T-067）

本目录是 **3 个示例插件包**，用来钉住三件事：① `plugin.toml` 的合法清单形状；
② `[ui]` 静态描述符（`matia.ui/1`）能被加载期严格校验；③ 插件包目录/入口/权限的
最小合法集合。**不包含真实运行时**（见下"运行前提"）。

## 运行前提（必读，别写成"已支持"）

> **S-20 的 Tier A 真实运行时尚未正式接入（ADR-0023 仍是 Proposed 草案）。**
> `crates/matia-plugin` 今天只有 manifest/权限/生命周期/运行时端口与 **Mock** 后端；
> `pyo3` / `wasmi` 只出现在描述后续任务的**注释**里，`Cargo.toml` 零第三方依赖
> （真实后端尚未接进来，见 S-20）。

因此这批示例包今天**只能被加载/校验，不能执行**：

- `PluginBundle::load(plugins/<id>)` 会读 `plugin.toml` + `[ui]` 描述符，
  做路径/体积/JSON/权限/命令命名空间校验（`plugin-spec.md` §9.2、
  `plugin-ui-extension.md` §1.4/§2）；
- 加载器**不读 `entry`**、不读 `python/` 文件，更不会 import/执行 Python；
- 真正的 pyo3（桌面 Tier A）/ wasmi（鸿蒙 Tier B）接线是 S-20 的后续任务。

`plugins/*/python/main.py` 是**包数据**：纯 Python 3、仅标准库、确定性逻辑，
供真实运行时接入后使用；本仓验收测试**只**在 Rust 侧复刻同一张规则表做内容等式
（`crates/matia-plugin/tests/plugin_examples_validate.rs`），不执行 Python。

## 三个插件

| 目录 / 插件 id | 用途 | 权限（最小集） | 命令 id（`plugin.<id>.<name>`） | 入口 |
|---|---|---|---|---|
| `com.matia.example.numbering` | 按章节/题目层级重编号 | `doc.read`、`doc.write`、`ui.menu` | `plugin.com.matia.example.numbering.renumber`、`...preview` | `python/main.py` |
| `com.matia.example.gbt7714` | 参考文献按 GB/T 7714-2015 格式化 | `doc.read`、`ui.menu` | `plugin.com.matia.example.gbt7714.format_gbt7714` | `python/main.py` |
| `com.matia.example.excelmap` | 表格/Excel 列映射导入（含 Tier B 版） | `fs.read`、`doc.write`、`ui.menu` | `plugin.com.matia.example.excelmap.map_columns`、`...preview_mapping` | `python/main.py` |

三个包都：`runtime = "python"`（Tier A）、`entry = "python/main.py"`、
`plugin_spec_version = 1`、`api_version = "1.0"`、`platforms = ["macos","windows","linux"]`；
菜单描述符在各自的 `ui/menus.json`（`matia.ui/1`，条目 id 与 command 都进本插件命名空间）。
其中 numbering / excelmap 改动文档，`[undo] scope = "isolated"`（独立撤销桶，§5.9）；
gbt7714 只读文档、只生成字符串，刻意**不申请** `doc.write`。

## Tier B 版（必须的"只给规则、数据留宿主"）

`com.matia.example.excelmap/python/tier_b_rules.py` 是 **Tier B reduced 变体**的说明文件：

- 依据 `plugin-spec.md` §3.15（ADR-0021 §6.1 的 N1 实测）：Tier B **禁止数据加工**，
  单次钩子搬进 Python 的节点数 ≤ `TIER_B_NODE_LIMIT`（128），超了 `MT-7034`；
  整表 csv/json 进出 Python 在 wasmi 上是桌面的 **3621×**；
- 该变体**只声明规则**：列映射（`MAPPING_RULES`）+ 聚合语义
  （`matia.compute.sum_by(kind, key, value)`、`matia.compute.group_by(kind, key)`），
  **数据（读表、分组、求和）留给宿主**；安装器按 `harmony = "reduced"` 在鸿蒙上自动选它
  （plugin-spec §3.15.5 判定顺序③）；
- `matia.compute` 本身也**尚未落地**（T-068）；该文件只拼调用参数、不 import 真运行时，
  今天与其他示例一样只是校验通过的数据。

正式版（桌面 Tier A）的 Excel 读取用 `openpyxl` 并在 manifest `requirements` 声明；
本示例只用标准库 `csv` 模拟工作表（注释已在 `excelmap/python/main.py` 中写明），
避免示例包夹带第三方依赖。

## 目录结构

```
plugins/
├── README.md                       # 本文件
├── com.matia.example.numbering/
│   ├── plugin.toml
│   ├── ui/menus.json
│   └── python/main.py
├── com.matia.example.gbt7714/
│   ├── plugin.toml
│   ├── ui/menus.json
│   └── python/main.py
└── com.matia.example.excelmap/
    ├── plugin.toml
    ├── ui/menus.json
    └── python/
        ├── main.py
        └── tier_b_rules.py         # Tier B reduced 变体（只给规则、数据留宿主）
```

## 如何验证

```bash
CARGO_TARGET_DIR=target/<worker> cargo test -p matia-plugin --test plugin_examples_validate
```

测试断言：3 个目录都扫描到、每个有 `plugin.toml`/`ui/menus.json`/`python/main.py`；
`PluginBundle::load` 全部成功、`ui.rejected` 为空、命令 id 全部落在
`plugin.<plugin_id>.` 命名空间且三个包 id 去重；权限恰好等于最小集；并用 Rust 复刻
编号 / GB/T 7714 格式化 / CSV 映射的期望值做内容等式；最后用"复制一个包到临时目录并
改坏 manifest"做负控制，证明校验真的在跑。

## 纪律

- 示例包不含私钥/证书/大文件/二进制资产；`python/` 只依赖标准库。
- 菜单/工具栏只**引用**已注册命令 id，不在 UI JSON 里重复定义命令。
- 插件不碰文档内存（H4）：所有 Python 函数输入输出都是纯数据。
