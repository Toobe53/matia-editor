# STD-P · 平台与 FFI 规范

> 族前缀 `STD-P`。权威来源：`Matia-产品开发文档-v1.1.md` §14（鸿蒙环境）、§18.3（NAPI 帧协议状态机）、
> §18.4（三端一致性三比）、§20（移动端渲染与内存）、§26（`ffi` 行）、§27（平台壳接入点），
> `docs/verify/ffi.verify.md`、`Matia-开发规范.md` §8/§12。
> 本文件由 `tools/check-standards.py`（G2c）解析：表格格式固定，检查方式只能取 `00-index.md` §2 的标记。

## 1. 适用范围

`matia-ffi`（C ABI 与帧协议）、`matia-presenter`（命令表）、`shells/*`（桌面/egui、鸿蒙 NAPI、安卓、iOS）、
`matia-i18n`（五语言），以及任何跨线程、跨语言、跨设备边界的内存与所有权约定。

## 2. 规则表

| 编号 | 等级 | 规则 | 检查方式 | 违反示例 |
|---|---|---|---|---|
| STD-P01 | MUST | 两个 handle 的帧状态互相隔离；帧缓冲不得是全局单例（§26 `ffi` 不变量：句柄隔离） | G4 test_ffi_handles_are_isolated | `static FRAME: Mutex<Option<FrameView>> = Mutex::new(None);` |
| STD-P02 | MUST | 未 `matia_release_frame()` 前不得借出新帧；重复归还算错（MT-6003，帧协议状态机） | G4 test_ffi_frame_double_buffer | `*self.frame.lock() = Some(new);`（直接覆盖未还帧，泄漏上次的 View） |
| STD-P03 | MUST | 用别的 handle 归还帧必须被拒绝（不得按指针长度猜归属） | G4 test_ffi_release_wrong_pointer_rejected | `FrameView::from_raw_parts(ptr, len) // 不校验 ptr 属于哪个 handle` |
| STD-P04 | MUST | `matia_version()` 返回非空且可解析的语义化版本（壳层据此判兼容） | G4 test_ffi_version_not_empty | `pub extern "C" fn matia_version() -> *const c_char { std::ptr::null() }` |
| STD-P05 | MUST NOT | 除 `matia-ffi` 外任何 crate 不得出现 `unsafe`（§8 允许例外只有 FFI 边界/SIMD/系统调用封装） | G2b R3 | `unsafe { std::slice::from_raw_parts(p, n) }`（presenter 内解引用裸指针） |
| STD-P06 | MUST | `matia-ffi` 内每个 `unsafe` 块必须有 `// SAFETY:` 说明前置条件 + ADR + 测试覆盖，且能单独 review | REVIEW | `unsafe { &*(ptr as *const LayoutResult) }`（无 SAFETY 注释、无生命周期说明） |
| STD-P07 | MUST | 跨线程只传 `Arc<T>` + 不可变快照；禁止 `Arc<Mutex<Document>>`、`static mut`、裸指针跨线程（§12） | REVIEW | `static mut FONT_CACHE: Option<FontCache> = None;` |
| STD-P08 | MUST | 命令表总数钉死且三端一致：命令表不得含平台条件编译（§26 `presenter` 不变量） | G4 test_command_registry_is_platform_independent | `#[cfg(target_os = "ohos")] COMMANDS.push(Cmd::HapticTap);` |
| STD-P09 | MUST | 命令 ID 全局唯一，不得复用已删命令的 ID | G4 test_command_ids_unique | 删除 `Cmd::ExportTex` 后把它的 id `17` 分配给 `Cmd::ExportDocx` |
| STD-P10 | MUST | 三端一致性三比：块序列、字形序列相同（§18.4）；位置允许因版式不同 | G4 test_e2e_dual_layout_identical_glyph_sequence | `if cfg!(target_os = "ohos") { glyphs.reverse(); }` |
| STD-P11 | MUST | shaping 对同一输入结果确定：不得依赖系统字体、locale、环境变量（§26 `font` 不变量） | G4 test_shape_deterministic | `let family = std::env::var("MATIA_FONT").unwrap_or_default();` |
| STD-P12 | MUST | run 切分必须覆盖全文且脚本标注正确（漏切 = 字形丢失） | G4 test_run_split_mixed | `if is_han(c) { runs.push(han_run(..)) } // 拉丁与标点被跳过` |
| STD-P13 | MUST | 五语言 key 集合齐备且不重复；缺键在**构建期**失败，不允许运行期回退（§11） | G4 test_i18n_key_sets_equal | `let s = i18n::get(key).unwrap_or(key.as_str());`（运行期回退，缺键线上才发现） |
| STD-P14 | MUST | 移动端内存有硬上限：字形图集预算与内存熔断必须可报数（§20.2/§20.3），超限降级而非崩溃 | REVIEW | `Atlas::new()` 无上限增长，`atlas.insert(glyph)` 永不淘汰 |
| STD-P15 | MUST | 平台壳只经 `shells/<平台>` 接入，`core` 内不得出现平台条件编译分支（§27 唯一接入点） | REVIEW | `#[cfg(target_os = "ohos")] let line_gap = 1.2;`（core 里按平台改行距） |

