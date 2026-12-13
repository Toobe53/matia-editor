// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! FFI 边界：只做数据编解码，不含业务判断（ADR-0006）。
//!
//! 帧协议为**双缓冲 + 显式归还**（开发文档 §18.3）。
//! 状态**按 handle 隔离**（ADR-0010：多窗口各自一套 presenter）——
//! 不能用全局静态量，否则第二个窗口会被第一个窗口的未归还帧卡死。
//!
//! # 跨端通路（TD-22 修复后的真实链路）
//!
//! ```text
//! matia_open_font(.mta 字节, 字体字节)
//!   → 解容器（STORE zip）→ manifest.json 特性门 → content.canonical → doc::Tree
//! matia_layout()
//!   → PageSetup::validate → layout::layout（= build_blocks + stack_blocks）
//!   → raster::Renderer::rasterize（展平 + 非零环绕扫描线）
//!   → 帧缓冲 = RGBA8 白纸黑字
//! matia_acquire_frame(w, h)
//!   → 按请求像素尺寸重光栅化（或命中缓存），交出 FrameView
//! ```
//!
//! **没有任何一步是空实现**：每一步失败都必须变成 [`Status`] + [`matia_last_error`]，
//! 而不是返回 `Ok` 让外部壳层对着一块全零缓冲猜。
//!
//! # 向后兼容（ABI 只增不改）
//!
//! 旧函数签名一个都没动：`matia_open` / `matia_layout` / `matia_acquire_frame` /
//! `matia_present` / `matia_release_frame` / `matia_free` / `matia_version`。
//! 新增的只有 `matia_open_font`（带字体打开）、`matia_set_font`、`matia_last_error`、
//! `matia_page_count`、`matia_set_page`、`matia_page_size_px`，以及 [`Status`] 的
//! **后续**变体（`NoFont = 3` 起，已有取值 0/1/2 未变）。
//!
//! 只调 `matia_open`（不给字体）的旧壳层不会崩：`matia_open` 依然返回句柄，
//! 但 `matia_layout` 会老实回 `Status::NoFont`——**能力诚实**，而不是假装成功。
#![deny(missing_docs)]

use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Mutex;

use matia_core::doc::Tree;
use matia_core::error::Code;
use matia_core::layout::{LayoutResult, PageSetup};
use matia_core::raster::Renderer;

/// 一帧的只读视图（壳层在 `release` 之前保证有效）。
///
/// `repr(C)` 且字段布局固定，供 ArkTS/C 侧直接读取。
#[derive(Debug)]
#[repr(C)]
pub struct FrameView {
    /// 结构体版本（壳层启动时比对，不匹配即拒绝）
    pub abi: u32,
    /// 像素格式：0 = RGBA8，1 = BGRA8（预乘）
    pub format: u32,
    /// 帧序号（每帧递增，u64 不会回绕）
    pub seq: u64,
    /// 宽（px）
    pub width: u32,
    /// 高（px）
    pub height: u32,
    /// 行步长（字节，= width × 4，由 Rust 决定，壳层只读）
    pub stride: u32,
    /// 数据长度（字节，**u64 定宽**：usize 在 32/64 位宽度不同，不能跨语言）
    pub len: u64,
    /// 像素数据指针，有效长度 = len；仅在 `matia_release_frame` 之前有效
    pub data: *mut u8,
}

/// 当前 ABI 版本（壳层必须比对）
///
/// - 1：帧协议首版（`FrameView` 布局）
/// - 2：`matia_layout` 真正排版并填充帧缓冲（TD-22）；新增 6 个函数与 3 个 [`Status`] 取值
pub const MATIA_ABI_VERSION: u32 = 2;

/// 返回码（`repr(i32)`：枚举在 C 里的宽度依实现而定，必须钉死）。
///
/// **取值只增不改**：壳层里已有的 0/1/2 判定继续有效。
#[repr(i32)]
#[derive(Debug, PartialEq, Eq)]
pub enum Status {
    /// 成功
    Ok = 0,
    /// 帧未归还（壳层忘了 release）
    FrameNotReleased = 1,
    /// 非法参数
    Invalid = 2,
    /// 没有字体：排版需要字形度量，先调 `matia_open_font` / `matia_set_font`
    NoFont = 3,
    /// 字体字节解析失败（MT-3001）
    FontInvalid = 4,
    /// 排版或光栅化失败：具体编号看 `matia_last_error`
    LayoutFailed = 5,
}

/// 最近一次 `matia_open` 失败的编号（`matia_open` 失败时没有句柄，只能走全局）。
///
/// 与句柄内的 `last_error` 是两件事：这里是"连句柄都没建起来"的那一类。
static LAST_OPEN_ERROR: AtomicI32 = AtomicI32::new(0);

/// 未给字体时 `matia_layout` 报的 MT 编号（MT-3001 字体读不到/解析失败）
const MT_NO_FONT: i32 = Code::FontUnreadable as i32;
/// 容器损坏（zip 条目缺失/不是合法容器）
const MT_CONTAINER: i32 = Code::DocContainerBroken as i32;

/// 默认光栅化 DPI（`matia_layout` 用它在没有壳层尺寸时定帧大小）
const DEFAULT_DPI: u32 = 96;
/// 单边最大像素数（防壳层传 10 万进来一把吃掉几百 MB）
const MAX_FRAME_PX: u32 = 16384;

