// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! `matia-abi`：Matia ABI v3 C 导出骨架（MIG-0-c）。
//!
//! 单一真源是 `abi/v3/functions.txt`（12 组、只增不删）。
//! 本 crate 对每个函数导出免修饰的 C 符号（`pub unsafe extern "C" fn`），签名与清单一致；
//! 不依赖 `matia-ffi`（它已有 14 个同名导出），转发逻辑直接经 `matia-kernel` /
//! `matia-core` 实现，避免链接期重复符号。
//!
//! # 能力诚实（2026-12-15）
//!
//! 已真实转发（与 `matia-ffi` 的既有能力等价）：
//! `matia_open` / `matia_open_font` / `matia_kernel_open` / `matia_kernel_close` /
//! `matia_free` / `matia_layout` / `matia_set_font` / `matia_set_page` /
//! `matia_page_count` / `matia_doc_len` / `matia_page_size_px` /
//! `matia_acquire_frame` / `matia_present` / `matia_release_frame` /
//! `matia_version` / `matia_abi_version` / `matia_last_error`；
//! H-14 起另外接通编辑命令面/事务面四个函数：`matia_apply_txn`（UTF-8 文本插入）/
//! `matia_command_list` / `matia_command_invoke` / `matia_command_state`。
//! H-15 接入 PNG 资源查询、beta-1 动画时间轴/采样和插件安装/列表。显式启用后可调用内置首标题示例。
//! 导出和桌面首标题插件在后台执行，完成结果经 [`matia_poll_event`] 读取。
//! `matia_save` 输出当前编辑态的 `.mta` 快照，`matia_selection_set` 选择段落内文本，
//! `matia_outline` 读取当前排版的标题和首页。
//!
//! 其余函数返回统一错误码 [`MATIA_ERR_NOT_IMPLEMENTED`]（i32 函数）或 `0`
//! （返回 u64 / 指针的函数）并把 MT-8002 写进 [`matia_last_error`]——
//! 只是骨架，不做假实现。
//!
//! # 错误码约定（`flutter-shell-spec.md` §4.1）
//!
//! 返回 `i32` 的函数：0 = 成功，负数为 ABI 层 `MT-8xxx` 分类；具体内核编号用
//! [`matia_last_error`] 取（正数，如 1002 / 3001 / 8002）。
#![deny(missing_docs)]

mod export;
mod heading_plugin;
mod image_assets;
mod task;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use export::ExportFormat;
use heading_plugin::HeadingPlugin;
use image_assets::ImageAssets;
use matia_core::error::Code;
use matia_core::raster::Renderer;
use matia_kernel::document::{DocumentSnapshot, DocumentSource};
use matia_kernel::layout::{LayoutResult, PageSetup};
use matia_presenter::commands_exec::{self, CommandOutcome, EditorState};
use task::{Effect, TaskQueue};

/// ABI v3 主版本号。
pub const MATIA_ABI_MAJOR: u32 = 3;
/// ABI v3 次版本号。
pub const MATIA_ABI_MINOR: u32 = 1;
/// `FrameView::abi` 的当前取值（壳层启动时比对）。
pub const MATIA_FRAME_ABI: u32 = MATIA_ABI_MAJOR;

/// 成功。
pub const MATIA_OK: i32 = 0;
/// MT-8001：非法参数。
pub const MATIA_ERR_INVALID: i32 = -8001;
/// MT-8002：该 ABI 函数在本版尚未实现（骨架占位）。
pub const MATIA_ERR_NOT_IMPLEMENTED: i32 = -8002;
/// MT-8003：未设置字体，无法排版。
pub const MATIA_ERR_NO_FONT: i32 = -8003;
/// MT-8004：字体字节解析失败。
pub const MATIA_ERR_FONT_INVALID: i32 = -8004;
/// MT-8005：上一帧尚未归还。
pub const MATIA_ERR_FRAME_NOT_RELEASED: i32 = -8005;
/// MT-8006：排版或光栅化失败（具体编号看 `matia_last_error`）。
pub const MATIA_ERR_LAYOUT: i32 = -8006;
/// MT-8007：内部不变量被破坏。
pub const MATIA_ERR_INTERNAL: i32 = -8007;

/// MT-8001（写进 `matia_last_error` 的编号）。
const MT_INVALID: i32 = 8001;
/// MT-8002（写进 `matia_last_error` 的编号）。
const MT_NOT_IMPLEMENTED: i32 = 8002;
/// MT-8005（写进 `matia_last_error` 的编号）。
const MT_FRAME_BORROWED: i32 = 8005;
/// MT-8007（写进 `matia_last_error` 的编号）。
const MT_INTERNAL: i32 = 8007;
/// 未给字体时 `matia_layout` 报的 MT 编号（MT-3001 字体读不到/解析失败）。
const MT_NO_FONT: i32 = Code::FontUnreadable as i32;
/// 默认光栅化 DPI（`matia_layout` 用它在没有壳层尺寸时定帧大小）。
const DEFAULT_DPI: u32 = 96;
/// 单边最大像素数（防壳层传 10 万进来一把吃掉几百 MB）。
const MAX_FRAME_PX: u32 = 16384;

/// 最近一次全局错误（打开失败、无句柄的调用、未实现函数）。
static GLOBAL_ERROR: AtomicI32 = AtomicI32::new(0);

/// 已打开的 handle 注册表：u64 kernel 句柄 == handle 指针位模式。
///
/// 只登记本 crate 自己创建且尚未释放的 handle，`matia_last_error(kernel)` 与
/// `matia_kernel_close(kernel)` 只认表内的 id，避免对任意 u64 解引用。
fn kernels() -> &'static Mutex<HashMap<u64, usize>> {
    static KERNELS: OnceLock<Mutex<HashMap<u64, usize>>> = OnceLock::new();
    KERNELS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn register_handle(h: *mut MatiaHandle) -> u64 {
    let key = h as u64;
    if let Ok(mut map) = kernels().lock() {
        map.insert(key, h as usize);
    }
    key
}

fn unregister_handle(key: u64) -> bool {
    match kernels().lock() {
        Ok(mut map) => map.remove(&key).is_some(),
        Err(_) => false,
    }
}

fn is_registered(key: u64) -> bool {
    match kernels().lock() {
        Ok(map) => map.contains_key(&key),
        Err(_) => false,
    }
}

fn lookup_handle(key: u64) -> Option<*mut MatiaHandle> {
    match kernels().lock() {
        Ok(map) => map.get(&key).map(|p| *p as *mut MatiaHandle),
        Err(_) => None,
    }
}

/// 记录错误：既写全局槽，也写对应 kernel 句柄的 last_error（若 id 有效）。
fn record_error(kernel: u64, mt: i32) {
    GLOBAL_ERROR.store(mt, Ordering::SeqCst);
    if kernel == 0 {
        return;
    }
    if let Some(ptr) = lookup_handle(kernel) {
        // SAFETY: ptr 来自注册表，只能是本 crate 创建且尚未释放的 handle。
        let handle = unsafe { &*ptr };
        if let Ok(mut st) = handle.state.lock() {
            st.last_error = mt;
        }
    }
}

/// 已持有句柄锁时记录错误：写全局槽与句柄 last_error（避免重复加锁死锁）。
fn record_error_locked(st: &mut State, mt: i32) {
    GLOBAL_ERROR.store(mt, Ordering::SeqCst);
    st.last_error = mt;
}

fn not_implemented(kernel: u64) -> i32 {
    record_error(kernel, MT_NOT_IMPLEMENTED);
    MATIA_ERR_NOT_IMPLEMENTED
}

fn not_implemented_u64(kernel: u64) -> u64 {
    record_error(kernel, MT_NOT_IMPLEMENTED);
    0
}

/// 一帧的只读视图（壳层在 `release` 之前保证有效）。
///
/// `repr(C)` 且字段布局与 `matia-ffi` 的 `FrameView` 一致。
#[derive(Debug)]
#[repr(C)]
pub struct FrameView {
    /// 结构体版本（= [`MATIA_FRAME_ABI`]）
    pub abi: u32,
    /// 像素格式：0 = RGBA8，1 = BGRA8（预乘）
    pub format: u32,
    /// 帧序号（每帧递增）
    pub seq: u64,
    /// 宽（px）
    pub width: u32,
    /// 高（px）
    pub height: u32,
    /// 行步长（字节，= width × 4）
    pub stride: u32,
    /// 数据长度（字节，u64 定宽）
    pub len: u64,
    /// 像素数据指针，仅在 `matia_release_frame` 之前有效
    pub data: *mut u8,
}

struct State {
    images: Vec<matia_kernel::image::RgbaImage>,
    image_assets: Option<ImageAssets>,
    plugin_store: Option<matia_kernel::plugin::PluginStore>,
    heading_plugin: HeadingPlugin,
    heading_task: Option<u64>,
    tasks: TaskQueue,
    borrowed: Option<Box<FrameView>>,
    /// 与 borrowed 生命周期绑定的像素缓冲（FrameView.data 指向它）
    pixels: Vec<u8>,
    seq: u64,
    source: Arc<DocumentSource>,
    /// 字体字节（空 = 没设字体）
    font: Arc<[u8]>,
    /// 页面设置（A4 默认）
    setup: PageSetup,
    /// 上一次成功排版的结果
    layout: Option<LayoutResult>,
    /// 当前页（0 起）
    page: usize,
    /// 帧缓冲最近一次按哪个尺寸光栅化
    raster_size: (u32, u32),
    /// 帧缓冲对应的页码
    raster_page: usize,
    /// 本句柄最近一次失败的 MT 编号（0 = 无错误）
    last_error: i32,
    /// 编辑态（H-14：命令面与事务面共用的最小编辑模型）
    editor: EditorState,
    /// 可编辑段落按文档顺序对应的原始节点下标。
    edit_paragraphs: Vec<usize>,
    /// 保存的两段式缓冲读取共用同一份快照。编辑和撤销/重做时清除。
    save_snapshot: Option<Arc<[u8]>>,
}

impl State {
    fn new(source: DocumentSource, font: Arc<[u8]>) -> Self {
        let edit_paragraphs = source.editable_paragraphs();
        let editor = EditorState::with_paragraphs(
            edit_paragraphs
                .iter()
                .map(|&i| source.tree().nodes[i].text.clone())
                .collect(),
            1,
        );
        Self {
            images: Vec::new(),
            image_assets: None,
            plugin_store: std::env::var_os("HOME")
                .filter(|h| !h.is_empty())
                .map(|home| {
                    matia_kernel::plugin::PluginStore::new(
                        std::path::PathBuf::from(home).join(".local/share/matia/plugins"),
                    )
                }),
            heading_plugin: HeadingPlugin::default(),
            heading_task: None,
            tasks: TaskQueue::default(),
            borrowed: None,
            pixels: Vec::new(),
            seq: 0,
            source: Arc::new(source),
            font,
            setup: PageSetup::a4_default(),
            layout: None,
            page: 0,
            raster_size: (0, 0),
            raster_page: 0,
            last_error: 0,
            editor,
            edit_paragraphs,
            save_snapshot: None,
        }
    }

    fn current_document(&self) -> Result<DocumentSnapshot, i32> {
        self.source
            .snapshot_with_paragraphs(
                self.edit_paragraphs
                    .iter()
                    .copied()
                    .zip(self.editor.paragraphs()),
                if self.edit_paragraphs.is_empty() {
                    self.editor.text()
                } else {
                    ""
                },
                self.heading_plugin.tree(self.source.tree()),
            )
            .map_err(|code| code as i32)
    }

    fn paragraph_ranges(&self) -> impl Iterator<Item = (usize, u64, u64, &str)> {
        self.editor
            .paragraphs()
            .enumerate()
            .scan(0, |start, (index, text)| {
                let end = *start + text.len() as u64;
                let entry = (index, *start, end, text);
                *start = end + 1;
                Some(entry)
            })
    }

    fn snapshot(&mut self) -> Result<Arc<[u8]>, i32> {
        if let Some(bytes) = &self.save_snapshot {
            return Ok(Arc::clone(bytes));
        }
        let bytes = self.encode_document()?;
        self.save_snapshot = Some(Arc::clone(&bytes));
        Ok(bytes)
    }

    fn encode_document(&self) -> Result<Arc<[u8]>, i32> {
        self.current_document()?
            .encode()
            .map_err(|code| code as i32)
    }

    /// 换成新字体/新排版后，缓存的帧就不再可信了。
    fn invalidate(&mut self) {
        self.layout = None;
        self.raster_size = (0, 0);
        self.pixels.clear();
    }

    fn ensure_heading_available(&self) -> Result<(), i32> {
        if self.borrowed.is_some() {
            return Err(MT_FRAME_BORROWED);
        }
        if self.heading_task.is_some() {
            return Err(MT_INVALID);
        }
        Ok(())
    }

    fn heading_changed(&mut self) {
        self.save_snapshot = None;
        self.page = 0;
        self.invalidate();
    }

    fn invoke_heading_plugin(&mut self, command: &[u8]) -> Result<(), i32> {
        self.ensure_heading_available()?;
        let current = self.current_document()?;
        if self
            .heading_plugin
            .invoke(command, current.tree(), self.source.tree())?
        {
            self.heading_changed();
        }
        Ok(())
    }

    fn submit_heading_plugin(&mut self, command: &[u8]) -> Result<u64, i32> {
        self.ensure_heading_available()?;
        let plugin = self.heading_plugin.authorized()?;
        let id = match command {
            heading_plugin::PREFIX => {
                let current = self.current_document()?;
                let original = Arc::clone(self.source.tree());
                self.tasks.submit(move || {
                    heading_plugin::run_prefix(&plugin, current.tree(), &original)
                        .map(Effect::Heading)
                })?
            }
            heading_plugin::UNDO => self.tasks.submit(|| Ok(Effect::UndoHeading))?,
            _ => return Err(MT_INVALID),
        };
        self.heading_task = Some(id);
        Ok(id)
    }
}

/// 一个引擎实例（每个窗口一个）。
pub struct MatiaHandle {
    state: Mutex<State>,
}

/// 打开一个内核实例（不带字体：`matia_layout` 会报 [`MATIA_ERR_NO_FONT`]）。
///
/// 入参是 `.mta` 容器字节或裸 `content.canonical` 文本；`ptr == null && len == 0`
/// 表示空文档（合法）。失败返回空指针，编号用 `matia_last_error(0)` 取。
///
/// # Safety
/// `ptr`/`len` 必须描述一块在本调用期间有效的内存（可为空表示空文档）。
#[no_mangle]
pub unsafe extern "C" fn matia_open(ptr: *const u8, len: usize) -> *mut MatiaHandle {
    // SAFETY: 由调用方保证 ptr/len 描述有效内存。
    unsafe { open_impl(ptr, len, std::ptr::null(), 0) }
}

/// 打开一个内核实例并同时给上字体（推荐的入口）。
///
/// 字体解析失败同样返回空指针，`matia_last_error(0)` 得到 MT-3001。
///
/// # Safety
/// 两段内存都必须在本调用期间有效；`font_ptr` 不得为空（空字体请用 `matia_open`）。
#[no_mangle]
pub unsafe extern "C" fn matia_open_font(
    ptr: *const u8,
    len: usize,
    font_ptr: *const u8,
    font_len: usize,
) -> *mut MatiaHandle {
    // SAFETY: 由调用方保证两段 ptr/len 有效。
    unsafe { open_impl(ptr, len, font_ptr, font_len) }
}

