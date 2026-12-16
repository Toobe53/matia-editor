# 打包物料（打包脚本读取的模板 / 说明）

> 2026-12-17 / H-11（MIG-3-a）。**beta 包未签名、未公证、不进商店**。

## macOS：`make app` → `dist/Matia.app`

- 组装脚本：[scripts/package-macos.sh](../scripts/package-macos.sh)（`make app` 只是它的别名）。
- 授权文件：[packaging/macos/Matia.entitlements](macos/Matia.entitlements)（`app-sandbox=false`、
  `disable-library-validation`、`allow-jit`），由 `codesign --force --deep --sign - --entitlements …` 写进包。
- 输入：Flutter macOS Release 产物（`flutter/build/macos/Build/Products/Release/matia.app`）+
  `cargo build --release -p matia-abi` 的 `libmatia_abi.dylib` + `assets/fonts/` + `bench/a10-minimal/`。
- 产物布局：

| 路径 | 内容 |
|---|---|
| `dist/Matia.app/Contents/MacOS/matia` | bash 启动器（`CFBundleExecutable`）：切 cwd 到 `Contents/Resources`、导出 `MATIA_ABI_DYLIB`、`exec matia-bin`；支持 `--smoke-test` |
| `dist/Matia.app/Contents/MacOS/matia-bin` | Flutter 真二进制（启动器改名后的原名 `matia`） |
| `dist/Matia.app/Contents/Resources/libmatia_abi.dylib` | Rust ABI v3 cdylib（Dart FFI 加载） |
| `dist/Matia.app/Contents/Resources/assets/fonts/` | 思源黑/宋 + `FONTS.md` |
| `dist/Matia.app/Contents/Resources/bench/a10-minimal/book.mta` | 启动默认样张（原相对布局，`findRepoRoot()` 即可命中） |
| `dist/Matia.app/Contents/Resources/Matia-Bundle.txt` | 版本/提交/时间/签名口径元数据 |
| `dist/Matia.app/Contents/Info.plist` | `CFBundleIdentifier=com.matia.editor`、`CFBundleName/DisplayName=Matia` |

- 冒烟（脚本每次组装后自动跑）：
  `dist/Matia.app/Contents/MacOS/matia --smoke-test` 检查样张/字体/dylib 存在，
  用 `ctypes` 加载 `libmatia_abi.dylib` 调 `matia_version` / `matia_abi_version`，输出 `SMOKE PASS`。
- 启动记录：`open -n dist/Matia.app`（首次打开未签名包需 Finder 右键 → 打开，或
  `xattr -dr com.apple.quarantine dist/Matia.app`）。
- **不做**：Developer ID、公证、商店、`.mta` 双击文件关联（需 Apple Event 入口，不在 H-11）。

## 三态导出（H-11）

同一份 `.mta` 一次排版导出三份产物：

```bash
target/debug/matia-cli build bench/a10-minimal/book.mta -o out/beta \
  --format pdf,player,interactions --font assets/fonts/SourceHanSerifSC-Regular.otf
```

- `*.pdf`：文稿（内核 PDF 投影，原有契约不变）。
- `*.player.html`：演示播放页——复用内核 HTML 投影（逐字符保留 `<body>` 内容）+ 内联单页切换外壳
  （←/→/空格/Home/End、点击左右半屏、`#page=N`，完全离线无外链）。
- `*.interactions.json`：交互定义最小 schema（`matia.interactions/1`，`interactions: []`；
  H-7 anim 域落地后往数组里填条目，不改外层结构）。

## Windows

`bash scripts/package-windows.sh`（H-22）已存在：产出 `dist/Matia-Windows-<stamp>-<sha>/` 与 `.zip`。
本目录不重复其物料。