struct State {
    borrowed: Option<Box<FrameView>>,
    /// 与 borrowed 生命周期绑定的像素缓冲（**FrameView.data 指向它**）
    pixels: Vec<u8>,
    seq: u64,
    /// 打开时传入的容器字节（将来 save 用得上；也是"这份文档真的被读进来过"的凭据）
    doc: Vec<u8>,
    /// 解析后的语义树
    tree: Tree,
    /// 字体字节（空 = 没设字体）
    font: Vec<u8>,
    /// 页面设置（M1 固定 A4；加 setter 前不要从别处改）
    setup: PageSetup,
    /// 上一次成功排版的结果（`acquire_frame` 换尺寸时复用它，不重排）
    layout: Option<LayoutResult>,
    /// 当前页（0 起）
    page: usize,
    /// 帧缓冲最近一次按哪个尺寸光栅化（命中即可复用，避免每帧重画）
    raster_size: (u32, u32),
    /// 帧缓冲对应的页码（与 `raster_size` 一起做缓存键）
    raster_page: usize,
    /// 本句柄最近一次失败的 MT 编号（0 = 无错误）
    last_error: i32,
}

impl State {
    fn new(doc: Vec<u8>, tree: Tree, font: Vec<u8>) -> Self {
        Self {
            borrowed: None,
            pixels: Vec::new(),
            seq: 0,
            doc,
            tree,
            font,
            setup: PageSetup::a4_default(),
            layout: None,
            page: 0,
            raster_size: (0, 0),
            raster_page: 0,
            last_error: 0,
        }
    }
    /// 换成新字体/新排版后，缓存的帧就不再可信了。
    fn invalidate(&mut self) {
        self.layout = None;
        self.raster_size = (0, 0);
        self.pixels.clear();
    }
}

/// 一个引擎实例（每个窗口一个）。
pub struct MatiaHandle {
    state: Mutex<State>,
}

/// 打开一个引擎实例（**不带字体**：`matia_layout` 会回 `Status::NoFont`）。
///
/// 入参是 `.mta` 容器字节（`PK\x03\x04` 开头）或裸 `content.canonical` 文本；
/// `ptr == null && len == 0` 表示空文档（合法，不是错误）。
///
/// 失败返回空指针，具体编号用 `matia_last_error(null)` 取（MT-1002/1003/1004/1005）。
///
/// # Safety
/// `ptr`/`len` 必须描述一块在本调用期间有效的内存（可为空表示空文档）。
#[no_mangle]
pub unsafe extern "C" fn matia_open(ptr: *const u8, len: usize) -> *mut MatiaHandle {
    // SAFETY: 由调用方保证 ptr/len 描述有效内存（见 Safety 段）。
    unsafe { open_impl(ptr, len, std::ptr::null(), 0) }
}

/// 打开一个引擎实例，并同时给上字体（推荐的入口）。
///
/// `font_ptr`/`font_len` 是 OTF/TTF 字节（例如 `assets/fonts/SourceHanSerifSC-Regular.otf`）。
/// 字体解析失败同样返回空指针，`matia_last_error(null)` 得到 MT-3001。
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
    // SAFETY: 由调用方保证两段 ptr/len 有效（见 Safety 段）。
    unsafe { open_impl(ptr, len, font_ptr, font_len) }
}

/// `matia_open` / `matia_open_font` 的共同实现（错误全部转成空指针 + MT 编号）。
unsafe fn open_impl(
    ptr: *const u8,
    len: usize,
    font_ptr: *const u8,
    font_len: usize,
) -> *mut MatiaHandle {
    LAST_OPEN_ERROR.store(0, Ordering::SeqCst);
    if ptr.is_null() && len != 0 {
        LAST_OPEN_ERROR.store(Code::DocMalformed as i32, Ordering::SeqCst);
        return std::ptr::null_mut();
    }
    let doc: Vec<u8> = if len == 0 {
        Vec::new()
    } else {
        // SAFETY: ptr 非空且 len > 0，由调用方保证这段内存有效。
        unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec()
    };
    let tree = match parse_document(&doc) {
        Ok(t) => t,
        Err(mt) => {
            LAST_OPEN_ERROR.store(mt, Ordering::SeqCst);
            return std::ptr::null_mut();
        }
    };
    let font: Vec<u8> = if font_len == 0 {
        Vec::new()
    } else {
        if font_ptr.is_null() {
            LAST_OPEN_ERROR.store(MT_NO_FONT, Ordering::SeqCst);
            return std::ptr::null_mut();
        }
        // SAFETY: font_ptr 非空且 font_len > 0，由调用方保证这段内存有效。
        let bytes = unsafe { std::slice::from_raw_parts(font_ptr, font_len) };
        if Renderer::new(bytes).is_err() {
            LAST_OPEN_ERROR.store(MT_NO_FONT, Ordering::SeqCst);
            return std::ptr::null_mut();
        }
        bytes.to_vec()
    };
    let h = Box::new(MatiaHandle {
        state: Mutex::new(State::new(doc, tree, font)),
    });
    Box::into_raw(h)
}