/// `matia_open` / `matia_open_font` 的共同实现（错误转成空指针 + MT 编号）。
unsafe fn open_impl(
    ptr: *const u8,
    len: usize,
    font_ptr: *const u8,
    font_len: usize,
) -> *mut MatiaHandle {
    GLOBAL_ERROR.store(0, Ordering::SeqCst);
    if ptr.is_null() && len != 0 {
        GLOBAL_ERROR.store(Code::DocMalformed as i32, Ordering::SeqCst);
        return std::ptr::null_mut();
    }
    let doc = if len == 0 {
        Arc::default()
    } else {
        // SAFETY: ptr 非空且 len > 0，由调用方保证这段内存有效。
        Arc::from(unsafe { std::slice::from_raw_parts(ptr, len) })
    };
    let source = match DocumentSource::open(doc) {
        Ok(source) => source,
        Err(code) => {
            GLOBAL_ERROR.store(code as i32, Ordering::SeqCst);
            return std::ptr::null_mut();
        }
    };
    let font = if font_len == 0 {
        Arc::default()
    } else {
        if font_ptr.is_null() {
            GLOBAL_ERROR.store(MT_NO_FONT, Ordering::SeqCst);
            return std::ptr::null_mut();
        }
        // SAFETY: font_ptr 非空且 font_len > 0，由调用方保证有效。
        let bytes = unsafe { std::slice::from_raw_parts(font_ptr, font_len) };
        if Renderer::new(bytes).is_err() {
            GLOBAL_ERROR.store(MT_NO_FONT, Ordering::SeqCst);
            return std::ptr::null_mut();
        }
        Arc::from(bytes)
    };
    let h = Box::into_raw(Box::new(MatiaHandle {
        state: Mutex::new(State::new(source, font)),
    }));
    register_handle(h);
    h
}

/// 打开一个内核实例并返回 ABI v3 的 u64 kernel 句柄（0 = 失败）。
///
/// 等价于 `matia_open_font` + 把 handle 包装成 u64；失败时错误可用
/// `matia_last_error(0)` 取。
///
/// # Safety
/// 两段指针/长度必须在本调用期间有效。
#[no_mangle]
pub unsafe extern "C" fn matia_kernel_open(
    doc: *const u8,
    doc_len: usize,
    font: *const u8,
    font_len: usize,
) -> u64 {
    // SAFETY: 由调用方保证两段 ptr/len 有效。
    let h = unsafe { open_impl(doc, doc_len, font, font_len) };
    if h.is_null() {
        0
    } else {
        h as u64
    }
}

/// 关闭一个 u64 kernel 句柄（等价于 `matia_free`），等待已接收的导出任务完成。
///
/// # Safety
/// `kernel` 必须是 `matia_kernel_open` 返回且尚未关闭的 id。
#[no_mangle]
pub unsafe extern "C" fn matia_kernel_close(kernel: u64) -> i32 {
    if kernel == 0 {
        record_error(0, MT_INVALID);
        return MATIA_ERR_INVALID;
    }
    let ptr = match lookup_handle(kernel) {
        Some(p) => p,
        None => {
            record_error(0, MT_INVALID);
            return MATIA_ERR_INVALID;
        }
    };
    // SAFETY: ptr 来自注册表，是本 crate 创建的 handle。
    let rc = unsafe { free_impl(ptr) };
    if rc == MATIA_OK {
        unregister_handle(kernel);
    }
    rc
}

/// 返回 ABI 版本：写出 `major`/`minor`，返回值为 `(major << 32) | minor`。
///
/// # Safety
/// `major`/`minor` 要么为空，要么指向可写 u32。
#[no_mangle]
pub unsafe extern "C" fn matia_abi_version(major: *mut u32, minor: *mut u32) -> u64 {
    if !major.is_null() {
        // SAFETY: 由调用方保证可写。
        unsafe { major.write(MATIA_ABI_MAJOR) };
    }
    if !minor.is_null() {
        // SAFETY: 由调用方保证可写。
        unsafe { minor.write(MATIA_ABI_MINOR) };
    }
    (u64::from(MATIA_ABI_MAJOR) << 32) | u64::from(MATIA_ABI_MINOR)
}

/// 最近一次失败的 MT 编号（0 = 无错误）。
///
/// `kernel == 0` 时返回全局错误（打开失败/无句柄调用/未实现函数）；
/// 非 0 时返回该 kernel 句柄自己的 last_error；未知 id 回退到全局错误。
///
/// # Safety
/// `kernel` 要么为 0，要么是 `matia_kernel_open`/`matia_open` 产生且仍有效的句柄。
#[no_mangle]
pub unsafe extern "C" fn matia_last_error(kernel: u64) -> i32 {
    if kernel == 0 {
        return GLOBAL_ERROR.load(Ordering::SeqCst);
    }
    match lookup_handle(kernel) {
        Some(ptr) => {
            // SAFETY: ptr 来自注册表，有效。
            let handle = unsafe { &*ptr };
            match handle.state.lock() {
                Ok(st) => st.last_error,
                Err(_) => MT_INTERNAL,
            }
        }
        None => GLOBAL_ERROR.load(Ordering::SeqCst),
    }
}

/// 释放实例，等待已接收的导出任务完成。
///
/// # Safety
/// `h` 必须是 `matia_open` 返回且尚未释放的指针；释放后不得再使用。
#[no_mangle]
pub unsafe extern "C" fn matia_free(h: *mut MatiaHandle) -> i32 {
    if h.is_null() {
        return MATIA_ERR_INVALID;
    }
    let key = h as u64;
    if !is_registered(key) {
        record_error(0, MT_INVALID);
        return MATIA_ERR_INVALID;
    }
    // SAFETY: 由调用方保证 h 是本 crate 产生的有效句柄。
    let rc = unsafe { free_impl(h) };
    if rc == MATIA_OK {
        unregister_handle(key);
    }
    rc
}

/// 释放 handle 本体（调用方负责登记表）。
unsafe fn free_impl(h: *mut MatiaHandle) -> i32 {
    // SAFETY: 调用方保证 h 有效。
    let handle = unsafe { &*h };
    match handle.state.lock() {
        Ok(st) => {
            if st.borrowed.is_some() {
                return MATIA_ERR_FRAME_NOT_RELEASED;
            }
        }
        Err(_) => return MATIA_ERR_INTERNAL,
    }
    // SAFETY: 调用方保证只释放一次。
    drop(unsafe { Box::from_raw(h) });
    MATIA_OK
}

/// 引擎版本（以 NUL 结尾的静态字符串）。
#[no_mangle]
pub extern "C" fn matia_version() -> *const u8 {
    concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr()
}

/// 设置/替换字体；成功后缓存的排版与帧作废。
///
/// # Safety
/// `font_ptr`/`font_len` 必须描述一块在本调用期间有效的内存。
#[no_mangle]
pub unsafe extern "C" fn matia_set_font(
    h: *mut MatiaHandle,
    font_ptr: *const u8,
    font_len: usize,
) -> i32 {
    if h.is_null() {
        return MATIA_ERR_INVALID;
    }
    // SAFETY: h 由调用方保证有效。
    let handle = unsafe { &*h };
    let Ok(mut st) = handle.state.lock() else {
        return MATIA_ERR_INTERNAL;
    };
    if font_ptr.is_null() || font_len == 0 {
        st.last_error = MT_INVALID;
        return MATIA_ERR_INVALID;
    }
    // SAFETY: font_ptr/font_len 见 Safety 段。
    let bytes = unsafe { std::slice::from_raw_parts(font_ptr, font_len) };
    if Renderer::new(bytes).is_err() {
        st.last_error = MT_NO_FONT;
        return MATIA_ERR_FONT_INVALID;
    }
    st.font = Arc::from(bytes);
    st.invalidate();
    st.last_error = 0;
    MATIA_OK
}

/// 触发一次真实排版 + 光栅化。
///
/// # Safety
/// `h` 必须是有效句柄。
#[no_mangle]
pub unsafe extern "C" fn matia_layout(h: *mut MatiaHandle) -> i32 {
    if h.is_null() {
        return MATIA_ERR_INVALID;
    }
    // SAFETY: h 由调用方保证有效。
    let handle = unsafe { &*h };
    let Ok(mut st) = handle.state.lock() else {
        return MATIA_ERR_INTERNAL;
    };
    if st.font.is_empty() {
        st.last_error = MT_NO_FONT;
        return MATIA_ERR_NO_FONT;
    }
    let (w, hpx) = page_size_px(&st.setup, DEFAULT_DPI);
    match render_state(&st, w, hpx) {
        Ok((res, px)) => {
            st.layout = Some(res);
            st.pixels = px;
            st.raster_size = (w, hpx);
            st.raster_page = st.page;
            st.last_error = 0;
            MATIA_OK
        }
        Err(mt) => {
            st.last_error = mt;
            MATIA_ERR_LAYOUT
        }
    }
}

/// 打开时传入的容器字节长度。
///
/// # Safety
/// `h` 必须是有效句柄。
#[no_mangle]
pub unsafe extern "C" fn matia_doc_len(h: *mut MatiaHandle) -> u64 {
    if h.is_null() {
        return 0;
    }
    // SAFETY: h 由调用方保证有效。
    let handle = unsafe { &*h };
    match handle.state.lock() {
        Ok(st) => st.source.bytes().len() as u64,
        Err(_) => 0,
    }
}

/// 页数（未排版时返回 0）。
///
/// # Safety
/// `h` 必须是有效句柄。
#[no_mangle]
pub unsafe extern "C" fn matia_page_count(h: *mut MatiaHandle) -> u32 {
    if h.is_null() {
        return 0;
    }
    // SAFETY: h 由调用方保证有效。
    let handle = unsafe { &*h };
    match handle.state.lock() {
        Ok(st) => st
            .layout
            .as_ref()
            .map(|r| r.pages.len().min(u32::MAX as usize) as u32)
            .map_or(0, |v| v),
        Err(_) => 0,
    }
}

/// 选择要显示的页（0 起）。越界返回 [`MATIA_ERR_INVALID`]。
///
/// # Safety
/// `h` 必须是有效句柄。
#[no_mangle]
pub unsafe extern "C" fn matia_set_page(h: *mut MatiaHandle, page: u32) -> i32 {
    if h.is_null() {
        return MATIA_ERR_INVALID;
    }
    // SAFETY: h 由调用方保证有效。
    let handle = unsafe { &*h };
    let Ok(mut st) = handle.state.lock() else {
        return MATIA_ERR_INTERNAL;
    };
    let pages = st.layout.as_ref().map(|r| r.pages.len()).map_or(0, |v| v);
    if pages == 0 || page as usize >= pages {
        st.last_error = Code::InternalInvariant as i32;
        return MATIA_ERR_INVALID;
    }
    st.page = page as usize;
    st.raster_size = (0, 0);
    st.last_error = 0;
    MATIA_OK
}

/// 按 DPI 算出的自然像素尺寸（纸张 pt × dpi / 72）。
///
/// # Safety
/// `out_w`/`out_h` 必须指向可写内存（且与 handle 不重叠）。
#[no_mangle]
pub unsafe extern "C" fn matia_page_size_px(
    h: *mut MatiaHandle,
    dpi: u32,
    out_w: *mut u32,
    out_h: *mut u32,
) -> i32 {
    if h.is_null() || out_w.is_null() || out_h.is_null() || dpi == 0 {
        return MATIA_ERR_INVALID;
    }
    // SAFETY: h 由调用方保证有效。
    let handle = unsafe { &*h };
    let Ok(st) = handle.state.lock() else {
        return MATIA_ERR_INTERNAL;
    };
    let (w, hpx) = page_size_px(&st.setup, dpi);
    // SAFETY: out_w/out_h 由调用方保证可写。
    unsafe {
        out_w.write(w);
        out_h.write(hpx);
    }
    MATIA_OK
}

/// 借出当前可读帧；若上一次未归还，返回空指针（MT-8005）。
///
/// 已排版时按请求尺寸重新光栅化（同尺寸同页命中缓存）；尚未 `matia_layout`
/// 时保持全零缓冲（向后兼容只读帧的老壳层）。
///
/// # Safety
/// `h` 必须有效；返回的指针必须经 `matia_release_frame` 归还。
#[no_mangle]
pub unsafe extern "C" fn matia_acquire_frame(
    h: *mut MatiaHandle,
    width: u32,
    height: u32,
) -> *const FrameView {
    if h.is_null() || width == 0 || height == 0 {
        return std::ptr::null();
    }
    // SAFETY: h 由调用方保证有效。
    let handle = unsafe { &*h };
    let Ok(mut st) = handle.state.lock() else {
        return std::ptr::null();
    };
    if st.borrowed.is_some() {
        st.last_error = MT_FRAME_BORROWED;
        return std::ptr::null();
    }
    st.seq = st.seq.wrapping_add(1);
    let stride = width.saturating_mul(4);
    let len = (stride as usize).saturating_mul(height as usize);
    let cache_hit = st.layout.is_some()
        && st.raster_size == (width, height)
        && st.raster_page == st.page
        && st.pixels.len() == len;
    if !cache_hit {
        if st.layout.is_some() {
            match raster_only(&st, width, height) {
                Ok(v) if v.len() == len => {
                    st.pixels = v;
                    st.raster_size = (width, height);
                    st.raster_page = st.page;
                }
                Ok(_) => {
                    st.last_error = Code::InternalInvariant as i32;
                    return std::ptr::null();
                }
                Err(mt) => {
                    st.last_error = mt;
                    return std::ptr::null();
                }
            }
        } else {
            st.pixels.clear();
            st.pixels.resize(len, 0);
        }
    }
    let data = st.pixels.as_mut_ptr();
    let frame = Box::new(FrameView {
        abi: MATIA_FRAME_ABI,
        format: 0,
        seq: st.seq,
        width,
        height,
        stride,
        len: len as u64,
        data,
    });
    let ptr = &*frame as *const FrameView;
    st.borrowed = Some(frame);
    ptr
}

/// 提交渲染（软件光栅化没有批次要 flush，保留为 ABI 兼容）。
///
/// # Safety
/// `h` 必须是有效句柄。
#[no_mangle]
pub unsafe extern "C" fn matia_present(h: *mut MatiaHandle) -> i32 {
    if h.is_null() {
        return MATIA_ERR_INVALID;
    }
    MATIA_OK
}

/// 归还帧。
///
/// # Safety
/// `view` 必须是同一 handle 上 `matia_acquire_frame` 返回的指针，且只能归还一次。
#[no_mangle]
pub unsafe extern "C" fn matia_release_frame(h: *mut MatiaHandle, view: *const FrameView) -> i32 {
    if h.is_null() || view.is_null() {
        return MATIA_ERR_INVALID;
    }
    // SAFETY: h 由调用方保证有效。
    let handle = unsafe { &*h };
    let Ok(mut st) = handle.state.lock() else {
        return MATIA_ERR_INTERNAL;
    };
    match st.borrowed.as_ref() {
        Some(b) if std::ptr::eq(&**b as *const FrameView, view) => {
            st.borrowed = None;
            MATIA_OK
        }
        _ => MATIA_ERR_INVALID,
    }
}

/// 将当前文档序列化为 `.mta` 容器字节，遵循两段式缓冲约定。
/// 编辑后若无法无损移除旧 `content.json`，返回 [`MATIA_ERR_INVALID`] 并记 MT-1002。
///
/// # Safety
/// `kernel` 必须有效。`out_len` 指向可写容量/长度槽，非空 `out_ptr` 指向
/// 至少 `*out_len` 字节可写且与长度槽不重叠的内存。探测容量时传空指针和零长度。
#[no_mangle]
pub unsafe extern "C" fn matia_save(kernel: u64, out_ptr: *mut u8, out_len: *mut u64) -> i32 {
    unsafe {
        domain_call(kernel, |st| {
            if out_len.is_null() {
                return Err(MT_INVALID);
            }
            let bytes = st.snapshot()?;
            let rc = write_out(st, &bytes, out_ptr, out_len);
            if rc == MATIA_OK {
                st.last_error = 0;
            }
            Ok(rc)
        })
    }
}

