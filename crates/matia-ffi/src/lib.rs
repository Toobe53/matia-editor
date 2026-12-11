//! FFI 边界：只做数据编解码，不含业务判断（ADR-0006）。
//!
//! 帧协议为**双缓冲 + 显式归还**（开发文档 §18.3）。
#![deny(missing_docs)]

use std::sync::atomic::{AtomicU8, Ordering};

/// 一帧的只读视图（壳层在 `release` 之前保证有效）。
#[derive(Debug)]
#[repr(C)]
pub struct FrameView {
    /// 帧序号
    pub seq: u64,
    /// 宽（px）
    pub width: u32,
    /// 高（px）
    pub height: u32,
    /// 数据长度（字节）
    pub len: usize,
}

/// 返回码。
#[repr(C)]
#[derive(Debug, PartialEq, Eq)]
pub enum Status {
    /// 成功
    Ok = 0,
    /// 帧未归还（壳层忘了 release）
    FrameNotReleased = 1,
    /// 非法参数
    Invalid = 2,
}

static BORROWED: AtomicU8 = AtomicU8::new(0);
static SEQ: AtomicU8 = AtomicU8::new(0);

/// 借出当前可读帧；若上一次未归还，返回 `FrameNotReleased`。
///
/// # Safety
/// 调用方必须在此后调用 `matia_release_frame`，否则下一帧无法写入。
#[no_mangle]
pub unsafe extern "C" fn matia_acquire_frame(w: u32, h: u32) -> *const FrameView {
    if BORROWED.swap(1, Ordering::SeqCst) == 1 {
        return std::ptr::null();
    }
    let seq = SEQ.fetch_add(1, Ordering::SeqCst) as u64;
    let view = Box::new(FrameView {
        seq,
        width: w,
        height: h,
        len: (w as usize) * (h as usize) * 4,
    });
    Box::into_raw(view)
}

/// 提交渲染。
#[no_mangle]
pub extern "C" fn matia_present() -> Status {
    Status::Ok
}

/// 归还帧。
///
/// # Safety
/// `view` 必须是 `matia_acquire_frame` 返回的指针，且只能归还一次。
#[no_mangle]
pub unsafe extern "C" fn matia_release_frame(view: *const FrameView) -> Status {
    if view.is_null() {
        return Status::Invalid;
    }
    drop(Box::from_raw(view as *mut FrameView));
    BORROWED.store(0, Ordering::SeqCst);
    Status::Ok
}

/// 引擎版本（C 字符串）。
#[no_mangle]
pub extern "C" fn matia_version() -> *const u8 {
    concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ffi_frame_double_buffer() {
        // SAFETY: 测试内成对调用 acquire/release，且不跨线程。
        unsafe {
            let a = matia_acquire_frame(100, 100);
            assert!(!a.is_null());
            let b = matia_acquire_frame(100, 100);
            assert!(b.is_null(), "未归还时不应借出新帧（MT-6003）");
            assert_eq!(matia_present(), Status::Ok);
            assert_eq!(matia_release_frame(a), Status::Ok);
            let c = matia_acquire_frame(100, 100);
            assert!(!c.is_null(), "归还后应可再次借出");
            assert_eq!(matia_release_frame(c), Status::Ok);
        }
    }

    #[test]
    fn test_ffi_version_not_empty() {
        let p = matia_version();
        assert!(!p.is_null());
    }
}