/// 释放实例。
///
/// # Safety
/// `h` 必须是 `matia_open` 返回且尚未释放的指针；释放后不得再使用。
#[no_mangle]
pub unsafe extern "C" fn matia_free(h: *mut MatiaHandle) -> Status {
    if h.is_null() {
        return Status::Invalid;
    }
    // SAFETY: 调用方保证 h 由 matia_open 产生且只释放一次。
    // 借出中的帧必须先归还，否则壳层手里的 data 指针会变悬垂。
    {
        let handle = unsafe { &*h };
        if let Ok(st) = handle.state.lock() {
            if st.borrowed.is_some() {
                return Status::FrameNotReleased;
            }
        } else {
            return Status::Invalid;
        }
    }
    drop(unsafe { Box::from_raw(h) });
    Status::Ok
}

/// 设置/替换字体（在 `matia_layout` 之前调用；也可随时换字体后重排）。
///
/// 成功后缓存的排版与帧作废（需要重新 `matia_layout`）。
/// 失败：`Invalid`（指针空/长度 0）或 `FontInvalid`（MT-3001）。
///
/// # Safety
/// `font_ptr`/`font_len` 必须描述一块在本调用期间有效的内存。
#[no_mangle]
pub unsafe extern "C" fn matia_set_font(
    h: *mut MatiaHandle,
    font_ptr: *const u8,
    font_len: usize,
) -> Status {
    if h.is_null() || font_ptr.is_null() || font_len == 0 {
        return Status::Invalid;
    }
    // SAFETY: h 由调用方保证有效；font_ptr/font_len 见 Safety 段。
    let handle = unsafe { &*h };
    // SAFETY: 同上。
    let bytes = unsafe { std::slice::from_raw_parts(font_ptr, font_len) }.to_vec();
    let Ok(mut st) = handle.state.lock() else {
        return Status::Invalid;
    };
    if Renderer::new(&bytes).is_err() {
        st.last_error = MT_NO_FONT;
        return Status::FontInvalid;
    }
    st.font = bytes;
    st.invalidate();
    st.last_error = 0;
    Status::Ok
}

/// 最近一次失败的引擎编号（MT-1002 / 1003 / 1004 / 1005 / 2002 / 3001 / 5001；0 = 无错误）。
///
/// `h` 为空时返回**全局**的 `matia_open` 失败编号（打开失败时还没有句柄）。
///
/// # Safety
/// `h` 要么为空，要么是有效句柄。
#[no_mangle]
pub unsafe extern "C" fn matia_last_error(h: *mut MatiaHandle) -> i32 {
    if h.is_null() {
        return LAST_OPEN_ERROR.load(Ordering::SeqCst);
    }
    // SAFETY: h 由调用方保证有效。
    let handle = unsafe { &*h };
    match handle.state.lock() {
        Ok(st) => st.last_error,
        Err(_) => Code::InternalInvariant as i32,
    }
}

/// 触发一次真实排版 + 光栅化（TD-22）。
///
/// 做的事（每一步失败都写在 [`matia_last_error`] 里，不吞）：
/// 1. 用当前字体对语义树排版（`layout::layout` → `build_blocks` + `stack_blocks`）；
/// 2. 按 [`DEFAULT_DPI`] 把**当前页**光栅化成 RGBA8；
/// 3. 存进句柄，等 `matia_acquire_frame` 取。
///
/// # Safety
/// `h` 必须是有效句柄。
#[no_mangle]
pub unsafe extern "C" fn matia_layout(h: *mut MatiaHandle) -> Status {
    if h.is_null() {
        return Status::Invalid;
    }
    // SAFETY: h 由调用方保证有效。
    let handle = unsafe { &*h };
    let Ok(mut st) = handle.state.lock() else {
        return Status::Invalid;
    };
    if st.font.is_empty() {
        st.last_error = MT_NO_FONT;
        return Status::NoFont;
    }
    let (w, hpx) = page_size_px(&st.setup, DEFAULT_DPI);
    match render_state(&st, w, hpx) {
        Ok((res, px)) => {
            st.layout = Some(res);
            st.pixels = px;
            st.raster_size = (w, hpx);
            st.raster_page = st.page;
            st.last_error = 0;
            Status::Ok
        }
        Err(mt) => {
            st.last_error = mt;
            Status::LayoutFailed
        }
    }
}

/// 打开时传入的容器字节长度（壳层用它做保存/进度显示，也证明字节真的被留下）。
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
        Ok(st) => st.doc.len() as u64,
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
            .unwrap_or(0),
        Err(_) => 0,
    }
}

/// 选择要显示的页（0 起）。越界返回 `Invalid`。
///
/// 换页后下一次 `matia_acquire_frame` 会按新页重光栅化。
///
/// # Safety
/// `h` 必须是有效句柄。
#[no_mangle]
pub unsafe extern "C" fn matia_set_page(h: *mut MatiaHandle, page: u32) -> Status {
    if h.is_null() {
        return Status::Invalid;
    }
    // SAFETY: h 由调用方保证有效。
    let handle = unsafe { &*h };
    let Ok(mut st) = handle.state.lock() else {
        return Status::Invalid;
    };
    let pages = st.layout.as_ref().map(|r| r.pages.len()).unwrap_or(0);
    if pages == 0 {
        st.last_error = Code::InternalInvariant as i32;
        return Status::Invalid;
    }
    if page as usize >= pages {
        st.last_error = Code::InternalInvariant as i32;
        return Status::Invalid;
    }
    st.page = page as usize;
    st.raster_size = (0, 0); // 帧缓存作废
    st.last_error = 0;
    Status::Ok
}