/// 提交一个事务（H-14 最小事务集：UTF-8 文本插入）。
///
/// `txn`/`txn_len` 是一段合法 UTF-8 文本，插入到当前光标处并压入撤销栈
/// （清空重做栈）；空负载（`txn_len == 0`）合法、状态不变（空串插入）。
/// 非法 UTF-8 返回 [`MATIA_ERR_INVALID`] 并记 MT-8001。更大范围的事务编码
/// （属性/节点/txn id）留待 H-14 后续轮次，不在这里做假解析。
///
/// # Safety
/// `kernel` 必须是有效句柄；`txn`/`txn_len` 必须描述一块在本调用期间有效的内存。
#[no_mangle]
pub unsafe extern "C" fn matia_apply_txn(kernel: u64, txn: *const u8, txn_len: usize) -> i32 {
    let Some(ptr) = lookup_handle(kernel) else {
        record_error(kernel, MT_INVALID);
        return MATIA_ERR_INVALID;
    };
    // SAFETY: ptr 来自注册表，只能是本 crate 创建且尚未释放的 handle。
    let handle = unsafe { &*ptr };
    let Ok(mut st) = handle.state.lock() else {
        record_error(0, MT_INTERNAL);
        return MATIA_ERR_INTERNAL;
    };
    let bytes: &[u8] = if txn_len == 0 {
        &[]
    } else if txn.is_null() {
        record_error_locked(&mut st, MT_INVALID);
        return MATIA_ERR_INVALID;
    } else {
        // SAFETY: 调用方保证 txn/txn_len 有效（ABI 约定）。
        unsafe { std::slice::from_raw_parts(txn, txn_len) }
    };
    let Ok(text) = std::str::from_utf8(bytes) else {
        record_error_locked(&mut st, MT_INVALID);
        return MATIA_ERR_INVALID;
    };
    st.editor.insert(text);
    if !text.is_empty() {
        st.save_snapshot = None;
    }
    MATIA_OK
}

/// 撤销（尚未实现：MT-8002）。
///
/// # Safety
/// 参数见清单。
#[no_mangle]
pub unsafe extern "C" fn matia_undo(kernel: u64) -> i32 {
    not_implemented(kernel)
}

/// 重做（尚未实现：MT-8002）。
///
/// # Safety
/// 参数见清单。
#[no_mangle]
pub unsafe extern "C" fn matia_redo(kernel: u64) -> i32 {
    not_implemented(kernel)
}

/// 在单个可编辑段落内设置 UTF-8 选区，等值偏移放置光标。
/// 偏移以 `matia_command_state` 的 `paragraphs` 为准：段落按文档顺序排列，
/// 相邻段落起止位置相隔一个字节。越界、跨段或非字符边界返回 MT-8001。
///
/// # Safety
/// `kernel` 在调用期间有效。
#[no_mangle]
pub unsafe extern "C" fn matia_selection_set(kernel: u64, start: u64, end: u64) -> i32 {
    unsafe {
        domain_call(kernel, |st| {
            let (index, base) = st
                .paragraph_ranges()
                .find(|&(_, first, last, _)| first <= start && start <= end && end <= last)
                .map(|(index, base, _, _)| (index, base))
                .ok_or(MT_INVALID)?;
            if !st.editor.set_paragraph_selection(
                index,
                (start - base) as usize,
                (end - base) as usize,
            ) {
                return Err(MT_INVALID);
            }
            st.last_error = 0;
            Ok(MATIA_OK)
        })
    }
}

/// 页面几何（尚未实现：MT-8002）。
///
/// # Safety
/// 参数见清单；当前实现不读写任何指针。
#[no_mangle]
pub unsafe extern "C" fn matia_page_geom(
    kernel: u64,
    _page: u32,
    _out_x: *mut u32,
    _out_y: *mut u32,
    _out_w: *mut u32,
    _out_h: *mut u32,
) -> i32 {
    not_implemented(kernel)
}

/// 读取已排版文档的大纲（UTF-8 JSON 数组）。每项包含 `title` 和 0 起的 `page`。
/// 跨页标题取首次出现的页。文档变更后重新排版可更新大纲。
///
/// # Safety
/// `kernel` 在调用期间有效，输出缓冲遵循 [`write_out`] 约定。
#[no_mangle]
pub unsafe extern "C" fn matia_outline(kernel: u64, out_ptr: *mut u8, out_len: *mut u64) -> i32 {
    unsafe {
        domain_call(kernel, |st| {
            let layout = st.layout.as_ref().ok_or(MT_INVALID)?;
            let mut seen = HashSet::new();
            let mut entries = Vec::new();
            for (page, layout_page) in layout.pages.iter().enumerate() {
                for block in &layout_page.blocks {
                    if block.kind.heading_level().is_some()
                        && !block.text.is_empty()
                        && seen.insert(block.id.0)
                    {
                        entries.push(serde_json::json!({"title": block.text, "page": page}));
                    }
                }
            }
            let bytes = serde_json::to_vec(&entries).map_err(|_| MT_INTERNAL)?;
            let rc = write_out(st, &bytes, out_ptr, out_len);
            if rc == MATIA_OK {
                st.last_error = 0;
            }
            Ok(rc)
        })
    }
}

/// 设置缩放（尚未实现：MT-8002）。
///
/// # Safety
/// 参数见清单。
#[no_mangle]
pub unsafe extern "C" fn matia_set_zoom(kernel: u64, _zoom_milli: u32) -> i32 {
    not_implemented(kernel)
}

/// 请求渲染某页（尚未实现：MT-8002）。
///
/// # Safety
/// 参数见清单。
#[no_mangle]
pub unsafe extern "C" fn matia_request_page(kernel: u64, _page: u32) -> i32 {
    not_implemented(kernel)
}

/// 输出缓冲约定（`out_ptr`/`out_len` 系函数共用）：`*out_len` 入参是容量，
/// 出参是写入（或需要的）字节数。查询长度时把 `*out_len` 设 0 且 `out_ptr` 传空；
/// 容量不足时不写半截数据，只回写所需长度并返回 [`MATIA_ERR_INVALID`]。
fn write_out(st: &mut State, data: &[u8], out_ptr: *mut u8, out_len: *mut u64) -> i32 {
    if out_len.is_null() {
        record_error_locked(st, MT_INVALID);
        return MATIA_ERR_INVALID;
    }
    // SAFETY: 调用方保证 out_len 有效可写（ABI 约定）。
    let cap = unsafe { *out_len };
    let need = data.len() as u64;
    if out_ptr.is_null() || cap < need {
        // SAFETY: 同上；只回写长度，不碰 out_ptr。
        unsafe { *out_len = need };
        if out_ptr.is_null() && cap == 0 {
            return MATIA_OK;
        }
        record_error_locked(st, MT_INVALID);
        return MATIA_ERR_INVALID;
    }
    // SAFETY: 调用方保证 out_ptr 至少有 cap 字节可写，且 cap >= need。
    unsafe {
        std::ptr::copy_nonoverlapping(data.as_ptr(), out_ptr, data.len());
        *out_len = need;
    }
    MATIA_OK
}

/// 命令列表（H-14）：230 条命令 ID，每行一个（UTF-8，末尾带 `\n`）。
///
/// 输出缓冲约定见 [`write_out`]。
///
/// # Safety
/// `kernel` 必须有效；`out_ptr`/`out_len` 按 [`write_out`] 约定。
#[no_mangle]
pub unsafe extern "C" fn matia_command_list(
    kernel: u64,
    out_ptr: *mut u8,
    out_len: *mut u64,
) -> i32 {
    let Some(ptr) = lookup_handle(kernel) else {
        record_error(kernel, MT_INVALID);
        return MATIA_ERR_INVALID;
    };
    // SAFETY: ptr 来自注册表，只能是本 crate 创建且尚未释放的 handle。
    let handle = unsafe { &*ptr };
    let Ok(mut st) = handle.state.lock() else {
        record_error(0, MT_INTERNAL);
        return MATIA_ERR_INTERNAL;
    };
    let mut ids = String::with_capacity(230 * 12);
    for c in matia_presenter::commands::registry() {
        ids.push_str(c.id);
        ids.push('\n');
    }
    write_out(&mut st, ids.as_bytes(), out_ptr, out_len)
}

/// 调用命令（H-14）：经 presenter 命令执行框架跑当前编辑态。
///
/// 8 条已接通命令（H-4）返回 [`MATIA_OK`]；其余已注册命令记 MT-8002 并返回
/// [`MATIA_ERR_NOT_IMPLEMENTED`]；不在 230 条注册表内的 ID 记 MT-8001 并返回
/// [`MATIA_ERR_INVALID`]。`args`/`args_len` 目前 8 条命令都不消费（保留位）。
///
/// # Safety
/// `kernel` 必须有效；`id`/`args` 在非零长度时必须描述有效内存。
#[no_mangle]
pub unsafe extern "C" fn matia_command_invoke(
    kernel: u64,
    id: *const u8,
    id_len: usize,
    args: *const u8,
    args_len: usize,
) -> i32 {
    let Some(ptr) = lookup_handle(kernel) else {
        record_error(kernel, MT_INVALID);
        return MATIA_ERR_INVALID;
    };
    // SAFETY: ptr 来自注册表，只能是本 crate 创建且尚未释放的 handle。
    let handle = unsafe { &*ptr };
    let Ok(mut st) = handle.state.lock() else {
        record_error(0, MT_INTERNAL);
        return MATIA_ERR_INTERNAL;
    };
    if id_len == 0 || id.is_null() {
        record_error_locked(&mut st, MT_INVALID);
        return MATIA_ERR_INVALID;
    }
    // SAFETY: 调用方保证 id/id_len 描述有效内存。
    let id_bytes = unsafe { std::slice::from_raw_parts(id, id_len) };
    let Ok(cmd_id) = std::str::from_utf8(id_bytes) else {
        record_error_locked(&mut st, MT_INVALID);
        return MATIA_ERR_INVALID;
    };
    let _ = (args, args_len); // 保留位：8 条命令均无参数
    match commands_exec::execute(cmd_id, &mut st.editor) {
        CommandOutcome::Done => {
            if matches!(cmd_id, "edit.cmd00" | "edit.cmd01") {
                st.save_snapshot = None;
            }
            MATIA_OK
        }
        CommandOutcome::Unimplemented { .. } => {
            record_error_locked(&mut st, MT_NOT_IMPLEMENTED);
            MATIA_ERR_NOT_IMPLEMENTED
        }
        CommandOutcome::Unknown { .. } => {
            record_error_locked(&mut st, MT_INVALID);
            MATIA_ERR_INVALID
        }
    }
}

/// `text`、`cursor`、`selection` 仍表示当前段内状态。
fn state_json(st: &State) -> String {
    let editor = &st.editor;
    let paragraphs: Vec<_> = st
        .paragraph_ranges()
        .take(st.edit_paragraphs.len())
        .map(|(index, start, end, text)| {
            let id = &st.source.tree().nodes[st.edit_paragraphs[index]].id;
            let preview: String = text.chars().take(40).collect();
            serde_json::json!({"id": id, "start": start, "end": end, "preview": preview})
        })
        .collect();
    let paragraph_id = st
        .edit_paragraphs
        .get(editor.paragraph())
        .map(|&node| &st.source.tree().nodes[node].id);
    let text = serde_json::json!(editor.text());
    let selection = serde_json::json!(editor.selection());
    let paragraph_id = serde_json::json!(paragraph_id);
    let paragraphs = serde_json::json!(paragraphs);
    format!(
        "{{\"text\":{text},\"cursor\":{},\"selection\":{selection},\"page\":{},\"page_count\":{},\"zoom_percent\":{},\"undo_depth\":{},\"redo_depth\":{},\"paragraph_id\":{paragraph_id},\"paragraphs\":{paragraphs}}}",
        editor.cursor(),
        editor.page(),
        editor.page_count(),
        editor.zoom_percent(),
        editor.undo_depth(),
        editor.redo_depth()
    )
}

/// 查询命令状态，返回 UTF-8 JSON。`paragraph_id` 是当前段落 ID（尚无段落时为 null）。
/// `paragraphs` 列出可编辑段落的 `id`、`start`、`end` 和 `preview`，供 [`matia_selection_set`] 使用。
///
/// `id` 必须在 230 条注册表内（否则 MT-8001 / [`MATIA_ERR_INVALID`]）；输出缓冲
/// 约定见 [`write_out`]。
///
/// # Safety
/// `kernel` 必须有效；`id`/`out_ptr`/`out_len` 按约定。
#[no_mangle]
pub unsafe extern "C" fn matia_command_state(
    kernel: u64,
    id: *const u8,
    id_len: usize,
    out_ptr: *mut u8,
    out_len: *mut u64,
) -> i32 {
    let Some(ptr) = lookup_handle(kernel) else {
        record_error(kernel, MT_INVALID);
        return MATIA_ERR_INVALID;
    };
    // SAFETY: ptr 来自注册表，只能是本 crate 创建且尚未释放的 handle。
    let handle = unsafe { &*ptr };
    let Ok(mut st) = handle.state.lock() else {
        record_error(0, MT_INTERNAL);
        return MATIA_ERR_INTERNAL;
    };
    if id_len == 0 || id.is_null() {
        record_error_locked(&mut st, MT_INVALID);
        return MATIA_ERR_INVALID;
    }
    // SAFETY: 调用方保证 id/id_len 描述有效内存。
    let id_bytes = unsafe { std::slice::from_raw_parts(id, id_len) };
    let Ok(cmd_id) = std::str::from_utf8(id_bytes) else {
        record_error_locked(&mut st, MT_INVALID);
        return MATIA_ERR_INVALID;
    };
    if !matia_presenter::commands::registry()
        .iter()
        .any(|c| c.id == cmd_id)
    {
        record_error_locked(&mut st, MT_INVALID);
        return MATIA_ERR_INVALID;
    }
    let json = state_json(&st);
    write_out(&mut st, json.as_bytes(), out_ptr, out_len)
}

/// 键位表（尚未实现：MT-8002）。
///
/// # Safety
/// 参数见清单；当前实现不读写任何指针。
#[no_mangle]
pub unsafe extern "C" fn matia_keymap(kernel: u64, _out_ptr: *mut u8, _out_len: *mut u64) -> i32 {
    not_implemented(kernel)
}

