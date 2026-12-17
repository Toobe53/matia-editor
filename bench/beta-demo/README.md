# bench/beta-demo — H-15 内测演示（五域走通）

一份 `.mta` 源、两张图和一份动画时间轴，用来给内测用户和验收人演示
「文档 / 演示 / 交互 / 图形图像 / 插件」这条主线在当前版本能走到哪一步。

## 文件

| 文件 | 说明 |
|---|---|
| `make_demo.py` | 可复现生成 `demo.mta` 与 `anim.json`（仅标准库；固定时间戳 + STORE + zlib 9） |
| `demo.mta` | 演示文档，含标题、章节、段落、PNG 图、矢量图及图注。`anim/source.json` 保存时间轴和点击动作，并列入 `meta/checksums.txt` |
| `anim.json` | 从 `web/player/player.html` 提取的 `matia.anim/1` 单页时间轴，字节与文档内的 `anim/source.json` 相同 |
| `build.sh` | 生成文档，一次排版导出 5 种产物，再从同一 `.mta` 通过桌面 ABI 导出并校验 `.mdeck` |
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

# 单独验证文档到演示包的路径（输出目录需已存在）
cargo run -q -p matia-abi --example export_mdeck -- \
  bench/beta-demo/demo.mta out/beta/demo.mdeck
```

## Flutter 壳打开 demo

仓库内调试可用命令行参数、运行期环境变量或编译期 define，默认样张仍是 A-10：

```bash
cd flutter
flutter run -d macos -- --document=bench/beta-demo/demo.mta
# 或 MATIA_DOCUMENT=bench/beta-demo/demo.mta flutter run -d macos
# 或 flutter run -d macos --dart-define=MATIA_DOCUMENT=bench/beta-demo/demo.mta
```

macOS 打包后可直接运行 `dist/Matia.app/Contents/MacOS/matia --document=bench/beta-demo/demo.mta`。
在解压后的 Windows 包目录中，可运行 `./matia.exe --document=bench/beta-demo/demo.mta`。
两端都可从应用内打开随包分发的 `bench/beta-demo/demo.mta`，同目录也带有 `anim.json`。

产物语义：

- `demo.pdf` / `demo.svg` / `demo.html`：同一份排版结果的三态导出（文档形态）；
- `demo.player.html`：断网可开的单文件演示播放页（上一页/下一页 + 进度）；
- `demo.interactions.json`：`matia.interactions/1` 文档级交互定义，含文档标题、页数、块数和与 `.mdeck` 一致的点击动作；
- `demo.mdeck` 含从文档导出的时间轴和交互。解压后打开 `player.html`，播放结束后点击最右侧带白边的橙色柱形可将它隐藏。

## 五域在 demo 里的位置（如实口径：已决定 ≠ 已支持）

| 域 | 现状 |
|---|---|
| 图像 | **已支持**：`resources/**` 位图解码 + `Figure` 排版（`figure` 特性） |
| 图形 | 第二张图引用 `figs/demo-vector.mvec`。桌面 ABI 页帧光栅化该路径，PDF、SVG、HTML 导出保留原生矢量。 |
| 动画 | `.mta` 内的时间轴通过 `matia_export_mdeck` 发布，成功事件由 `matia_poll_event` 返回 |
| 交互 | `demo.interactions.json` 与 `.mdeck` 来自同一份已校验的时间轴。点击最右侧橙色柱形会隐藏该柱形。 |
| 插件 | Flutter 插件工作区可为当前文档启用内置 `com.matia.example.heading`。示例在 Tier A CPython 子进程中通过宿主 API 给首标题加 `§ `，并可独立撤销。 |

从项目根运行同一份 demo 的插件验收。ABI 从应用继承的 `PATH` 的绝对目录查找 `python3`（Windows 上为 `python.exe`）。

```bash
cargo test --locked -p matia-abi --lib bundled_heading_plugin_updates_the_live_demo_atomically
cargo test --locked -p matia-abi --lib heading_task_commits_on_read_and_keeps_later_body_edits
cargo test --locked -p matia-abi --lib worker_failure_preserves_live_document_and_snapshot
```

打开 demo 后，进入「插件」，点击「启用标题插件」并确认授权，再点击「添加标题前缀」。切回「写作」查看新页帧，「发布」可保存文档副本。「撤销标题修改」仅撤销当前会话的示例改动，保留正文编辑。

## 注意

- `.mvec` 是内测可选资源。文件以 `MATIA-VECTOR-1` 和整数宽、高开头，后接闭合的 `M/L/Q/C/Z` 子路径。坐标单位为 1/1000 pt，原点在左下角，采用黑色非零环绕填充。当前入口为 CLI 与 Flutter 使用的桌面 ABI。
- `demo.mta` 的 `features_required` 只写引擎真的排得出来的特性；写一项做不到的特性，
  `matia build` 会按规范 `MT-1005` 拒绝打开（正确行为，不是 bug）。
- 本目录的演示文档**不含**表格、目录、交叉引用、脚注——那些尚未在演示形态走通，
  放在这里只会制造假绿。
- 桌面 `.app` 打开此 demo 的验收（`make app` + 截图）随 H-15 后续轮次在 Flutter 壳接线完成后补齐。