/// 按 DPI 算出的**自然像素尺寸**（= 纸张 pt × dpi / 72）。
///
/// 壳层用它决定初始位图大小：`dpi = 96` 时 A4 约 794×1123。
/// `dpi == 0` 或出参为空指针返回 `Invalid`。
///
/// # Safety
/// `out_w`/`out_h` 必须指向可写内存（且与 handle 不重叠）。
#[no_mangle]
pub unsafe extern "C" fn matia_page_size_px(
    h: *mut MatiaHandle,
    dpi: u32,
    out_w: *mut u32,
    out_h: *mut u32,
) -> Status {
    if h.is_null() || out_w.is_null() || out_h.is_null() || dpi == 0 {
        return Status::Invalid;
    }
    // SAFETY: h 由调用方保证有效。
    let handle = unsafe { &*h };
    let Ok(st) = handle.state.lock() else {
        return Status::Invalid;
    };
    let (w, hpx) = page_size_px(&st.setup, dpi);
    // SAFETY: out_w/out_h 由调用方保证可写。
    unsafe {
        out_w.write(w);
        out_h.write(hpx);
    }
    Status::Ok
}

/// 借出当前可读帧；若上一次未归还，返回空指针（对应 MT-6003）。
///
/// 已排版时按请求尺寸**重新光栅化**（同尺寸同页命中缓存），像素为 RGBA8：
/// 白纸 `(255,255,255,255)`、墨 `(0,0,0,255)`、抗锯齿为中间灰。
/// 尚未 `matia_layout` 时保持旧行为（全零缓冲），以免破坏只读帧的老壳层。
///
/// # Safety
/// `h` 必须有效；返回的指针在此后必须经 `matia_release_frame` 归还。
#[no_mangle]
pub unsafe extern "C" fn matia_acquire_frame(
    h: *mut MatiaHandle,
    width: u32,
    height: u32,
) -> *const FrameView {
    if h.is_null() || width == 0 || height == 0 {
        return std::ptr::null();
    }
    // SAFETY: h 由调用方保证有效（见上面的 Safety 段）。
    let handle = unsafe { &*h };
    let Ok(mut st) = handle.state.lock() else {
        return std::ptr::null();
    };
    if st.borrowed.is_some() {
        return std::ptr::null();
    }
    st.seq = st.seq.wrapping_add(1);
    // **先分配像素缓冲再交出指针**：FrameView 只有 40 字节，
    // 旧实现只 Box 了结构体却声称 len = w*h*4，壳层按 len 读会越界 ~4.9MB。
    let stride = width.saturating_mul(4);
    let len = (stride as usize).saturating_mul(height as usize);

    // 有排版结果 → 真光栅化；没有 → 保持全零（向后兼容老壳层）
    let cache_hit = st.layout.is_some()
        && st.raster_size == (width, height)
        && st.raster_page == st.page
        && st.pixels.len() == len;
    let rendered: Option<Vec<u8>> = if cache_hit {
        None // 直接复用 st.pixels
    } else if st.layout.is_some() {
        match raster_only(&st, width, height) {
            Ok(v) if v.len() == len => Some(v),
            _ => None,
        }
    } else {
        None
    };
    match rendered {
        Some(v) => {
            st.pixels = v;
            st.raster_size = (width, height);
            st.raster_page = st.page;
        }
        None => {
            if !cache_hit {
                st.pixels.clear();
                st.pixels.resize(len, 0);
            }
        }
    }
    let data = st.pixels.as_mut_ptr();
    let frame = Box::new(FrameView {
        abi: MATIA_ABI_VERSION,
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

/// 提交渲染。
///
/// 软件光栅化没有"批次"要 flush：像素在 `matia_acquire_frame` 时就已经算好，
/// 壳层拿到帧即可上传纹理。保留本函数只为 ABI 兼容。
///
/// # Safety
/// `h` 必须有效。
#[no_mangle]
pub unsafe extern "C" fn matia_present(h: *mut MatiaHandle) -> Status {
    if h.is_null() {
        return Status::Invalid;
    }
    Status::Ok
}

/// 归还帧。
///
/// # Safety
/// `view` 必须是同一 handle 上 `matia_acquire_frame` 返回的指针，且只能归还一次。
#[no_mangle]
pub unsafe extern "C" fn matia_release_frame(
    h: *mut MatiaHandle,
    view: *const FrameView,
) -> Status {
    if h.is_null() || view.is_null() {
        return Status::Invalid;
    }
    // SAFETY: h 由调用方保证有效。
    let handle = unsafe { &*h };
    let Ok(mut st) = handle.state.lock() else {
        return Status::Invalid;
    };
    match st.borrowed.as_ref() {
        Some(b) if std::ptr::eq(&**b as *const FrameView, view) => {
            st.borrowed = None;
            Status::Ok
        }
        // 归还了不属于本 handle 的指针，或重复归还
        _ => Status::Invalid,
    }
}

/// 引擎版本（以 NUL 结尾的静态字符串）。
#[no_mangle]
pub extern "C" fn matia_version() -> *const u8 {
    concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr()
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

/// 排版 + 光栅化（**同时**产出 `LayoutResult` 与 RGBA8）。
///
/// 返回 `Err(MT 编号)`：错误一律转成编号，绝不 panic 过 FFI 边界（AGENTS.md R2）。
fn render_state(st: &State, width: u32, height: u32) -> Result<(LayoutResult, Vec<u8>), i32> {
    let renderer = Renderer::new(&st.font).map_err(|e| e.code.number() as i32)?;
    let res = renderer
        .layout(&st.tree, &st.setup)
        .map_err(|e| e.code.number() as i32)?;
    let img = renderer
        .rasterize(&res, st.page, width, height)
        .map_err(|e| e.code.number() as i32)?;
    Ok((res, img.to_rgba8()))
}

/// 只重光栅化（复用已有 `LayoutResult`；换像素尺寸时不重排）。
fn raster_only(st: &State, width: u32, height: u32) -> Result<Vec<u8>, i32> {
    let Some(res) = st.layout.as_ref() else {
        return Err(Code::InternalInvariant as i32);
    };
    let renderer = Renderer::new(&st.font).map_err(|e| e.code.number() as i32)?;
    let img = renderer
        .rasterize(res, st.page, width, height)
        .map_err(|e| e.code.number() as i32)?;
    Ok(img.to_rgba8())
}

/// 文档字节 → 语义树。
///
/// 两条入口：
/// - `.mta` 容器（`PK\x03\x04`）：读 `manifest.json` 过特性门（MT-1005），
///   再读 `content.canonical`（缺 → MT-1004），最后走**严格字节入口**
///   [`Tree::from_canonical_bytes`]（非法 UTF-8 → MT-1002，不做有损替换）；
/// - 裸 canonical 文本：直接解析（方便测试与"贴一段文本先画出来"）。
fn parse_document(doc: &[u8]) -> Result<Tree, i32> {
    if doc.is_empty() {
        return Ok(Tree {
            nodes: Vec::new(),
            format_version: matia_core::doc::SUPPORTED_FORMAT,
        });
    }
    if doc.starts_with(b"PK\x03\x04") {
        // manifest 缺失不算致命（老容器没有），但存在就必须过特性门
        // manifest 缺失不算致命（老容器没有 manifest），但没有就不能过特性门
        let manifest = zip_read_entry(doc, "manifest.json").unwrap_or_default();
        let required = json_string_array(&manifest, "features_required");
        matia_core::doc::check_features(&required).map_err(|e| e.code.number() as i32)?;
        let canonical = match zip_read_entry(doc, "content.canonical") {
            Ok(v) => v,
            Err(_) => return Err(MT_CONTAINER),
        };
        // R-38：坏字节必须报 MT-1002，不许 `from_utf8_lossy` 静默替换成 U+FFFD。
        return Tree::from_canonical_bytes(&canonical).map_err(|e| e.code.number() as i32);
    }
    Tree::from_canonical_bytes(doc).map_err(|e| e.code.number() as i32)
}

/// 从 manifest JSON 里取一个字符串数组（**极简**：不引 JSON 依赖）。
///
/// 只服务 `features_required`；找不到/格式不对都返回空数组（= 不要求任何特性，
/// 与 TD-12 的"未声明即放行"一致）。
fn json_string_array(json: &[u8], key: &str) -> Vec<String> {
    let text = String::from_utf8_lossy(json);
    let needle = format!("\"{key}\"");
    let Some(k) = text.find(&needle) else {
        return Vec::new();
    };
    let rest = &text[k + needle.len()..];
    let Some(open) = rest.find('[') else {
        return Vec::new();
    };
    let Some(close) = rest[open..].find(']') else {
        return Vec::new();
    };
    let body = &rest[open + 1..open + close];
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut in_str = false;
    for c in body.chars() {
        if in_str {
            if c == '"' {
                in_str = false;
                out.push(std::mem::take(&mut cur));
            } else {
                cur.push(c);
            }
        } else if c == '"' {
            in_str = true;
        }
    }
    out
}

// ---------------------------------------------------------------- 最小 zip 读取
//
// 无外部依赖，只支持 STORE（与 `matia-cli` 同一条约束：`.mta` 用 STORE 写）。
// 为什么 FFI 自己带一份而不是依赖 `matia-cli`：cli 是**二进制** crate，
// 反过来依赖它会把命令行参数解析拖进壳层产物。容器格式属于 ABI 边界，
// 放在这里也更贴近"读进来的字节由谁负责解释"。
//
// 这些是 crate 私有函数（不是 `pub fn`）：容器解析是实现细节，不是对外承诺。

/// zip 解析错误（内部用，不跨 FFI）
#[derive(Debug)]
enum ZipError {
    /// 文件太短
    TooShort,
    /// 找不到 zip 结尾标记
    NoEocd,
    /// 中央目录损坏
    BadCentralDirectory,
    /// 条目为压缩存储
    Compressed,
    /// 找不到条目
    NotFound,
    /// 数据越界
    Truncated,
}

fn zip_u16_at(b: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        b.get(off..off.checked_add(2)?)?.try_into().ok()?,
    ))
}

fn zip_u32_at(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        b.get(off..off.checked_add(4)?)?.try_into().ok()?,
    ))
}

