# bench/beta-demo — H-15 内测演示（五域走通）

一份 `.mta` 源 + 一张图 + 一份动画时间轴，用来给内测用户和验收人演示
「文档 / 演示 / 交互 / 图形图像 / 插件」这条主线在当前版本能走到哪一步。

## 文件

| 文件 | 说明 |
|---|---|
| `make_demo.py` | 可复现生成 `demo.mta` 与 `anim.json`（仅标准库；固定时间戳 + STORE + zlib 9） |
| `demo.mta` | 演示文档：标题、章节、段落、`Figure`（PNG 图）+ `FigureCaption`；`features_required = ["figure", "header-footer"]` |
| `anim.json` | `matia.anim/1` 单页时间轴 + 交互定义（从 `web/player/player.html` 内嵌样例提取） |
| `build.sh` | 一键：生成 → 一次排版导出 5 种产物 → 打包 `.mdeck` |
| `out/beta/`（生成物，gitignore 外请勿提交） | `demo.pdf` / `demo.svg` / `demo.html` / `demo.player.html` / `demo.interactions.json` / `demo.mdeck` |

## 构建与导出

```bash
# 1) 重新生成 demo.mta + anim.json
python3 bench/beta-demo/make_demo.py

# 2) 一次排版，导出全部产物（默认 out/beta，可用 EXPORT_DIR 覆盖）
bash bench/beta-demo/build.sh

# 或者手动只导出某几个格式（-o 多格式时必须是目录）
cargo run -q -p matia-cli -- build bench/beta-demo/demo.mta \
  -o out/beta --format pdf,svg,html,player,interactions
```

## Flutter 壳打开 demo

仓库内调试可用命令行参数、运行期环境变量或编译期 define，默认样张仍是 A-10：

```bash
cd flutter
flutter run -d macos -- --document=bench/beta-demo/demo.mta
# 或 MATIA_DOCUMENT=bench/beta-demo/demo.mta flutter run -d macos
# 或 flutter run -d macos --dart-define=MATIA_DOCUMENT=bench/beta-demo/demo.mta
```

打包后可直接运行 `dist/Matia.app/Contents/MacOS/matia
--document=bench/beta-demo/demo.mta`。包内同时带 `demo.mta` 与 `anim.json`。

产物语义：

- `demo.pdf` / `demo.svg` / `demo.html`：同一份排版结果的三态导出（文档形态）；
- `demo.player.html`：断网可开的单文件演示播放页（上一页/下一页 + 进度）；
- `demo.interactions.json`：文档级交互定义（当前为 `matia.interactions/1` 最小结构，
  `interactions: []`；条目接入见 H-15 后续）；
- `demo.mdeck`：动画域离线发布包（`matia.anim/1` 样例时间轴，断网可播）。

## 五域在 demo 里的位置（如实口径：已决定 ≠ 已支持）

| 域 | 现状 |
|---|---|
| 图像 | **已支持**：`resources/**` 位图解码 + `Figure` 排版（`figure` 特性） |
| 图形 | 形状语言在 `matia-graphics`；文档内嵌目前只走位图，矢量图形经 ABI/图形域接口输出（H-15 接线中） |
| 动画 | `matia-anim` 时间轴 / `.mdeck` 打包 / `web/player/player.html` 离线播放**已落地**；`anim.json` 是独立演示包，尚未嵌入 `.mta` 文档流 |
| 交互 | 文档级 `interactions.json` 已导出（最小结构）；播放页按钮已可用；条目级交互待接入 |
| 插件 | `examples/plugins/heading-prefix` 示例插件 + Tier A 真 CPython 子系统**已落地**，见下方命令；尚未在 demo 文档里自动调用 |

插件示例（真 CPython 子进程，非 Mock）：

```bash
cargo test -p matia-plugin --test tier_a
```

## 注意

- `demo.mta` 的 `features_required` 只写引擎真的排得出来的特性；写一项做不到的特性，
  `matia build` 会按规范 `MT-1005` 拒绝打开（正确行为，不是 bug）。
- 本目录的演示文档**不含**表格、目录、交叉引用、脚注——那些尚未在演示形态走通，
  放在这里只会制造假绿。
- 桌面 `.app` 打开此 demo 的验收（`make app` + 截图）随 H-15 后续轮次在 Flutter 壳接线完成后补齐。