## 3. 反例与正例（代码）

### P01–P03 帧协议状态机（§18.3）

```rust
// ❌ 反例：全局单帧 + 直接覆盖。两个窗口共用一个缓冲，A 的帧被 B 借走
static FRAME: OnceLock<Mutex<Option<FrameView>>> = OnceLock::new();
pub extern "C" fn matia_acquire_frame(h: *mut Handle) -> *const FrameView {
    let mut g = FRAME.get().unwrap().lock().unwrap();
    *g = Some(build_frame(h));       // 未检查上一帧是否已归还
    g.as_ref().map(|f| f as *const _).unwrap()
}

// ✅ 正例：帧归 handle 所有；未归还则借新帧失败并返回 MT-6003
pub struct Handle { frame: Mutex<FrameSlot>, /* … */ }
pub extern "C" fn matia_acquire_frame(h: *mut Handle) -> *const FrameView {
    let h = unsafe { &*h };                       // SAFETY: 调用方保证 h 由 matia_open() 产生
    let mut slot = h.frame.lock().unwrap_or_else(|e| e.into_inner());
    if slot.borrowed { return std::ptr::null(); } // MT-6003：未归还不得借新帧
    slot.borrowed = true;
    slot.view.as_ptr()
}
```

### P06 FFI 的 `unsafe` 必须自证

```rust
// ❌ 反例
let layout = unsafe { &*(ptr as *const LayoutResult) };

// ✅ 正例
// SAFETY: 调用方保证 `ptr` 由 matia_layout() 产生、在 matia_free() 之前有效，
// 且同一时刻只有一个线程持有它（由 matia-ffi/src/handle.rs 的 Mutex 保证）。
let layout = unsafe { &*(ptr as *const LayoutResult) };
```

### P07 并发与所有权

```rust
// ❌ 反例：未定义行为 + 编辑线程直接改文档
static mut FONT_CACHE: Option<FontCache> = None;
let shared = Arc::new(Mutex::new(document));      // 渲染线程与编辑线程抢同一把锁

// ✅ 正例：一次写、多次读；跨线程传不可变快照
static FONT_CACHE: OnceLock<Arc<FontCache>> = OnceLock::new();
let snapshot: Arc<DocumentSnapshot> = Arc::new(document.snapshot());
std::thread::spawn(move || render(&snapshot));
```

### P08 命令表平台无关

```rust
// ❌ 反例：鸿蒙多加一条 → 三端命令表不同，录制回放脚本跨端失效
#[cfg(target_os = "ohos")]
const EXTRA: &[Cmd] = &[Cmd::HapticTap];

// ✅ 正例：命令表是常量，平台差异放在壳层的"能力"层
pub const COMMANDS: &[CmdDef] = &[/* … 固定表 … */];
// shells/ohos: if caps.contains(Capability::Haptic) { /* 壳层自己决定 */ }
```

## 4. 检查方式落地

| 标记 | 实际执行 | 失败长什么样 |
|---|---|---|
| G2b R3/R5 | `tools/check-code-rules.py`（去字符串/注释后搜 `unsafe`；查 `#![deny(unsafe_code)]`） | `❌ R3 crates/matia-presenter/src/lib.rs 出现 unsafe（应改用安全抽象）` |
| G4 | `cargo test --workspace`：`test_ffi_*` 4 条 + `test_command_*` 2 条 + `test_i18n_*` 2 条 + `test_shape_deterministic` | 帧未归还却借出 → `test_ffi_frame_double_buffer` 红 |
| REVIEW | PR 勾选项（§5）；FFI `unsafe` 另需 ADR 链接 | 勾选项未勾 → G2c 报错 |

## 5. PR 模板勾选文案（与 `.github/pull_request_template.md` 逐字一致，G2c 比对）

- [ ] STD-P06 新增的 unsafe 块有 // SAFETY: 注释、有 ADR、有测试覆盖
- [ ] STD-P07 没有引入 Arc<Mutex<Document>> / static mut / 裸指针跨线程
- [ ] STD-P14 字形图集与内存熔断仍有硬上限，超限走降级
- [ ] STD-P15 平台差异只在 shells/<平台> 里，core 没有平台条件编译