/// 轮询最早完成的任务，输出 UTF-8 JSON `{"task_id":1,"error":0}`。
/// `error` 为 MT 编号（0 代表成功）。队列为空时成功返回零字节。
/// 插件事件另带 `changed` 布尔字段。只有成功取出事件才提交改动。
/// 长度探测和容量不足时保留事件。有文档改动的事件须在归还借出的页帧后取出。
///
/// # Safety
/// 句柄在调用期间有效；输出遵循两段式缓冲约定。
#[no_mangle]
pub unsafe extern "C" fn matia_poll_event(kernel: u64, out_ptr: *mut u8, out_len: *mut u64) -> i32 {
    unsafe {
        domain_call(kernel, |st| {
            let borrowed = st.borrowed.is_some();
            let has_heading_edit = st.heading_plugin.has_edit();
            let Some(event) = st.tasks.peek()? else {
                return Ok(write_out(st, &[], out_ptr, out_len));
            };
            let id = event.id;
            let changed = match &event.result {
                Ok(Effect::Heading(edit)) => edit.is_some(),
                Ok(Effect::UndoHeading) => has_heading_edit,
                _ => false,
            };
            if changed && borrowed && !out_ptr.is_null() {
                return Err(MT_FRAME_BORROWED);
            }
            let error = event.result.as_ref().err().copied().unwrap_or(0);
            let plugin = st.heading_task == Some(id);
            let json = if plugin {
                format!(r#"{{"task_id":{id},"error":{error},"changed":{changed}}}"#)
            } else {
                format!(r#"{{"task_id":{id},"error":{error}}}"#)
            };
            let rc = write_out(st, json.as_bytes(), out_ptr, out_len);
            if rc == MATIA_OK && !out_ptr.is_null() {
                let completion = st.tasks.consume().ok_or(MT_INTERNAL)?;
                if plugin {
                    st.heading_task = None;
                }
                if changed {
                    match completion.result {
                        Ok(Effect::Heading(Some(tree))) => st.heading_plugin.apply_prefix(tree),
                        Ok(Effect::UndoHeading) => {
                            st.heading_plugin.undo();
                        }
                        _ => return Err(MT_INTERNAL),
                    }
                    st.heading_changed();
                }
            }
            Ok(rc)
        })
    }
}

/// 订阅事件（尚未实现：MT-8002）。
///
/// # Safety
/// 参数见清单。
#[no_mangle]
pub unsafe extern "C" fn matia_subscribe(kernel: u64, _mask: u32) -> u64 {
    not_implemented_u64(kernel)
}

/// 诊断信息（尚未实现：MT-8002）。
///
/// # Safety
/// 参数见清单；当前实现不读写任何指针。
#[no_mangle]
pub unsafe extern "C" fn matia_diagnostics(
    kernel: u64,
    _out_ptr: *mut u8,
    _out_len: *mut u64,
) -> i32 {
    not_implemented(kernel)
}

/// 提交异步任务。`kind=1` 接收内置首标题插件的 UTF-8 命令 ID（添加或撤销）。
/// 同一文档一次只接受一个插件任务，完成结果经 [`matia_poll_event`] 取得。
/// 提交失败返回 0，具体错误由 [`matia_last_error`] 读取。
///
/// # Safety
/// 句柄在调用期间有效，`args` 描述本次调用可读的 `args_len` 字节。
#[no_mangle]
pub unsafe extern "C" fn matia_task_submit(
    kernel: u64,
    kind: u32,
    args: *const u8,
    args_len: usize,
) -> u64 {
    let mut task = 0;
    unsafe {
        domain_call(kernel, |st| {
            if kind != 1 {
                return Err(MT_NOT_IMPLEMENTED);
            }
            if args.is_null() || args_len == 0 || args_len > isize::MAX as usize {
                return Err(MT_INVALID);
            }
            task = st.submit_heading_plugin(std::slice::from_raw_parts(args, args_len))?;
            Ok(MATIA_OK)
        });
    }
    task
}

/// 提交 PDF 导出任务。提交失败返回 0，完成结果经 [`matia_poll_event`] 取得。
///
/// # Safety
/// 句柄在调用期间有效；路径指针描述本调用期间可读的 UTF-8 字节。
#[no_mangle]
pub unsafe extern "C" fn matia_export_pdf(
    kernel: u64,
    out_path: *const u8,
    out_path_len: usize,
) -> u64 {
    unsafe { export::submit(kernel, out_path, out_path_len, ExportFormat::Pdf) }
}

/// 提交多页 SVG 导出任务。提交失败返回 0，完成结果经 [`matia_poll_event`] 取得。
///
/// # Safety
/// 句柄在调用期间有效；路径指针描述本调用期间可读的 UTF-8 字节。
#[no_mangle]
pub unsafe extern "C" fn matia_export_svg(
    kernel: u64,
    out_path: *const u8,
    out_path_len: usize,
) -> u64 {
    unsafe { export::submit(kernel, out_path, out_path_len, ExportFormat::Svg) }
}

/// 提交单文件 HTML 导出任务。提交失败返回 0，完成结果经 [`matia_poll_event`] 取得。
///
/// # Safety
/// 句柄在调用期间有效；路径指针描述本调用期间可读的 UTF-8 字节。
#[no_mangle]
pub unsafe extern "C" fn matia_export_html(
    kernel: u64,
    out_path: *const u8,
    out_path_len: usize,
) -> u64 {
    unsafe { export::submit(kernel, out_path, out_path_len, ExportFormat::Html) }
}

/// 由 `.mta` 的 `anim/source.json` 提交 beta-1 mdeck 导出，无需字体。
/// 提交失败返回 0，完成结果经 [`matia_poll_event`] 取得。
///
/// # Safety
/// 句柄在调用期间有效；路径指针描述本调用期间可读的 UTF-8 字节。
#[no_mangle]
pub unsafe extern "C" fn matia_export_mdeck(
    kernel: u64,
    out_path: *const u8,
    out_path_len: usize,
) -> u64 {
    unsafe { export::submit(kernel, out_path, out_path_len, ExportFormat::Mdeck) }
}

/// 图形场景（尚未实现：MT-8002）。
///
/// # Safety
/// 参数见清单；当前实现不读写任何指针。
#[no_mangle]
pub unsafe extern "C" fn matia_graphics_scene(
    kernel: u64,
    _scene: u64,
    _out_ptr: *mut u8,
    _out_len: *mut u64,
) -> i32 {
    not_implemented(kernel)
}

/// 创建图形对象（尚未实现：MT-8002）。
///
/// # Safety
/// 参数见清单；当前实现不读写任何指针。
#[no_mangle]
pub unsafe extern "C" fn matia_graphics_figure_create(
    kernel: u64,
    _scene: u64,
    _figure: *const u8,
    _figure_len: usize,
) -> u64 {
    not_implemented_u64(kernel)
}

/// 开始路径（尚未实现：MT-8002）。
///
/// # Safety
/// 参数见清单。
#[no_mangle]
pub unsafe extern "C" fn matia_graphics_path_begin(kernel: u64, _scene: u64) -> i32 {
    not_implemented(kernel)
}

/// 路径连线（尚未实现：MT-8002）。
///
/// # Safety
/// 参数见清单。
#[no_mangle]
pub unsafe extern "C" fn matia_graphics_path_line_to(
    kernel: u64,
    _scene: u64,
    _x: u32,
    _y: u32,
) -> i32 {
    not_implemented(kernel)
}

/// 闭合路径（尚未实现：MT-8002）。
///
/// # Safety
/// 参数见清单。
#[no_mangle]
pub unsafe extern "C" fn matia_graphics_path_close(kernel: u64, _scene: u64) -> i32 {
    not_implemented(kernel)
}

// The caller owns the kernel for the complete call (including both lock acquisitions).
unsafe fn domain_call(kernel: u64, call: impl FnOnce(&mut State) -> Result<i32, i32>) -> i32 {
    let Some(ptr) = lookup_handle(kernel) else {
        record_error(0, MT_INVALID);
        return MATIA_ERR_INVALID;
    };
    let Ok(mut st) = (unsafe { &*ptr }).state.lock() else {
        record_error(0, MT_INTERNAL);
        return MATIA_ERR_INTERNAL;
    };
    match call(&mut st) {
        Ok(rc) => rc,
        Err(mt) => {
            record_error_locked(&mut st, mt);
            MATIA_ERR_INVALID
        }
    }
}

fn image_by_id(st: &State, id: u64) -> Result<&matia_kernel::image::RgbaImage, i32> {
    let index = id
        .checked_sub(1)
        .and_then(|n| usize::try_from(n).ok())
        .ok_or(MT_INVALID)?;
    st.images.get(index).ok_or(MT_INVALID)
}

/// 解码 PNG，输出本句柄内有效的 8 字节小端资源 ID。长度探测不分配 ID。
/// 每句柄最多保留 128 个资源、合计 64 MiB RGBA；关闭句柄即释放。
///
/// # Safety
/// `kernel` 在调用期间有效；输入可读且不与输出重叠，输出遵循两段式缓冲约定。
#[no_mangle]
pub unsafe extern "C" fn matia_image_decode(
    kernel: u64,
    data: *const u8,
    data_len: usize,
    out_ptr: *mut u8,
    out_len: *mut u64,
) -> i32 {
    unsafe {
        domain_call(kernel, |st| {
            if data.is_null() || data_len == 0 || data_len > matia_kernel::image::MAX_PNG_BYTES {
                return Err(MT_INVALID);
            }
            let image = matia_kernel::image::decode_png(std::slice::from_raw_parts(data, data_len))
                .map_err(|_| 4001)?;
            if st.images.len() >= 128
                || st.images.iter().map(|im| im.pixels().len()).sum::<usize>()
                    + image.pixels().len()
                    > 64 * 1024 * 1024
            {
                return Err(4001);
            }
            let id = st.images.len() as u64 + 1;
            let rc = write_out(st, &id.to_le_bytes(), out_ptr, out_len);
            if !out_ptr.is_null() && rc == MATIA_OK {
                st.images.push(image);
            }
            Ok(rc)
        })
    }
}

/// 缩放资源到指定尺寸，输出 RGBA8 PNG 文件字节。
///
/// # Safety
/// 句柄在调用期间有效；输出遵循两段式缓冲约定。
#[no_mangle]
pub unsafe extern "C" fn matia_image_thumbnail(
    kernel: u64,
    _id: u64,
    _width: u32,
    _height: u32,
    _out_ptr: *mut u8,
    _out_len: *mut u64,
) -> i32 {
    unsafe {
        domain_call(kernel, |st| {
            let data = image_by_id(st, _id)?
                .resize(_width, _height)
                .and_then(|im| im.view().encode_png())
                .map_err(|_| 4001)?;
            Ok(write_out(st, &data, _out_ptr, _out_len))
        })
    }
}

/// 返回 UTF-8 JSON 元数据（width/height 单位为像素，format 为 rgba8）。
///
/// # Safety
/// 句柄在调用期间有效；输出遵循两段式缓冲约定。
#[no_mangle]
pub unsafe extern "C" fn matia_image_metadata(
    kernel: u64,
    _id: u64,
    _out_ptr: *mut u8,
    _out_len: *mut u64,
) -> i32 {
    unsafe {
        domain_call(kernel, |st| {
            let im = image_by_id(st, _id)?;
            let data = format!(
                "{{\"width\":{},\"height\":{},\"format\":\"rgba8\"}}",
                im.width(),
                im.height()
            );
            Ok(write_out(st, data.as_bytes(), _out_ptr, _out_len))
        })
    }
}

/// 输出逐像素 8-bit alpha；完全不透明的资源输出零字节（无 SMask）。
///
/// # Safety
/// 句柄在调用期间有效；输出遵循两段式缓冲约定。
#[no_mangle]
pub unsafe extern "C" fn matia_image_mask(
    kernel: u64,
    _id: u64,
    _out_ptr: *mut u8,
    _out_len: *mut u64,
) -> i32 {
    unsafe {
        domain_call(kernel, |st| {
            let (_, mask) = image_by_id(st, _id)?.view().split_rgb_alpha();
            Ok(write_out(
                st,
                mask.as_deref().unwrap_or_default(),
                _out_ptr,
                _out_len,
            ))
        })
    }
}

/// 列出文档内的 PNG 素材和缺失引用，输出 UTF-8 JSON 数组。
/// 条目含 `id`、`name`、`diagnostic`；缺失引用没有预览 ID。
///
/// # Safety
/// 句柄在调用期间有效；输出遵循两段式缓冲约定。
#[no_mangle]
pub unsafe extern "C" fn matia_image_assets(
    kernel: u64,
    out_ptr: *mut u8,
    out_len: *mut u64,
) -> i32 {
    unsafe {
        domain_call(kernel, |st| {
            if st.image_assets.is_none() {
                st.image_assets = Some(ImageAssets::read(&st.source)?);
            }
            let data = st.image_assets.as_ref().ok_or(MT_INTERNAL)?.listing();
            Ok(write_out(st, &data, out_ptr, out_len))
        })
    }
}

/// 预览指定的文档 PNG 素材，保留宽高比，最长边不超过 512 像素。
/// ID 来自 `matia_image_assets`；读取或解码失败的诊断号为 MT-4001。
///
/// # Safety
/// 句柄在调用期间有效；输出遵循两段式缓冲约定。
#[no_mangle]
pub unsafe extern "C" fn matia_image_preview(
    kernel: u64,
    id: u64,
    out_ptr: *mut u8,
    out_len: *mut u64,
) -> i32 {
    unsafe {
        domain_call(kernel, |st| {
            if st.image_assets.is_none() {
                st.image_assets = Some(ImageAssets::read(&st.source)?);
            }
            let data = st
                .image_assets
                .as_mut()
                .ok_or(MT_INTERNAL)?
                .preview(&st.source, id)?;
            Ok(write_out(st, &data, out_ptr, out_len))
        })
    }
}

/// 读取 .mta 中符合 beta-1 的 `anim/source.json`，输出校验过的完整 JSON；无动画返回 MT-8001。
///
/// # Safety
/// 句柄在调用期间有效；输出遵循两段式缓冲约定。
#[no_mangle]
pub unsafe extern "C" fn matia_anim_timeline(
    kernel: u64,
    _out_ptr: *mut u8,
    _out_len: *mut u64,
) -> i32 {
    unsafe {
        domain_call(kernel, |st| {
            let bytes = Arc::clone(&st.source.animation().ok_or(MT_INVALID)?.0);
            Ok(write_out(st, &bytes, _out_ptr, _out_len))
        })
    }
}

/// 输出指定毫秒位置的 JSON 数组（target, x/y 定点位移与千分比 opacity）。
///
/// # Safety
/// 句柄在调用期间有效；输出遵循两段式缓冲约定。
#[no_mangle]
pub unsafe extern "C" fn matia_anim_sample(
    kernel: u64,
    _t_ms: u64,
    _out_ptr: *mut u8,
    _out_len: *mut u64,
) -> i32 {
    unsafe {
        domain_call(kernel, |st| {
            let (_, timeline) = st.source.animation().ok_or(MT_INVALID)?;
            let at = _t_ms.min(u64::from(timeline.duration())) as u32;
            let samples: Vec<_> = timeline.sample(at).into_iter().map(|s| serde_json::json!({"target":s.target,"x":s.x.milli(),"y":s.y.milli(),"opacity":s.opacity})).collect();
            let bytes = serde_json::to_vec(&samples).map_err(|_| MT_INTERNAL)?;
            Ok(write_out(st, &bytes, _out_ptr, _out_len))
        })
    }
}

/// 播放控制（尚未实现：MT-8002）。
///
/// # Safety
/// 参数见清单。
#[no_mangle]
pub unsafe extern "C" fn matia_anim_play_control(kernel: u64, _op: u32) -> i32 {
    not_implemented(kernel)
}

/// 设置关键帧（尚未实现：MT-8002）。
///
/// # Safety
/// 参数见清单；当前实现不读写任何指针。
#[no_mangle]
pub unsafe extern "C" fn matia_anim_keyframe_set(
    kernel: u64,
    _t_ms: u64,
    _value: *const u8,
    _value_len: usize,
) -> i32 {
    not_implemented(kernel)
}

/// 从 UTF-8 目录路径向 CLI 默认插件仓库安装，校验和落盘由 PluginStore 执行；不启动代码。
///
/// # Safety
/// 路径内存在调用期间可读，句柄在调用期间有效。
#[no_mangle]
pub unsafe extern "C" fn matia_plugin_install(
    kernel: u64,
    _path: *const u8,
    _path_len: usize,
) -> i32 {
    unsafe {
        domain_call(kernel, |st| {
            if _path.is_null() || _path_len == 0 || _path_len > isize::MAX as usize {
                return Err(MT_INVALID);
            }
            let path = std::str::from_utf8(std::slice::from_raw_parts(_path, _path_len))
                .map_err(|_| MT_INVALID)?;
            // PluginStore's read-modify-write index must be serialized across ABI kernels.
            static INSTALL: Mutex<()> = Mutex::new(());
            let _lock = INSTALL.lock().map_err(|_| MT_INTERNAL)?;
            st.plugin_store
                .as_ref()
                .ok_or(MT_INVALID)?
                .install(std::path::Path::new(path))
                .map_err(|e| i32::from(e.code.number()))?;
            Ok(MATIA_OK)
        })
    }
}

/// `enabled=1` 为当前句柄授予内置首标题示例读写权限，`0` 撤销执行权限。
/// 启用只加载随应用编译的清单和源码，调用前仍不会启动 Python。
///
/// # Safety
/// 句柄在调用期间有效；`plugin_id` 描述有效的 UTF-8 字节。
#[no_mangle]
pub unsafe extern "C" fn matia_plugin_enable(
    kernel: u64,
    plugin_id: *const u8,
    plugin_id_len: usize,
    enabled: u32,
) -> i32 {
    unsafe {
        domain_call(kernel, |st| {
            check_heading_plugin_id(plugin_id, plugin_id_len)?;
            if st.heading_task.is_some() {
                return Err(MT_INVALID);
            }
            st.heading_plugin.set_enabled(enabled)?;
            record_error_locked(st, 0);
            Ok(MATIA_OK)
        })
    }
}

/// 调用内置示例的 `plugin.com.matia.example.heading.prefix_heading`，或用
/// `plugin.com.matia.example.heading.undo_prefix_heading` 撤销本句柄上的该次修改。
/// 两条命令均无参数，修改文档后重新排版方可取新帧。
///
/// # Safety
/// 句柄在调用期间有效；`plugin_id` 和 `command` 描述有效的 UTF-8 字节。
#[no_mangle]
pub unsafe extern "C" fn matia_plugin_command_invoke(
    kernel: u64,
    plugin_id: *const u8,
    plugin_id_len: usize,
    command: *const u8,
    command_len: usize,
    _args: *const u8,
    args_len: usize,
) -> i32 {
    unsafe {
        domain_call(kernel, |st| {
            check_heading_plugin_id(plugin_id, plugin_id_len)?;
            if command.is_null()
                || command_len == 0
                || command_len > isize::MAX as usize
                || args_len != 0
            {
                return Err(MT_INVALID);
            }
            st.invoke_heading_plugin(std::slice::from_raw_parts(command, command_len))?;
            record_error_locked(st, 0);
            Ok(MATIA_OK)
        })
    }
}

unsafe fn check_heading_plugin_id(id: *const u8, len: usize) -> Result<(), i32> {
    if id.is_null() || len == 0 || len > isize::MAX as usize {
        return Err(MT_INVALID);
    }
    let id = unsafe { std::slice::from_raw_parts(id, len) };
    if id != heading_plugin::ID.as_bytes() {
        return Err(heading_plugin::PERMISSION_DENIED);
    }
    Ok(())
}

/// 插件工作区描述符（尚未实现：MT-8002）。
///
/// # Safety
/// 参数见清单；当前实现不读写任何指针。
#[no_mangle]
pub unsafe extern "C" fn matia_plugin_workspace_descriptor(
    kernel: u64,
    _plugin_id: *const u8,
    _plugin_id_len: usize,
    _out_ptr: *mut u8,
    _out_len: *mut u64,
) -> i32 {
    not_implemented(kernel)
}

/// 输出 CLI 默认插件仓库的当前版本列表（UTF-8 JSON，元素含 id/name/version）。
///
/// # Safety
/// 句柄在调用期间有效；输出遵循两段式缓冲约定。
#[no_mangle]
pub unsafe extern "C" fn matia_plugin_list(
    kernel: u64,
    _out_ptr: *mut u8,
    _out_len: *mut u64,
) -> i32 {
    unsafe {
        domain_call(kernel, |st| {
            let plugins = st
                .plugin_store
                .as_ref()
                .ok_or(MT_INVALID)?
                .list()
                .map_err(|e| i32::from(e.code.number()))?;
            let rows: Vec<_> = plugins
                .into_iter()
                .map(|p| serde_json::json!({"id":p.id,"name":p.name,"version":p.version}))
                .collect();
            let bytes = serde_json::to_vec(&rows).map_err(|_| MT_INTERNAL)?;
            Ok(write_out(st, &bytes, _out_ptr, _out_len))
        })
    }
}

/// 字体状态（尚未实现：MT-8002）。
///
/// # Safety
/// 参数见清单；当前实现不读写任何指针。
#[no_mangle]
pub unsafe extern "C" fn matia_font_status(
    kernel: u64,
    _out_ptr: *mut u8,
    _out_len: *mut u64,
) -> i32 {
    not_implemented(kernel)
}

/// 性能统计（尚未实现：MT-8002）。
///
/// # Safety
/// 参数见清单；当前实现不读写任何指针。
#[no_mangle]
pub unsafe extern "C" fn matia_perf_stats(
    kernel: u64,
    _out_ptr: *mut u8,
    _out_len: *mut u64,
) -> i32 {
    not_implemented(kernel)
}

/// 读取设置（尚未实现：MT-8002）。
///
/// # Safety
/// 参数见清单；当前实现不读写任何指针。
#[no_mangle]
pub unsafe extern "C" fn matia_settings_get(
    kernel: u64,
    _key: *const u8,
    _key_len: usize,
    _out_ptr: *mut u8,
    _out_len: *mut u64,
) -> i32 {
    not_implemented(kernel)
}

/// 写入设置（尚未实现：MT-8002）。
///
/// # Safety
/// 参数见清单；当前实现不读写任何指针。
#[no_mangle]
pub unsafe extern "C" fn matia_settings_set(
    kernel: u64,
    _key: *const u8,
    _key_len: usize,
    _value: *const u8,
    _value_len: usize,
) -> i32 {
    not_implemented(kernel)
}

// ---------------------------------------------------------------- 内部实现

/// 纸张 pt → 像素（`dpi` 定标，夹在 `1..=MAX_FRAME_PX`）。
fn page_size_px(setup: &PageSetup, dpi: u32) -> (u32, u32) {
    let conv = |pt: f64| -> u32 {
        let v = (pt * dpi as f64 / 72.0).round();
        if !v.is_finite() || v < 1.0 {
            1
        } else if v > MAX_FRAME_PX as f64 {
            MAX_FRAME_PX
        } else {
            v as u32
        }
    };
    (
        conv(setup.width.to_pt_f64()),
        conv(setup.height.to_pt_f64()),
    )
}

/// 排版 + 光栅化（同时产出 `LayoutResult` 与 RGBA8）。
fn render_state(st: &State, width: u32, height: u32) -> Result<(LayoutResult, Vec<u8>), i32> {
    let renderer = Renderer::new(&st.font).map_err(|e| e.code.number() as i32)?;
    let snapshot = st.current_document()?;
    let tree = snapshot.tree();
    let res = if tree
        .nodes
        .iter()
        .any(|node| node.kind == "Figure" && !node.unknown)
    {
        let font = skrifa::FontRef::new(&st.font).map_err(|_| MT_NO_FONT)?;
        export::layout_document(&snapshot, &font, &st.setup)?.0
    } else {
        renderer
            .layout(tree, &st.setup)
            .map_err(|e| i32::from(e.code.number()))?
    };
    let img = renderer
        .rasterize(&res, st.page, width, height)
        .map_err(|e| e.code.number() as i32)?;
    Ok((res, img.to_rgba8()))
}

/// 只重光栅化（复用已有 `LayoutResult`；换像素尺寸时不重排）。
fn raster_only(st: &State, width: u32, height: u32) -> Result<Vec<u8>, i32> {
    let res = match st.layout.as_ref() {
        Some(r) => r,
        None => return Err(Code::InternalInvariant as i32),
    };
    let renderer = Renderer::new(&st.font).map_err(|e| e.code.number() as i32)?;
    let img = renderer
        .rasterize(res, st.page, width, height)
        .map_err(|e| e.code.number() as i32)?;
    Ok(img.to_rgba8())
}

#[cfg(test)]
mod tests {
    use super::*;
    use matia_kernel::container::{
        self, MtaArchive, CANONICAL_ENTRY, CHECKSUMS_ENTRY, MANIFEST_ENTRY,
    };
    use matia_kernel::doc::Tree;
    use sha2::{Digest, Sha256};

    /// 单测串行锁：全局 last_error 在并行测试间会互相覆盖。
    static TEST_SERIAL: Mutex<()> = Mutex::new(());

    fn serial() -> std::sync::MutexGuard<'static, ()> {
        TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn font_bytes() -> Vec<u8> {
        let p = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
        );
        std::fs::read(p).expect("字体必须存在（assets/fonts 已入库）")
    }

    fn query(mut call: impl FnMut(*mut u8, *mut u64) -> i32) -> Vec<u8> {
        let mut size = 0;
        assert_eq!(call(std::ptr::null_mut(), &mut size), MATIA_OK);
        let mut bytes = vec![0; size as usize];
        assert_eq!(call(bytes.as_mut_ptr(), &mut size), MATIA_OK);
        bytes
    }

    fn assert_checksums(doc: &[u8], with_sizes: bool) {
        let entries = container::read_entries(doc).unwrap();
        let checksum = |data| format!("{:x}", Sha256::digest(data));
        let manifest = entries
            .iter()
            .find(|(name, _)| name == CHECKSUMS_ENTRY)
            .unwrap();
        let text = std::str::from_utf8(&manifest.1).unwrap();
        let mut records = text.lines();
        for (name, data) in entries.iter().filter(|(name, _)| name != CHECKSUMS_ENTRY) {
            let (hash, fields) = records.next().unwrap().split_once("  ").unwrap();
            assert_eq!(hash, checksum(data), "{name}");
            if with_sizes {
                let (size, listed) = fields.trim_start().split_once("  ").unwrap();
                assert_eq!(size.parse::<usize>().unwrap(), data.len(), "{name}");
                assert_eq!(listed, name);
            } else {
                assert_eq!(fields, name);
            }
        }
        assert_eq!(records.next(), None);
    }

    pub(super) fn test_dir(label: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!(
            "matia-abi-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        root
    }

    unsafe fn wait_for_event(kernel: u64, task_id: u64) -> u64 {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
        let mut size = 0;
        while size == 0 {
            assert_eq!(
                unsafe { matia_poll_event(kernel, std::ptr::null_mut(), &mut size) },
                MATIA_OK
            );
            if size == 0 {
                assert!(
                    std::time::Instant::now() < until,
                    "task {task_id} timed out"
                );
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        size
    }

    unsafe fn assert_export_event(kernel: u64, task_id: u64, error: i32) {
        let size = unsafe { wait_for_event(kernel, task_id) };
        let mut too_small = [0xa5];
        let mut cap = 1;
        assert_eq!(
            unsafe { matia_poll_event(kernel, too_small.as_mut_ptr(), &mut cap) },
            MATIA_ERR_INVALID
        );
        assert_eq!(cap, size);
        assert_eq!(too_small, [0xa5]);
        let payload: serde_json::Value =
            serde_json::from_slice(&query(|p, n| unsafe { matia_poll_event(kernel, p, n) }))
                .unwrap();
        assert_eq!(
            payload,
            serde_json::json!({"task_id":task_id,"error":error})
        );
    }

    #[test]
    fn open_edit_save_and_reopen_legacy_container() {
        let _serial = serial();
        let manifest = br#"{"format_version":2,"title":"Example","other":{"keep":true}}"#;
        let canonical = b"format_version\t2\ndoc-0001\tDocument\t-\t0\npar-0001\tParagraph\t0\t0\n";
        let doc = container::encode(&[
            (MANIFEST_ENTRY, manifest),
            (CANONICAL_ENTRY, canonical),
            ("content.json", b"{}"),
            ("resources/data.bin", b"\x00\xff"),
            ("meta/custom.json", b"{\"retain\":true}"),
        ])
        .unwrap();
        let text = "中文\t输入\n反斜杠\\";
        unsafe {
            let kernel = matia_open(doc.as_ptr(), doc.len()) as u64;
            assert_ne!(kernel, 0);
            assert_eq!(query(|p, n| matia_save(kernel, p, n)), doc);
            assert_eq!(matia_apply_txn(kernel, text.as_ptr(), text.len()), MATIA_OK);

            let mut short = [0xa5];
            let mut needed = 1;
            assert_eq!(
                matia_save(kernel, short.as_mut_ptr(), &mut needed),
                MATIA_ERR_INVALID
            );
            assert_eq!(short, [0xa5]);
            assert_eq!(matia_last_error(kernel), MT_INVALID);
            let saved = query(|p, n| matia_save(kernel, p, n));
            assert_eq!(saved.len() as u64, needed);
            assert_eq!(matia_last_error(kernel), 0);
            let entries = container::read_entries(&saved).unwrap();
            assert_eq!(entries.len(), 4);
            assert_eq!(entries[2], ("resources/data.bin".into(), vec![0, 255]));
            assert_eq!(
                entries[3],
                ("meta/custom.json".into(), b"{\"retain\":true}".to_vec())
            );
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&entries[0].1).unwrap(),
                serde_json::json!({"format_version": 3, "title": "Example", "other": {"keep": true}})
            );
            let reopened = matia_open(saved.as_ptr(), saved.len()) as u64;
            assert_ne!(reopened, 0);
            let state =
                query(|p, n| matia_command_state(reopened, b"edit.cmd00".as_ptr(), 10, p, n));
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&state).unwrap()["text"],
                text
            );
            assert_eq!(matia_kernel_close(reopened), MATIA_OK);

            let invoke = |id: &[u8]| {
                matia_command_invoke(kernel, id.as_ptr(), id.len(), std::ptr::null(), 0)
            };
            assert_eq!(invoke(b"edit.cmd00"), MATIA_OK);
            assert_eq!(query(|p, n| matia_save(kernel, p, n)), doc);
            assert_eq!(invoke(b"edit.cmd01"), MATIA_OK);
            assert_eq!(query(|p, n| matia_save(kernel, p, n)), saved);
            assert_eq!(matia_kernel_close(kernel), MATIA_OK);
        }
    }

    fn v3_book(section_props: &serde_json::Value) -> Vec<u8> {
        let canonical = "format_version\t3\ndoc-0001\tDocument\t-\t0\t\n\
                         sec-0002\tSection\t0\t0\t\nh-0003\tHeading\t1\t0\t第一章\n\
                         par-0004\tParagraph\t1\t0\t正文一段。\nh-0005\tHeading\t1\t0\t第一节\n";
        let json = serde_json::json!({"root":{"id":"doc-0001","type":"Document","text":"","children":[
            {"id":"sec-0002","type":"Section","text":"","props":section_props,"children":[
                {"id":"h-0003","type":"Heading","text":"第一章","props":{"level":1}},
                {"id":"par-0004","type":"Paragraph","text":"正文一段。"},
                {"id":"h-0005","type":"Heading","text":"第一节","props":{"level":2,"font_size":14000}}
            ]}]}}).to_string();
        container::encode(&[
            (MANIFEST_ENTRY, br#"{"format_version":3,"title":"Legacy"}"#),
            (CANONICAL_ENTRY, canonical.as_bytes()),
            ("content.json", json.as_bytes()),
            (
                CHECKSUMS_ENTRY,
                format!("{:x}  content.json\n", Sha256::digest(json.as_bytes())).as_bytes(),
            ),
        ])
        .unwrap()
    }

    #[test]
    fn selecting_editable_paragraphs_preserves_document_history_and_reopen() {
        let _serial = serial();
        let doc = "format_version\t4\ndoc-0001\tDocument\t-\t0\t\n\
                   par-0001\tParagraph\t0\t0\t甲乙\n\
                   h-0001\tHeading\t0\t0\t标题\n\
                   par-0002\tParagraph\t0\t0\t丙丁\n";
        unsafe {
            let kernel = matia_open(doc.as_ptr(), doc.len()) as u64;
            assert_ne!(kernel, 0);
            let state = |kernel| {
                serde_json::from_slice::<serde_json::Value>(&query(|p, n| {
                    matia_command_state(kernel, b"edit.cmd00".as_ptr(), 10, p, n)
                }))
                .unwrap()
            };
            let save = || query(|p, n| matia_save(kernel, p, n));
            let original = save();
            let invoke = |id: &[u8]| {
                matia_command_invoke(kernel, id.as_ptr(), id.len(), std::ptr::null(), 0)
            };
            let insert = |text: &str| matia_apply_txn(kernel, text.as_ptr(), text.len());

            assert_eq!(state(kernel)["paragraph_id"], "par-0002");
            assert_eq!(
                state(kernel)["paragraphs"],
                serde_json::json!([
                    {"id":"par-0001","start":0,"end":6,"preview":"甲乙"},
                    {"id":"par-0002","start":7,"end":13,"preview":"丙丁"}
                ])
            );
            assert_eq!(matia_selection_set(kernel, 0, 3), MATIA_OK);
            let selected = state(kernel);
            assert_eq!(selected["selection"], serde_json::json!([0, 3]));
            assert_eq!(selected["undo_depth"], 0);
            assert_eq!(save(), original);
            for (start, end) in [(1, 3), (6, 7), (3, 0), (14, 14)] {
                assert_eq!(matia_selection_set(kernel, start, end), MATIA_ERR_INVALID);
                assert_eq!(matia_last_error(kernel), MT_INVALID);
                assert_eq!(state(kernel), selected);
            }

            assert_eq!(insert("新"), MATIA_OK);
            let first_edit = save();
            assert_eq!(state(kernel)["paragraphs"][1]["preview"], "丙丁");
            assert_eq!(matia_selection_set(kernel, 13, 13), MATIA_OK);
            assert_eq!(state(kernel)["undo_depth"], 1);
            assert_eq!(insert("。"), MATIA_OK);
            let both_edits = save();
            let canonical = MtaArchive::open(&both_edits).unwrap();
            assert_eq!(
                std::str::from_utf8(canonical.canonical().unwrap()).unwrap(),
                doc.replace("甲乙", "新乙").replace("丙丁", "丙丁。")
            );
            assert_eq!(matia_selection_set(kernel, 0, 0), MATIA_OK);
            assert_eq!(invoke(b"edit.cmd00"), MATIA_OK);
            assert_eq!(state(kernel)["paragraph_id"], "par-0002");
            assert_eq!(save(), first_edit);
            assert_eq!(matia_selection_set(kernel, 0, 0), MATIA_OK);
            assert_eq!(state(kernel)["redo_depth"], 1);
            assert_eq!(invoke(b"edit.cmd00"), MATIA_OK);
            assert_eq!(save(), original);
            assert_eq!(invoke(b"edit.cmd01"), MATIA_OK);
            assert_eq!(invoke(b"edit.cmd01"), MATIA_OK);
            assert_eq!(save(), both_edits);

            let reopened = matia_open(both_edits.as_ptr(), both_edits.len()) as u64;
            assert_ne!(reopened, 0);
            assert_eq!(state(reopened)["text"], "丙丁。");
            assert_eq!(matia_selection_set(reopened, 0, 0), MATIA_OK);
            assert_eq!(state(reopened)["text"], "新乙");
            assert_eq!(query(|p, n| matia_save(reopened, p, n)), both_edits);
            assert_eq!(matia_kernel_close(reopened), MATIA_OK);
            assert_eq!(matia_kernel_close(kernel), MATIA_OK);
        }
    }

    #[test]
    fn outline_reads_real_heading_pages_after_relayout_and_reopen() {
        let _serial = serial();
        let body = "正文换行用来验证重新排版。".repeat(240);
        let doc = "format_version\t4\ndoc-0001\tDocument\t-\t0\t\n\
                   h-0001\tHeading\t0\t0\t第 一章 fi\n\
                   par-0001\tParagraph\t0\t0\t第一段\n\
                   h-0002\tHeading\t0\t0\t第 二章\n";
        let font = font_bytes();
        unsafe {
            let h = matia_open_font(doc.as_ptr(), doc.len(), font.as_ptr(), font.len());
            assert!(!h.is_null());
            let kernel = h as u64;
            let outline = |h| {
                let bytes = query(|p, n| matia_outline(h as u64, p, n));
                serde_json::from_slice::<Vec<serde_json::Value>>(&bytes).unwrap()
            };
            let mut len = 0;
            assert_eq!(
                matia_outline(kernel, std::ptr::null_mut(), &mut len),
                MATIA_ERR_INVALID
            );
            assert_eq!(matia_layout(h), MATIA_OK);
            assert_eq!(
                outline(h),
                [
                    serde_json::json!({"title": "1　第 一章 fi", "page": 0}),
                    serde_json::json!({"title": "2　第 二章", "page": 0}),
                ]
            );
            assert_eq!(matia_apply_txn(kernel, body.as_ptr(), body.len()), MATIA_OK);
            assert_eq!(matia_layout(h), MATIA_OK);
            let relaid = outline(h);
            assert_eq!(relaid.len(), 2);
            assert_eq!(
                relaid[0],
                serde_json::json!({"title": "1　第 一章 fi", "page": 0})
            );
            assert_eq!(relaid[1]["title"], "2　第 二章");
            let page = relaid[1]["page"].as_u64().unwrap();
            assert!(page > 0 && page < u64::from(matia_page_count(h)));
            let saved = query(|p, n| matia_save(kernel, p, n));
            assert_eq!(matia_kernel_close(kernel), MATIA_OK);
            let reopened = matia_open_font(saved.as_ptr(), saved.len(), font.as_ptr(), font.len());
            assert!(!reopened.is_null());
            assert_eq!(matia_layout(reopened), MATIA_OK);
            assert_eq!(outline(reopened), relaid);
            assert_eq!(matia_kernel_close(reopened as u64), MATIA_OK);
        }
    }

    #[test]
    fn v3_properties_survive_body_edit_and_reopen() {
        let _serial = serial();
        let doc = v3_book(&serde_json::json!({}));
        unsafe {
            let kernel = matia_open(doc.as_ptr(), doc.len()) as u64;
            assert_ne!(kernel, 0);
            assert_eq!(query(|p, n| matia_save(kernel, p, n)), doc);
            assert_eq!(matia_apply_txn(kernel, b"!".as_ptr(), 1), MATIA_OK);
            let saved = query(|p, n| matia_save(kernel, p, n));
            let reopened = matia_open(saved.as_ptr(), saved.len());
            assert!(!reopened.is_null());
            let archive = MtaArchive::open(&saved).unwrap();
            let manifest: serde_json::Value =
                serde_json::from_slice(archive.manifest().unwrap()).unwrap();
            assert_eq!(
                manifest,
                serde_json::json!({"format_version":4,"title":"Legacy"})
            );
            assert!(archive.content_json().is_none());
            assert_checksums(&saved, false);
            let snapshot = (*reopened)
                .state
                .lock()
                .unwrap()
                .current_document()
                .unwrap();
            let tree = snapshot.tree();
            assert_eq!(tree.format_version, 4);
            assert_eq!(tree.nodes[2].props.heading_level, Some(1));
            assert!(tree.nodes[3].text.contains('!'));
            assert_eq!(tree.nodes[4].props.heading_level, Some(2));
            assert_eq!(tree.nodes[4].props.font_size.unwrap().milli(), 14_000);
            assert_eq!(query(|p, n| matia_save(reopened as u64, p, n)), saved);
            assert_eq!(matia_kernel_close(reopened as u64), MATIA_OK);
            assert_eq!(matia_kernel_close(kernel), MATIA_OK);
        }
    }

    #[test]
    fn v3_unknown_properties_block_lossy_save() {
        let _serial = serial();
        let book = v3_book(&serde_json::json!({"columns":2,"header_odd":"第一章"}));
        unsafe {
            let handle = matia_open(book.as_ptr(), book.len());
            assert!(!handle.is_null());
            let kernel = handle as u64;
            let snapshot = (*handle).state.lock().unwrap().current_document().unwrap();
            let tree = snapshot.tree();
            assert_eq!(tree.nodes[2].props.heading_level, Some(1));
            assert_eq!(tree.nodes[4].props.heading_level, Some(2));
            assert_eq!(tree.nodes[4].props.font_size.unwrap().milli(), 14_000);
            assert_eq!(query(|p, n| matia_save(kernel, p, n)), book);
            assert_eq!(matia_apply_txn(kernel, b"!".as_ptr(), 1), MATIA_OK);
            let mut len = 0;
            assert_eq!(
                matia_save(kernel, std::ptr::null_mut(), &mut len),
                MATIA_ERR_INVALID
            );
            assert_eq!(matia_last_error(kernel), Code::DocMalformed as i32);
            assert_eq!(len, 0);
            assert_eq!(
                matia_command_invoke(kernel, b"edit.cmd00".as_ptr(), 10, std::ptr::null(), 0),
                MATIA_OK
            );
            assert_eq!(query(|p, n| matia_save(kernel, p, n)), book);
            assert_eq!(matia_kernel_close(kernel), MATIA_OK);
        }
    }

    #[test]
    fn demo_body_edit_refreshes_checksums() {
        let _serial = serial();
        let demo = include_bytes!("../../../bench/beta-demo/demo.mta");
        unsafe {
            let kernel = matia_open(demo.as_ptr(), demo.len()) as u64;
            assert_ne!(kernel, 0);
            assert_eq!(matia_apply_txn(kernel, b"!".as_ptr(), 1), MATIA_OK);
            let saved = query(|p, n| matia_save(kernel, p, n));
            assert_checksums(&saved, true);
            let archive = MtaArchive::open(&saved).unwrap();
            for name in [
                "anim/source.json",
                "resources/figs/demo-figure.png",
                "resources/figs/demo-vector.mvec",
            ] {
                let original = container::read_entry(demo, name).unwrap();
                assert_eq!(container::read_entry(&saved, name), Some(original));
            }
            assert!(std::str::from_utf8(archive.canonical().unwrap())
                .unwrap()
                .contains('!'));
            let reopened = matia_open(saved.as_ptr(), saved.len()) as u64;
            assert_ne!(reopened, 0);
            assert_eq!(query(|p, n| matia_save(reopened, p, n)), saved);
            assert_eq!(matia_kernel_close(reopened), MATIA_OK);
            assert_eq!(matia_kernel_close(kernel), MATIA_OK);
        }
    }

    #[test]
    fn pdf_export_uses_the_same_edited_snapshot_as_save() {
        let _serial = serial();
        let root = test_dir("edited-pdf");
        let font = font_bytes();
        let doc = b"format_version\t4\ndoc-0001\tDocument\t-\t0\t\nh-0001\tHeading\t0\t0\tHeading\tfs=18000\n";
        let pdf = root.join("output.pdf");
        let path = pdf.to_str().unwrap();
        unsafe {
            let kernel = matia_kernel_open(doc.as_ptr(), doc.len(), font.as_ptr(), font.len());
            assert_ne!(kernel, 0);
            let export = |kernel| {
                let id = matia_export_pdf(kernel, path.as_ptr(), path.len());
                assert_ne!(id, 0);
                assert_export_event(kernel, id, 0);
                std::fs::read(&pdf).unwrap()
            };
            let before = export(kernel);
            let text = "保存后也能看到的中文";
            assert_eq!(matia_apply_txn(kernel, text.as_ptr(), text.len()), MATIA_OK);
            let edited = export(kernel);
            assert!(edited.starts_with(b"%PDF-"));
            assert_ne!(edited, before);
            let saved = query(|p, n| matia_save(kernel, p, n));
            assert_eq!(matia_kernel_close(kernel), MATIA_OK);
            let source = DocumentSource::open(Arc::from(saved.as_slice())).unwrap();
            let tree = source.tree();
            let original = Tree::from_canonical_bytes(doc).unwrap();
            assert_eq!(&tree.nodes[..2], original.nodes);
            assert_eq!(tree.nodes[2].parent, Some(0));
            assert_eq!(tree.nodes[2].text, text);
            let reopened =
                matia_kernel_open(saved.as_ptr(), saved.len(), font.as_ptr(), font.len());
            assert_ne!(reopened, 0);
            assert_eq!(export(reopened), edited);
            assert_eq!(matia_kernel_close(reopened), MATIA_OK);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn pdf_svg_html_export_from_open_document_and_report_write_errors() {
        let _serial = serial();
        let root = test_dir("export");
        let doc = "format_version\t3\npar-0001\tParagraph\t-\t0\t中\n";
        let font = font_bytes();
        let pdf = root.join("输出.pdf");
        let svg = root.join("输出.svg");
        let html = root.join("输出.html");
        std::fs::write(&pdf, b"replace me").unwrap();
        unsafe {
            let k = matia_kernel_open(doc.as_ptr(), doc.len(), font.as_ptr(), font.len());
            assert_ne!(k, 0);
            assert!(query(|p, n| matia_poll_event(k, p, n)).is_empty());
            type ExportFn = unsafe extern "C" fn(u64, *const u8, usize) -> u64;
            for (i, (path, export)) in [
                (&pdf, matia_export_pdf as ExportFn),
                (&svg, matia_export_svg),
                (&html, matia_export_html),
                (&root, matia_export_svg),
            ]
            .into_iter()
            .enumerate()
            {
                let path = path.to_str().unwrap();
                assert_eq!(export(k, path.as_ptr(), path.len()), i as u64 + 1);
            }
            for task in 1..=3 {
                assert_export_event(k, task, 0);
            }
            assert_export_event(k, 4, Code::ExportWriteFailed as i32);
            assert!(query(|p, n| matia_poll_event(k, p, n)).is_empty());

            assert_eq!(matia_export_pdf(k, b"a\0b".as_ptr(), 3), 0);
            assert_eq!(matia_last_error(k), MT_INVALID);
            assert_eq!(matia_export_svg(k, [0xff].as_ptr(), 1), 0);
            assert_eq!(matia_last_error(k), MT_INVALID);
            assert_eq!(matia_kernel_close(k), MATIA_OK);

            let without_font = matia_open(doc.as_ptr(), doc.len()) as u64;
            let path = pdf.to_str().unwrap();
            assert_eq!(matia_export_pdf(without_font, path.as_ptr(), path.len()), 0);
            assert_eq!(matia_last_error(without_font), MT_NO_FONT);
            assert_eq!(matia_kernel_close(without_font), MATIA_OK);
        }
        assert!(std::fs::read(&pdf).unwrap().starts_with(b"%PDF-"));
        let vector = std::fs::read_to_string(&svg).unwrap();
        assert!(vector.starts_with("<svg ") && vector.contains("<path "));
        let page = std::fs::read_to_string(&html).unwrap();
        assert!(page.starts_with("<!doctype html>") && page.contains("<title>输出</title>"));
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 3);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn test_beta_demo_vectors_reach_abi_frame_and_exports() {
        use matia_kernel::layout::PageItem;

        let _serial = serial();
        let root = test_dir("beta-vector");
        let doc = include_bytes!("../../../bench/beta-demo/demo.mta");
        let font = font_bytes();
        unsafe {
            let k = matia_kernel_open(doc.as_ptr(), doc.len(), font.as_ptr(), font.len());
            assert_ne!(k, 0);
            let h = lookup_handle(k).unwrap();
            assert_eq!(matia_layout(h), MATIA_OK);
            let (mut layout, page) = {
                let st = (*h).state.lock().unwrap();
                let layout = st.layout.as_ref().unwrap();
                assert_eq!(
                    layout
                        .pages
                        .iter()
                        .flat_map(|p| &p.items)
                        .filter(|i| matches!(i, PageItem::Image(_)))
                        .count(),
                    1
                );
                assert_eq!(
                    layout
                        .pages
                        .iter()
                        .flat_map(|p| &p.items)
                        .filter(|i| matches!(i, PageItem::Vector(_)))
                        .count(),
                    1
                );
                let page = layout
                    .pages
                    .iter()
                    .position(|p| p.items.iter().any(|i| matches!(i, PageItem::Vector(_))))
                    .unwrap();
                (layout.clone(), page)
            };
            layout.pages[page]
                .items
                .retain(|i| !matches!(i, PageItem::Vector(_)));
            let (w, height) = (794, 1123);
            let without_vector = Renderer::new(&font)
                .unwrap()
                .rasterize(&layout, page, w, height)
                .unwrap()
                .to_rgba8();
            assert_eq!(matia_set_page(h, page as u32), MATIA_OK);
            let frame = matia_acquire_frame(h, w, height);
            assert!(!frame.is_null());
            let pixels = std::slice::from_raw_parts((*frame).data, (*frame).len as usize);
            let black_pixels_added = pixels
                .chunks_exact(4)
                .zip(without_vector.chunks_exact(4))
                .filter(|(actual, control)| actual[0] == 0 && control[0] == 255)
                .count();
            assert!(
                black_pixels_added > 5000,
                "vector chart added {black_pixels_added} black pixels"
            );
            assert_eq!(matia_release_frame(h, frame), MATIA_OK);

            type ExportFn = unsafe extern "C" fn(u64, *const u8, usize) -> u64;
            for (extension, export, marker) in [
                (
                    "pdf",
                    matia_export_pdf as ExportFn,
                    &b"q 0 g 0 G 0.000 w 1 0 0 1 "[..],
                ),
                ("svg", matia_export_svg, &b"<path class=\"vector\""[..]),
                ("html", matia_export_html, &b"<path class=\"vector\""[..]),
            ] {
                let output = root.join(format!("demo.{extension}"));
                let path = output.to_str().unwrap();
                let task = export(k, path.as_ptr(), path.len());
                assert_ne!(task, 0, "{extension}");
                assert_export_event(k, task, 0);
                let bytes = std::fs::read(output).unwrap();
                assert_eq!(
                    bytes
                        .windows(marker.len())
                        .filter(|window| *window == marker)
                        .count(),
                    1,
                    "{extension}"
                );
            }
            assert_eq!(matia_kernel_close(k), MATIA_OK);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    const ANIMATION_SOURCE: &[u8] = br##"{"format":"matia.anim/1","profile":"beta-1","duration":10,"page_size":{"w":1,"h":1},"scenes":[{"id":"s","page":0,"layers":[{"id":"l","items":[{"id":"a","kind":"vector","rect":{"x":0,"y":0,"w":1,"h":1},"fill":"#112233"}]}]}],"timeline":[{"target":"a","keyframes":[{"t":0,"props":{"x":0}},{"t":10,"props":{"x":100}}]}],"interactions":[]}"##;

    fn animation_doc(src: &[u8]) -> Vec<u8> {
        matia_kernel::container::encode(&[
            ("manifest.json", b"{}"),
            ("content.canonical", b"format_version\t3\n"),
            ("anim/source.json", src),
        ])
        .unwrap()
    }

    #[test]
    fn mdeck_export_publishes_validated_animation_without_a_font() {
        let _serial = serial();
        let root = test_dir("deck");
        let output = root.join("demo.mdeck");
        let path = output.to_str().unwrap();
        unsafe {
            let doc = animation_doc(ANIMATION_SOURCE);
            let k = matia_open(doc.as_ptr(), doc.len()) as u64;
            assert_ne!(k, 0);
            let id = matia_export_mdeck(k, path.as_ptr(), path.len());
            assert_ne!(id, 0);
            assert_export_event(k, id, 0);
            assert_eq!(matia_kernel_close(k), MATIA_OK);

            let doc = animation_doc(b"{}");
            let k = matia_open(doc.as_ptr(), doc.len()) as u64;
            assert_ne!(k, 0);
            let id = matia_export_mdeck(k, path.as_ptr(), path.len());
            assert_ne!(id, 0);
            assert_export_event(k, id, MT_INVALID);
            assert_eq!(matia_kernel_close(k), MATIA_OK);

            let legacy = b"format_version\t3\n";
            let k = matia_open(legacy.as_ptr(), legacy.len()) as u64;
            assert_ne!(k, 0);
            let id = matia_export_mdeck(k, path.as_ptr(), path.len());
            assert_ne!(id, 0);
            assert_export_event(k, id, MT_INVALID);
            assert_eq!(matia_kernel_close(k), MATIA_OK);
        }
        let deck =
            matia_kernel::anim::Timeline::open_mdeck(&std::fs::read(output).unwrap()).unwrap();
        assert_eq!(deck.sample(5)[0].x.milli(), 50);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn beta_demo_deck_plays_and_hides_its_click_target() {
        let _serial = serial();
        let root = test_dir("beta-demo-deck");
        let output = root.join("demo.mdeck");
        let path = output.to_str().unwrap();
        let doc = include_bytes!("../../../bench/beta-demo/demo.mta");
        unsafe {
            let kernel = matia_open(doc.as_ptr(), doc.len()) as u64;
            assert_ne!(kernel, 0);
            let task = matia_export_mdeck(kernel, path.as_ptr(), path.len());
            assert_ne!(task, 0);
            assert_export_event(kernel, task, 0);
            assert_eq!(matia_kernel_close(kernel), MATIA_OK);
        }

        let deck =
            matia_kernel::anim::Timeline::open_mdeck(&std::fs::read(output).unwrap()).unwrap();
        let mut playback = deck.playback();
        let target_opacity = |t, player: &matia_kernel::anim::Playback<'_>| {
            player
                .sample(t)
                .into_iter()
                .find(|sample| sample.target == "J")
                .unwrap()
                .opacity
        };
        assert_eq!(target_opacity(0, &playback), 0);
        assert_eq!(target_opacity(deck.duration(), &playback), 1000);
        assert_eq!(playback.click("J"), 1);
        assert_eq!(target_opacity(deck.duration(), &playback), 0);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn closing_kernel_completes_a_queued_export() {
        let _serial = serial();
        let root = test_dir("export-close");
        let output = root.join("demo.mdeck");
        let doc = animation_doc(ANIMATION_SOURCE);
        unsafe {
            let k = matia_open(doc.as_ptr(), doc.len()) as u64;
            let path = output.to_str().unwrap().to_owned();
            assert_ne!(matia_export_mdeck(k, path.as_ptr(), path.len()), 0);
            drop(path);
            drop(doc);
            assert_eq!(matia_kernel_close(k), MATIA_OK);
        }
        assert!(matia_kernel::anim::Timeline::open_mdeck(&std::fs::read(output).unwrap()).is_ok());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn png_id_metadata_thumbnail_and_mask() {
        let _serial = serial();
        let png = matia_kernel::image::RgbaView::new(1, 1, &[1, 2, 3, 7])
            .unwrap()
            .encode_png()
            .unwrap();
        unsafe {
            let k = matia_open(std::ptr::null(), 0) as u64;
            let id = u64::from_le_bytes(
                query(|p, n| matia_image_decode(k, png.as_ptr(), png.len(), p, n))
                    .try_into()
                    .unwrap(),
            );
            assert_eq!(id, 1, "查询长度不分配 ID");
            let metadata: serde_json::Value =
                serde_json::from_slice(&query(|p, n| matia_image_metadata(k, id, p, n))).unwrap();
            assert_eq!(
                metadata,
                serde_json::json!({"width":1,"height":1,"format":"rgba8"})
            );
            let thumb = matia_kernel::image::decode_png(&query(|p, n| {
                matia_image_thumbnail(k, id, 2, 1, p, n)
            }))
            .unwrap();
            assert_eq!(thumb.pixels(), &[1, 2, 3, 7, 1, 2, 3, 7]);
            assert_eq!(query(|p, n| matia_image_mask(k, id, p, n)), [7]);
            assert_eq!(
                matia_image_decode(k, b"x".as_ptr(), 1, std::ptr::null_mut(), &mut 0),
                MATIA_ERR_INVALID
            );
            assert_eq!(matia_last_error(k), 4001);
            assert_eq!(
                matia_image_metadata(k, 2, std::ptr::null_mut(), &mut 0),
                MATIA_ERR_INVALID
            );
            assert_eq!(matia_last_error(k), 8001);
            assert_eq!(matia_kernel_close(k), MATIA_OK);
        }
    }

    #[test]
    fn document_image_assets_preview_real_demo_png() {
        let _serial = serial();
        let doc = include_bytes!("../../../bench/beta-demo/demo.mta");
        let original = container::read_entry(doc, "resources/figs/demo-figure.png").unwrap();
        let original = matia_kernel::image::decode_png(&original).unwrap();
        unsafe {
            let k = matia_open(doc.as_ptr(), doc.len()) as u64;
            assert_ne!(k, 0);
            let assets: serde_json::Value =
                serde_json::from_slice(&query(|p, n| matia_image_assets(k, p, n))).unwrap();
            assert_eq!(
                assets,
                serde_json::json!([
                    {"id": 1, "name": "figs/demo-figure.png", "diagnostic": null}
                ])
            );
            let thumbnail = query(|p, n| matia_image_preview(k, 1, p, n));
            let preview = matia_kernel::image::decode_png(&thumbnail).unwrap();
            let longest = original.width().max(original.height());
            let bound = longest.min(512);
            let width = (original.width() * bound / longest).max(1);
            let height = (original.height() * bound / longest).max(1);
            assert_eq!((preview.width(), preview.height()), (width, height));
            assert_eq!(
                preview.pixels(),
                original.resize(width, height).unwrap().pixels()
            );
            assert_eq!(matia_kernel_close(k), MATIA_OK);
        }
    }

    #[test]
    fn document_image_asset_diagnostics_distinguish_missing_and_bad_png() {
        let _serial = serial();
        let demo = include_bytes!("../../../bench/beta-demo/demo.mta");
        let entries = container::read_entries(demo).unwrap();
        let mut parts: Vec<(&str, &[u8])> = entries
            .iter()
            .filter(|(name, _)| name != "resources/figs/demo-figure.png")
            .map(|(name, data)| (name.as_str(), data.as_slice()))
            .collect();
        parts.push(("resources/broken.png", b"broken PNG"));
        let doc = container::encode_with_refreshed_checksums(&parts).unwrap();
        unsafe {
            let k = matia_open(doc.as_ptr(), doc.len()) as u64;
            assert_ne!(k, 0);
            let assets: serde_json::Value =
                serde_json::from_slice(&query(|p, n| matia_image_assets(k, p, n))).unwrap();
            assert_eq!(
                assets,
                serde_json::json!([
                    {"id": 1, "name": "broken.png", "diagnostic": null},
                    {"id": null, "name": "figs/demo-figure.png", "diagnostic": "MT-4001 图像：文档引用的素材缺失"}
                ])
            );
            assert_eq!(
                matia_image_preview(k, 1, std::ptr::null_mut(), &mut 0),
                MATIA_ERR_INVALID
            );
            assert_eq!(matia_last_error(k), 4001);
            assert_eq!(
                matia_image_preview(k, 2, std::ptr::null_mut(), &mut 0),
                MATIA_ERR_INVALID
            );
            assert_eq!(matia_last_error(k), MT_INVALID);
            assert_eq!(matia_kernel_close(k), MATIA_OK);
        }
    }

    #[test]
    fn animation_queries_read_document_source_and_interpolate() {
        let _serial = serial();
        let doc = animation_doc(ANIMATION_SOURCE);
        unsafe {
            let k = matia_open(doc.as_ptr(), doc.len()) as u64;
            assert_ne!(k, 0);
            assert_eq!(query(|p, n| matia_anim_timeline(k, p, n)), ANIMATION_SOURCE);
            let sample: serde_json::Value =
                serde_json::from_slice(&query(|p, n| matia_anim_sample(k, 5, p, n))).unwrap();
            assert_eq!(
                sample,
                serde_json::json!([{"target":"a","x":50,"y":0,"opacity":1000}])
            );
            assert_eq!(matia_kernel_close(k), MATIA_OK);
            let k = matia_open(std::ptr::null(), 0) as u64;
            assert_eq!(
                matia_anim_timeline(k, std::ptr::null_mut(), &mut 0),
                MATIA_ERR_INVALID
            );
            assert_eq!(matia_last_error(k), 8001);
            assert_eq!(matia_kernel_close(k), MATIA_OK);
        }
    }

    #[test]
    fn plugin_install_list_and_duplicate_error() {
        let _serial = serial();
        let root = test_dir("plugin");
        let source = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../plugins/com.matia.example.numbering"
        );
        unsafe {
            let h = matia_open(std::ptr::null(), 0);
            (*h).state.lock().unwrap().plugin_store =
                Some(matia_kernel::plugin::PluginStore::new(&root));
            let k = h as u64;
            assert_eq!(query(|p, n| matia_plugin_list(k, p, n)), b"[]");
            assert_eq!(
                matia_plugin_install(k, source.as_ptr(), source.len()),
                MATIA_OK
            );
            let list: serde_json::Value =
                serde_json::from_slice(&query(|p, n| matia_plugin_list(k, p, n))).unwrap();
            assert_eq!(list[0]["id"], "com.matia.example.numbering");
            assert_eq!(
                matia_plugin_install(k, source.as_ptr(), source.len()),
                MATIA_ERR_INVALID
            );
            assert_eq!(matia_last_error(k), 7001);
            assert_eq!(matia_kernel_close(k), MATIA_OK);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[cfg(any(
        target_os = "macos",
        all(target_os = "linux", not(target_env = "ohos")),
        windows
    ))]
    fn bundled_heading_plugin_updates_the_live_demo_atomically() {
        let _serial = serial();
        let demo = include_bytes!("../../../bench/beta-demo/demo.mta");
        let font = font_bytes();
        let id = b"com.matia.example.heading";
        let prefix = b"plugin.com.matia.example.heading.prefix_heading";
        let undo = b"plugin.com.matia.example.heading.undo_prefix_heading";
        let insert = "测试中的正文";
        unsafe {
            let handle = matia_open_font(demo.as_ptr(), demo.len(), font.as_ptr(), font.len());
            assert!(!handle.is_null());
            let kernel = handle as u64;
            let enable =
                |id: &[u8], value| matia_plugin_enable(kernel, id.as_ptr(), id.len(), value);
            let invoke = |command: &[u8]| {
                matia_plugin_command_invoke(
                    kernel,
                    id.as_ptr(),
                    id.len(),
                    command.as_ptr(),
                    command.len(),
                    std::ptr::null(),
                    0,
                )
            };
            let save = || query(|p, n| matia_save(kernel, p, n));
            let frame = || {
                let view = matia_acquire_frame(handle, 320, 452);
                assert!(!view.is_null());
                let bytes = std::slice::from_raw_parts((*view).data, (*view).len as usize).to_vec();
                assert_eq!(matia_release_frame(handle, view), MATIA_OK);
                bytes
            };

            assert_eq!(invoke(prefix), MATIA_ERR_INVALID);
            assert_eq!(matia_last_error(kernel), 7003);
            assert_eq!(enable(b"com.matia.example.numbering", 1), MATIA_ERR_INVALID);
            assert_eq!(matia_last_error(kernel), 7003);
            assert_eq!(enable(id, 2), MATIA_ERR_INVALID);
            assert_eq!(save(), demo);
            assert_eq!(
                matia_apply_txn(kernel, insert.as_ptr(), insert.len()),
                MATIA_OK
            );
            assert_eq!(matia_layout(handle), MATIA_OK);
            let before_frame = frame();
            let before = save();
            assert_eq!(enable(id, 1), MATIA_OK);
            assert_eq!(save(), before);
            assert_eq!(invoke(b"not_a_command"), MATIA_ERR_INVALID);

            let held = matia_acquire_frame(handle, 320, 452);
            assert!(!held.is_null());
            assert_eq!(invoke(prefix), MATIA_ERR_INVALID);
            assert_eq!(matia_last_error(kernel), MT_FRAME_BORROWED);
            assert_eq!(matia_release_frame(handle, held), MATIA_OK);
            assert_eq!(save(), before);

            assert_eq!(invoke(prefix), MATIA_OK, "MT-{}", matia_last_error(kernel));
            assert_eq!(
                matia_page_count(handle),
                0,
                "the old layout must be dropped"
            );
            assert_eq!(matia_layout(handle), MATIA_OK);
            assert_ne!(frame(), before_frame);
            let after = save();
            let before_archive = MtaArchive::open(&before).unwrap();
            let after_archive = MtaArchive::open(&after).unwrap();
            let expected = std::str::from_utf8(before_archive.canonical().unwrap())
                .unwrap()
                .replace(
                    "\tMatia 内测演示：五域走通\t",
                    "\t§ Matia 内测演示：五域走通\t",
                );
            assert!(expected.contains(insert));
            assert_eq!(after_archive.canonical(), Some(expected.as_bytes()));
            assert_eq!(after_archive.manifest(), before_archive.manifest());
            assert_checksums(&before, true);
            assert_checksums(&after, true);
            let attachments = |doc| {
                let mut entries = matia_kernel::mtafile::passthrough_entries(doc).unwrap();
                entries.retain(|(name, _)| name != CHECKSUMS_ENTRY);
                entries
            };
            assert_eq!(attachments(&after), attachments(&before),);
            let reopened = matia_open(after.as_ptr(), after.len()) as u64;
            assert_ne!(reopened, 0);
            assert_eq!(query(|p, n| matia_save(reopened, p, n)), after);
            assert_eq!(matia_kernel_close(reopened), MATIA_OK);

            assert_eq!(invoke(prefix), MATIA_OK);
            assert_ne!(matia_page_count(handle), 0, "a no-op keeps the layout");
            assert_eq!(save(), after);
            assert_eq!(enable(id, 0), MATIA_OK);
            assert_eq!(invoke(prefix), MATIA_ERR_INVALID);
            assert_eq!(save(), after);
            assert_eq!(enable(id, 1), MATIA_OK);
            assert_eq!(invoke(undo), MATIA_OK);
            assert_eq!(save(), before);
            assert_eq!(invoke(undo), MATIA_OK);
            assert_eq!(save(), before);
            let edit_undo = b"edit.cmd00";
            assert_eq!(
                matia_command_invoke(
                    kernel,
                    edit_undo.as_ptr(),
                    edit_undo.len(),
                    std::ptr::null(),
                    0,
                ),
                MATIA_OK
            );
            assert_eq!(save(), demo);
            assert_eq!(matia_kernel_close(kernel), MATIA_OK);
        }
    }

    #[test]
    #[cfg(any(
        target_os = "macos",
        all(target_os = "linux", not(target_env = "ohos")),
        windows
    ))]
    fn heading_task_commits_on_read_and_keeps_later_body_edits() {
        let _serial = serial();
        let demo = include_bytes!("../../../bench/beta-demo/demo.mta");
        let font = font_bytes();
        let id = heading_plugin::ID.as_bytes();
        let body = "异步期间的正文";
        unsafe {
            let handle = matia_open_font(demo.as_ptr(), demo.len(), font.as_ptr(), font.len());
            assert!(!handle.is_null());
            let kernel = handle as u64;
            let submit =
                |command: &[u8]| matia_task_submit(kernel, 1, command.as_ptr(), command.len());
            let enable = |value| matia_plugin_enable(kernel, id.as_ptr(), id.len(), value);
            let save = || query(|p, n| matia_save(kernel, p, n));
            let event = || {
                serde_json::from_slice::<serde_json::Value>(&query(|p, n| {
                    matia_poll_event(kernel, p, n)
                }))
                .unwrap()
            };
            assert_eq!(submit(heading_plugin::PREFIX), 0);
            assert_eq!(matia_last_error(kernel), 7003);
            assert_eq!(enable(1), MATIA_OK);
            assert_eq!(matia_layout(handle), MATIA_OK);
            let prefix = submit(heading_plugin::PREFIX);
            assert_ne!(prefix, 0);
            assert_eq!(submit(heading_plugin::UNDO), 0);
            assert_eq!(enable(0), MATIA_ERR_INVALID);
            assert_eq!(matia_apply_txn(kernel, body.as_ptr(), body.len()), MATIA_OK);
            let before = save();
            let size = wait_for_event(kernel, prefix);
            let mut out = vec![0; size as usize];
            let mut short = size - 1;
            assert_eq!(
                matia_poll_event(kernel, out.as_mut_ptr(), &mut short),
                MATIA_ERR_INVALID
            );
            assert_eq!(short, size);
            let view = matia_acquire_frame(handle, 320, 452);
            assert!(!view.is_null());
            let mut cap = size;
            assert_eq!(
                matia_poll_event(kernel, out.as_mut_ptr(), &mut cap),
                MATIA_ERR_INVALID
            );
            assert_eq!(matia_last_error(kernel), MT_FRAME_BORROWED);
            assert_eq!(save(), before);
            assert_eq!(matia_release_frame(handle, view), MATIA_OK);
            assert_eq!(
                event(),
                serde_json::json!({"task_id":prefix,"error":0,"changed":true})
            );
            assert_eq!(matia_page_count(handle), 0);
            assert_eq!(matia_layout(handle), MATIA_OK);
            let saved = save();
            let archive = MtaArchive::open(&saved).unwrap();
            let canonical = std::str::from_utf8(archive.canonical().unwrap()).unwrap();
            assert!(canonical.contains("§ Matia 内测演示：五域走通"));
            assert!(canonical.contains(body));

            let repeated = submit(heading_plugin::PREFIX);
            assert!(repeated > prefix);
            wait_for_event(kernel, repeated);
            assert_eq!(
                event(),
                serde_json::json!({"task_id":repeated,"error":0,"changed":false})
            );
            assert_ne!(matia_page_count(handle), 0);
            let undo = submit(heading_plugin::UNDO);
            assert!(undo > repeated);
            wait_for_event(kernel, undo);
            assert_eq!(
                event(),
                serde_json::json!({"task_id":undo,"error":0,"changed":true})
            );
            assert_eq!(save(), before);
            assert_eq!(matia_kernel_close(kernel), MATIA_OK);
        }
    }

    #[test]
    #[cfg(any(
        target_os = "macos",
        all(target_os = "linux", not(target_env = "ohos")),
        windows
    ))]
    fn beta_demo_edit_plugin_undo_reopen_and_exports_share_one_snapshot() {
        type ExportFn = unsafe extern "C" fn(u64, *const u8, usize) -> u64;
        let _serial = serial();
        let root = test_dir("beta-demo-snapshot");
        let demo = include_bytes!("../../../bench/beta-demo/demo.mta");
        let font = font_bytes();
        let plugin_id = heading_plugin::ID.as_bytes();
        let body = "同源回归正文";
        let heading = "§ Matia 内测演示：五域走通";

        unsafe {
            let open = |bytes: &[u8]| {
                let handle =
                    matia_open_font(bytes.as_ptr(), bytes.len(), font.as_ptr(), font.len());
                assert!(!handle.is_null());
                handle
            };
            let export = |kernel: u64, name: &str, submit: ExportFn| {
                // The same file stem gives the same title for each export.
                let path = root.join(name);
                let text = path.to_str().unwrap();
                let task = submit(kernel, text.as_ptr(), text.len());
                assert_ne!(task, 0);
                assert_export_event(kernel, task, 0);
                let bytes = std::fs::read(&path).unwrap();
                std::fs::remove_file(path).unwrap();
                bytes
            };
            let layout_exports = |kernel| {
                (
                    export(kernel, "demo.pdf", matia_export_pdf),
                    export(kernel, "demo.html", matia_export_html),
                )
            };
            let handle = open(demo);
            let kernel = handle as u64;
            let save = || query(|p, n| matia_save(kernel, p, n));
            let canonical = || {
                String::from_utf8(container::read_entry(&save(), CANONICAL_ENTRY).unwrap()).unwrap()
            };
            let invoke_plugin = |command: &[u8]| {
                matia_plugin_command_invoke(
                    kernel,
                    plugin_id.as_ptr(),
                    plugin_id.len(),
                    command.as_ptr(),
                    command.len(),
                    std::ptr::null(),
                    0,
                )
            };

            let original = layout_exports(kernel);
            assert_eq!(matia_apply_txn(kernel, body.as_ptr(), body.len()), MATIA_OK);
            assert_eq!(
                matia_plugin_enable(kernel, plugin_id.as_ptr(), plugin_id.len(), 1),
                MATIA_OK
            );
            assert_eq!(invoke_plugin(heading_plugin::PREFIX), MATIA_OK);
            let prefixed = canonical();
            assert!(prefixed.contains(body));
            assert!(prefixed.contains(heading));

            assert_eq!(invoke_plugin(heading_plugin::UNDO), MATIA_OK);
            let after_undo = canonical();
            assert!(after_undo.contains(body));
            assert!(!after_undo.contains(heading));
            let body_only = layout_exports(kernel);
            assert!(
                body_only.0 != original.0,
                "PDF did not pick up the body edit"
            );
            // HTML encodes text as glyph outlines rather than literal text.
            assert!(
                body_only.1 != original.1,
                "HTML did not pick up the body edit"
            );

            assert_eq!(invoke_plugin(heading_plugin::PREFIX), MATIA_OK);
            assert_eq!(matia_layout(handle), MATIA_OK);
            let pages = matia_page_count(handle);
            assert_ne!(pages, 0);
            let current = layout_exports(kernel);
            assert!(
                current.0 != body_only.0,
                "PDF did not pick up the heading edit"
            );
            assert!(
                current.1 != body_only.1,
                "HTML did not pick up the heading edit"
            );
            let mdeck = export(kernel, "demo.mdeck", matia_export_mdeck);
            let timeline = query(|p, n| matia_anim_timeline(kernel, p, n));
            let sample = query(|p, n| matia_anim_sample(kernel, 500, p, n));
            assert_eq!(
                timeline,
                container::read_entry(demo, "anim/source.json").unwrap()
            );

            let saved = save();
            assert_checksums(&saved, true);
            for name in [
                "anim/source.json",
                "resources/figs/demo-figure.png",
                "resources/figs/demo-vector.mvec",
            ] {
                assert_eq!(
                    container::read_entry(&saved, name).unwrap(),
                    container::read_entry(demo, name).unwrap(),
                    "{name}"
                );
            }
            assert_eq!(matia_kernel_close(kernel), MATIA_OK);
            let reopened = open(&saved);
            let reopened_kernel = reopened as u64;
            assert_eq!(matia_layout(reopened), MATIA_OK);
            assert_eq!(matia_page_count(reopened), pages);
            let reopened_exports = layout_exports(reopened_kernel);
            assert!(reopened_exports.0 == current.0, "PDF changed after reopen");
            assert!(reopened_exports.1 == current.1, "HTML changed after reopen");
            let reopened_mdeck = export(reopened_kernel, "demo.mdeck", matia_export_mdeck);
            assert!(reopened_mdeck == mdeck, "mdeck changed after reopen");
            assert_eq!(
                query(|p, n| matia_anim_timeline(reopened_kernel, p, n)),
                timeline
            );
            assert_eq!(
                query(|p, n| matia_anim_sample(reopened_kernel, 500, p, n)),
                sample
            );
            let deck = matia_kernel::anim::Timeline::open_mdeck(&reopened_mdeck).unwrap();
            let mut playback = deck.playback();
            assert_eq!(playback.click("J"), 1);
            assert_eq!(
                playback
                    .sample(deck.duration())
                    .into_iter()
                    .find(|frame| frame.target == "J")
                    .unwrap()
                    .opacity,
                0
            );
            assert_eq!(matia_kernel_close(reopened_kernel), MATIA_OK);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn test_abi_version_and_engine_version() {
        let _serial = serial();
        let mut major = 0u32;
        let mut minor = 0u32;
        let packed = unsafe { matia_abi_version(&mut major, &mut minor) };
        assert_eq!(major, 3);
        assert_eq!(minor, 1);
        assert_eq!(packed, (3u64 << 32) | 1);
        let p = matia_version();
        assert!(!p.is_null());
        let s = unsafe { std::ffi::CStr::from_ptr(p as *const std::ffi::c_char) };
        assert!(s.to_str().map(|v| !v.is_empty()).unwrap_or(false));
    }

    #[test]
    fn test_global_last_error_reports_mt_number() {
        let _serial = serial();
        let bad = b"not a canonical document at all";
        let h = unsafe { matia_open(bad.as_ptr(), bad.len()) };
        assert!(h.is_null());
        assert_eq!(unsafe { matia_last_error(0) }, Code::DocMalformed as i32);
        let doc = b"format_version\t9\n";
        let h = unsafe { matia_open(doc.as_ptr(), doc.len()) };
        assert!(h.is_null());
        assert_eq!(
            unsafe { matia_last_error(0) },
            Code::DocVersionUnsupported as i32
        );
    }

    #[test]
    fn test_open_layout_set_page_and_frame_forwarding() {
        let _serial = serial();
        let font = font_bytes();
        let doc = "format_version\t3\npar-0001\tParagraph\t-\t0\t中\n";
        unsafe {
            let h = matia_open_font(doc.as_ptr(), doc.len(), font.as_ptr(), font.len());
            assert!(!h.is_null(), "带字体的合法文档应打开成功");
            assert_eq!(matia_doc_len(h), doc.len() as u64);
            assert_eq!(matia_layout(h), MATIA_OK);
            assert_eq!(matia_last_error(h as u64), 0);
            let pages = matia_page_count(h);
            assert_ne!(pages, 0, "A4 上的一行中文应至少排出一页");
            assert_eq!(matia_set_page(h, 0), MATIA_OK);
            let mut w = 0u32;
            let mut hpx = 0u32;
            assert_eq!(matia_page_size_px(h, 96, &mut w, &mut hpx), MATIA_OK);
            assert!(w != 0 && hpx != 0);
            assert_eq!((w, hpx), (794, 1123), "A4 纸张在 96 DPI 下的像素尺寸");
            let frame = matia_acquire_frame(h, w, hpx);
            assert!(!frame.is_null());
            assert_eq!((*frame).abi, MATIA_FRAME_ABI);
            assert_eq!((*frame).len, u64::from(w) * u64::from(hpx) * 4);
            assert!(matia_acquire_frame(h, w, hpx).is_null());
            assert_eq!(matia_present(h), MATIA_OK);
            assert_eq!(matia_release_frame(h, frame), MATIA_OK);
            assert_eq!(matia_free(h), MATIA_OK);
        }
    }

    #[test]
    fn test_layout_without_font_is_honest() {
        let _serial = serial();
        let doc = "format_version\t3\npar-0001\tParagraph\t-\t0\t中\n";
        unsafe {
            let h = matia_open(doc.as_ptr(), doc.len());
            assert!(!h.is_null());
            assert_eq!(matia_layout(h), MATIA_ERR_NO_FONT);
            assert_eq!(matia_last_error(h as u64), Code::FontUnreadable as i32);
            assert_eq!(matia_free(h), MATIA_OK);
        }
    }

    #[test]
    fn test_unimplemented_functions_share_error_code() {
        let _serial = serial();
        unsafe {
            // 返回 i32 的函数：统一 -8002 + MT-8002。
            assert_eq!(matia_undo(0), MATIA_ERR_NOT_IMPLEMENTED);
            assert_eq!(matia_last_error(0), MT_NOT_IMPLEMENTED);
            // 返回 u64 的函数：0 + MT-8002，不写任何输出指针。
            assert_eq!(matia_graphics_figure_create(0, 0, std::ptr::null(), 0), 0);
            assert_eq!(matia_last_error(0), MT_NOT_IMPLEMENTED);
            // 导出已接通，未知句柄返回 0 + MT-8001。
            let path = b"/tmp/out.pdf";
            assert_eq!(matia_export_pdf(0, path.as_ptr(), path.len()), 0);
            assert_eq!(matia_last_error(0), MT_INVALID);
            // kernel 句柄路径：错误记到句柄上，也能经 matia_last_error(kernel) 取回。
            let font = font_bytes();
            let kernel = matia_kernel_open(std::ptr::null(), 0, font.as_ptr(), font.len());
            assert_ne!(kernel, 0);
            assert_eq!(matia_redo(kernel), MATIA_ERR_NOT_IMPLEMENTED);
            assert_eq!(matia_last_error(kernel), MT_NOT_IMPLEMENTED);
            assert_eq!(matia_kernel_close(kernel), MATIA_OK);
            assert_eq!(matia_kernel_close(kernel), MATIA_ERR_INVALID);
        }
    }

    #[test]
    fn test_exports_match_single_source_manifest() {
        let manifest = include_str!("../../../abi/v3/functions.txt");
        let source = include_str!("lib.rs");
        let mut entries = 0usize;
        for line in manifest.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let cols: Vec<&str> = line.split('\t').collect();
            assert_eq!(cols.len(), 5, "清单每行必须 5 列：{line}");
            let name = cols[1];
            entries += 1;
            assert!(
                source.contains(&format!("fn {name}(")),
                "清单函数 {name} 未在 matia-abi 中导出"
            );
        }
        assert!((55..=65).contains(&entries), "清单条目数异常：{entries}");
        let export_attr = concat!("#[no_", "mangle]");
        let exported = source.lines().filter(|l| l.trim() == export_attr).count();
        assert_eq!(exported, entries, "导出的 C 符号数量必须与清单一致");
    }
}