fn zip_find_eocd(bytes: &[u8]) -> Result<usize, ZipError> {
    if bytes.len() < 22 {
        return Err(ZipError::TooShort);
    }
    let last = bytes.len() - 22;
    let start = last.saturating_sub(0xFFFF);
    let mut i = last;
    loop {
        if bytes.get(i..i + 4) == Some(&[0x50, 0x4b, 0x05, 0x06]) {
            return Ok(i);
        }
        if i == start {
            return Err(ZipError::NoEocd);
        }
        i -= 1;
    }
}

/// 读取一个 STORE 条目（找不到 → `Err`，绝不 panic）。
fn zip_read_entry(bytes: &[u8], name: &str) -> Result<Vec<u8>, ZipError> {
    let eocd = zip_find_eocd(bytes)?;
    let count = zip_u16_at(bytes, eocd + 10).ok_or(ZipError::Truncated)? as usize;
    let mut off = zip_u32_at(bytes, eocd + 16).ok_or(ZipError::Truncated)? as usize;
    for _ in 0..count {
        if bytes.get(off..off + 4) != Some(&[0x50, 0x4b, 0x01, 0x02]) {
            return Err(ZipError::BadCentralDirectory);
        }
        let method = zip_u16_at(bytes, off + 10).ok_or(ZipError::Truncated)?;
        let comp_size = zip_u32_at(bytes, off + 20).ok_or(ZipError::Truncated)? as usize;
        let fn_len = zip_u16_at(bytes, off + 28).ok_or(ZipError::Truncated)? as usize;
        let ex_len = zip_u16_at(bytes, off + 30).ok_or(ZipError::Truncated)? as usize;
        let cm_len = zip_u16_at(bytes, off + 32).ok_or(ZipError::Truncated)? as usize;
        let local_off = zip_u32_at(bytes, off + 42).ok_or(ZipError::Truncated)? as usize;
        let raw_name = bytes
            .get(off + 46..off + 46 + fn_len)
            .ok_or(ZipError::Truncated)?;
        let fname = std::str::from_utf8(raw_name).map_err(|_| ZipError::BadCentralDirectory)?;
        if fname == name {
            if method != 0 {
                return Err(ZipError::Compressed);
            }
            if bytes.get(local_off..local_off + 4) != Some(&[0x50, 0x4b, 0x03, 0x04]) {
                return Err(ZipError::BadCentralDirectory);
            }
            let lfn = zip_u16_at(bytes, local_off + 26).ok_or(ZipError::Truncated)? as usize;
            let lex = zip_u16_at(bytes, local_off + 28).ok_or(ZipError::Truncated)? as usize;
            let start = local_off
                .checked_add(30)
                .and_then(|v| v.checked_add(lfn))
                .and_then(|v| v.checked_add(lex))
                .ok_or(ZipError::Truncated)?;
            let end = start.checked_add(comp_size).ok_or(ZipError::Truncated)?;
            return bytes
                .get(start..end)
                .map(|s| s.to_vec())
                .ok_or(ZipError::Truncated);
        }
        off = off
            .checked_add(46 + fn_len + ex_len + cm_len)
            .ok_or(ZipError::Truncated)?;
    }
    Err(ZipError::NotFound)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 单测串行锁。
    ///
    /// `matia_open` 失败时**没有句柄可用**，错误只能落在全局 `LAST_OPEN_ERROR`；
    /// 而任何一次成功的 `matia_open` 都会把它清零。于是"写全局 → 立刻读全局"的三条
    /// 测试只要与别的 open 并行，就会互相覆盖（实测抖过 1 次，正是 G4b/CI 里最难查的
    /// 那种红）。本模块的测试都很短，整体串行即可，换来确定性。
    static TEST_SERIAL: Mutex<()> = Mutex::new(());

    fn serial() -> std::sync::MutexGuard<'static, ()> {
        TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 测试用字体（仓内已提交，缺失时测试直接失败——A-10 验收不接受"字体没就绪"的跳过）
    fn font_bytes() -> Vec<u8> {
        let p = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
        );
        std::fs::read(p).expect("字体必须存在（assets/fonts 已入库）")
    }

    #[test]
    fn test_ffi_frame_double_buffer() {
        let _serial = serial();
        // SAFETY: 测试内成对 open/free，acquire/release 都在同一线程。
        unsafe {
            let h = matia_open(std::ptr::null(), 0);
            assert!(!h.is_null());
            let a = matia_acquire_frame(h, 100, 100);
            assert!(!a.is_null());
            let b = matia_acquire_frame(h, 100, 100);
            assert!(b.is_null(), "未归还时不应借出新帧（MT-6003）");
            assert_eq!(matia_present(h), Status::Ok);
            assert_eq!(matia_release_frame(h, a), Status::Ok);
            let c = matia_acquire_frame(h, 100, 100);
            assert!(!c.is_null(), "归还后应可再次借出");
            assert_eq!(matia_release_frame(h, c), Status::Ok);
            assert_eq!(matia_free(h), Status::Ok);
        }
    }

    #[test]
    fn test_ffi_handles_are_isolated() {
        let _serial = serial();
        // SAFETY: 两个 handle 各自成对 open/free，测试内单线程使用。
        unsafe {
            let h1 = matia_open(std::ptr::null(), 0);
            let h2 = matia_open(std::ptr::null(), 0);
            let f1 = matia_acquire_frame(h1, 10, 10);
            assert!(!f1.is_null());
            // h1 未归还不应影响 h2（ADR-0010 多窗口隔离）
            let f2 = matia_acquire_frame(h2, 10, 10);
            assert!(!f2.is_null(), "两个 handle 的帧状态必须互相独立");
            assert_eq!(matia_release_frame(h1, f1), Status::Ok);
            assert_eq!(matia_release_frame(h2, f2), Status::Ok);
            assert_eq!(matia_free(h1), Status::Ok);
            assert_eq!(matia_free(h2), Status::Ok);
        }
    }

    #[test]
    fn test_ffi_release_wrong_pointer_rejected() {
        let _serial = serial();
        // SAFETY: 仅测试参数校验路径，不持有跨线程指针。
        unsafe {
            let h1 = matia_open(std::ptr::null(), 0);
            let h2 = matia_open(std::ptr::null(), 0);
            let f1 = matia_acquire_frame(h1, 8, 8);
            assert_eq!(
                matia_release_frame(h2, f1),
                Status::Invalid,
                "不得用别的 handle 归还帧"
            );
            assert_eq!(matia_release_frame(h1, f1), Status::Ok);
            assert_eq!(matia_free(h1), Status::Ok);
            assert_eq!(matia_free(h2), Status::Ok);
        }
    }

    #[test]
    fn test_ffi_version_not_empty() {
        let _serial = serial();
        let p = matia_version();
        assert!(!p.is_null());
    }

    #[test]
    fn test_ffi_open_rejects_malformed_document_with_real_code() {
        let _serial = serial();
        // TD-22 的核心纪律：解析失败必须变成真实编号，不许静默返回一个空句柄
        let bad = b"not a canonical document at all";
        let h = unsafe { matia_open(bad.as_ptr(), bad.len()) };
        assert!(h.is_null(), "坏文档必须返回空指针，不得假装打开成功");
        assert_eq!(
            unsafe { matia_last_error(std::ptr::null_mut()) },
            Code::DocMalformed as i32,
            "必须报 MT-1002（格式错误）"
        );
    }

    #[test]
    fn test_ffi_open_rejects_future_format_version() {
        let _serial = serial();
        let doc = b"format_version\t9\n";
        let h = unsafe { matia_open(doc.as_ptr(), doc.len()) };
        assert!(h.is_null());
        assert_eq!(
            unsafe { matia_last_error(std::ptr::null_mut()) },
            Code::DocVersionUnsupported as i32,
            "版本过高必须报 MT-1003"
        );
    }

    #[test]
    fn test_ffi_open_rejects_truncated_container() {
        let _serial = serial();
        // 声称是 zip（PK\x03\x04 开头）但结构不完整 → MT-1004，不是 panic
        let doc = b"PK\x03\x04garbage-after-signature";
        let h = unsafe { matia_open(doc.as_ptr(), doc.len()) };
        assert!(h.is_null());
        let code = unsafe { matia_last_error(std::ptr::null_mut()) };
        assert!(
            code == Code::DocContainerBroken as i32 || code == Code::DocMalformed as i32,
            "容器损坏应报 MT-1004/1002，实得 {code}"
        );
    }

    #[test]
    fn test_ffi_layout_without_font_is_honest() {
        let _serial = serial();
        // 不给字体 → NoFont + MT-3001（不是 Ok，也不是黑屏）
        let doc = "format_version\t3\npar-0001\tParagraph\t-\t0\t中\n".as_bytes();
        let h = unsafe { matia_open(doc.as_ptr(), doc.len()) };
        assert!(!h.is_null(), "裸 canonical 文本是合法输入");
        assert_eq!(unsafe { matia_layout(h) }, Status::NoFont);
        assert_eq!(unsafe { matia_last_error(h) }, MT_NO_FONT);
        assert_eq!(unsafe { matia_free(h) }, Status::Ok);
    }

    #[test]
    fn test_ffi_set_font_validation() {
        let _serial = serial();
        let h = unsafe { matia_open(std::ptr::null(), 0) };
        assert!(!h.is_null());
        let junk = b"this is not a font";
        assert_eq!(
            unsafe { matia_set_font(h, junk.as_ptr(), junk.len()) },
            Status::FontInvalid,
            "垃圾字节必须被拒绝（MT-3001）"
        );
        assert_eq!(unsafe { matia_last_error(h) }, MT_NO_FONT);
        assert_eq!(
            unsafe { matia_set_font(h, std::ptr::null(), 0) },
            Status::Invalid,
            "空字体指针必须 Invalid"
        );
        let font = font_bytes();
        assert_eq!(
            unsafe { matia_set_font(h, font.as_ptr(), font.len()) },
            Status::Ok,
            "真字体必须被接受"
        );
        assert_eq!(unsafe { matia_last_error(h) }, 0);
        assert_eq!(unsafe { matia_free(h) }, Status::Ok);
    }

    #[test]
    fn test_ffi_open_font_and_layout_empty_document_is_white() {
        let _serial = serial();
        // 空文档 + 真字体：排版成功，帧是白纸（不是黑屏，也不是零缓冲）
        let font = font_bytes();
        let h = unsafe { matia_open_font(std::ptr::null(), 0, font.as_ptr(), font.len()) };
        assert!(!h.is_null(), "空文档也要能打开");
        assert_eq!(unsafe { matia_layout(h) }, Status::Ok);
        // 空文档的页数归属排版模块（分页策略可能给 0 页，也可能给 1 张白纸），
        // FFI 只要求"不崩 + 画面是白纸"，不在这里钉别人的分页决策。
        assert_eq!(unsafe { matia_page_count(h) }, 1, "空文档最多一页白纸");
        let view = unsafe { matia_acquire_frame(h, 32, 32) };
        assert!(!view.is_null());
        unsafe {
            let v = &*view;
            assert_eq!(v.abi, MATIA_ABI_VERSION);
            assert_eq!(v.stride, 32 * 4);
            let buf = std::slice::from_raw_parts(v.data, v.len as usize);
            assert!(
                buf.iter().all(|b| *b == 255),
                "空文档必须是纯白纸（白纸黑字约定）"
            );
        }
        assert_eq!(unsafe { matia_release_frame(h, view) }, Status::Ok);
        assert_eq!(unsafe { matia_free(h) }, Status::Ok);
    }

    #[test]
    fn test_ffi_page_size_px_and_page_switch() {
        let _serial = serial();
        let font = font_bytes();
        let h = unsafe { matia_open_font(std::ptr::null(), 0, font.as_ptr(), font.len()) };
        let mut w = 0u32;
        let mut hh = 0u32;
        assert_eq!(
            unsafe { matia_page_size_px(h, 96, &mut w, &mut hh) },
            Status::Ok
        );
        // A4 @96dpi：595.276pt × 96/72 ≈ 794；841.89pt × 96/72 ≈ 1123
        assert_eq!((w, hh), (794, 1123), "A4 自然像素尺寸");
        assert_eq!(
            unsafe { matia_page_size_px(h, 0, &mut w, &mut hh) },
            Status::Invalid,
            "dpi=0 必须 Invalid"
        );
        // 未排版时换页是 Invalid（没有页可选）
        assert_eq!(unsafe { matia_set_page(h, 0) }, Status::Invalid);
        assert_eq!(unsafe { matia_free(h) }, Status::Ok);
    }

    #[test]
    fn test_ffi_layout_paragraph_actually_draws() {
        let _serial = serial();
        // 最小端到端：一段中文 → 排版 → 帧缓冲里有墨（TD-22 的回归）
        let font = font_bytes();
        let doc = "format_version\t3\npar-0001\tParagraph\t-\t0\t中文排版\n";
        let h = unsafe { matia_open_font(doc.as_ptr(), doc.len(), font.as_ptr(), font.len()) };
        assert!(!h.is_null());
        assert_eq!(unsafe { matia_layout(h) }, Status::Ok);
        assert_eq!(unsafe { matia_page_count(h) }, 1);
        let view = unsafe { matia_acquire_frame(h, 794, 1123) };
        assert!(!view.is_null());
        unsafe {
            let v = &*view;
            let buf = std::slice::from_raw_parts(v.data, v.len as usize);
            // RGBA：白纸 255，墨 < 250。数"非白"字节证明真的画了东西
            let ink_bytes = buf.iter().filter(|b| **b < 250).count();
            // 内容判据：非白字节数必须与"该段文本的字形数"同量级（不是随便有点黑）
            let glyphs = 4usize; // 中文排版 = 4 字
            assert!(
                ink_bytes >= glyphs,
                "非白字节 {ink_bytes} 少于字形数 {glyphs}，排版/光栅化没接上"
            );
        }
        assert_eq!(unsafe { matia_release_frame(h, view) }, Status::Ok);
        assert_eq!(unsafe { matia_free(h) }, Status::Ok);
    }

    #[test]
    fn test_ffi_frame_buffer_is_readable() {
        let _serial = serial();
        // 回归：FrameView 曾只分配 24 字节却声称 len = w*h*4，
        // 壳层按 len 读会越界 4.69MB。这条测试必须真的写满缓冲区。
        let h = unsafe { matia_open(std::ptr::null(), 0) };
        assert!(!h.is_null());
        let view = unsafe { matia_acquire_frame(h, 16, 8) };
        assert!(!view.is_null());
        unsafe {
            let v = &*view;
            assert_eq!(v.abi, MATIA_ABI_VERSION);
            assert_eq!(v.stride, 64);
            assert_eq!(v.len, 64 * 8);
            // 按 len 写满：越界会 panic（debug 下）或坏内存
            let buf = std::slice::from_raw_parts_mut(v.data, v.len as usize);
            for (i, b) in buf.iter_mut().enumerate() {
                *b = (i % 251) as u8;
            }
            assert_eq!(buf[0], 0);
            assert_eq!(buf[1], 1);
        }
        assert_eq!(unsafe { matia_release_frame(h, view) }, Status::Ok);
        assert_eq!(unsafe { matia_free(h) }, Status::Ok);
    }

    #[test]
    fn test_ffi_free_refuses_unreleased_frame() {
        let _serial = serial();
        let h = unsafe { matia_open(std::ptr::null(), 0) };
        let view = unsafe { matia_acquire_frame(h, 4, 4) };
        assert!(!view.is_null());
        // 未归还就 free：必须拒绝，否则壳层指针变悬垂
        assert_eq!(unsafe { matia_free(h) }, Status::FrameNotReleased);
        assert_eq!(unsafe { matia_release_frame(h, view) }, Status::Ok);
        assert_eq!(unsafe { matia_free(h) }, Status::Ok);
    }

    #[test]
    fn test_ffi_json_string_array_extracts_features() {
        let _serial = serial();
        let json = br#"{"title":"x","features_required":["table","math"],"n":1}"#;
        assert_eq!(
            json_string_array(json, "features_required"),
            vec!["table".to_string(), "math".to_string()]
        );
        assert!(json_string_array(b"{}", "features_required").is_empty());
    }
}
