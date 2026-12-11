//! FFI 边界：只做数据编解码，不含业务判断（ADR-0006）。
//!
//! 帧协议为**双缓冲 + 显式归还**（开发文档 §18.3）。
//! 状态**按 handle 隔离**（ADR-0010：多窗口各自一套 presenter）——
//! 不能用全局静态量，否则第二个窗口会被第一个窗口的未归还帧卡死。
#![deny(missing_docs)]

use std::sync::Mutex;

/// 一帧的只读视图（壳层在 `release` 之前保证有效）。
///
/// `repr(C)` 且字段布局固定，供 ArkTS/C 侧直接读取。
#[derive(Debug)]
#[repr(C)]
pub struct FrameView {
    /// 帧序号（每帧递增，u64 不会回绕）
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

struct State {
    borrowed: Option<Box<FrameView>>,
    seq: u64,
}

/// 一个引擎实例（每个窗口一个）。
pub struct MatiaHandle {
    state: Mutex<State>,
}

/// 打开一个引擎实例。
///
/// # Safety
/// `ptr`/`len` 必须描述一块在本调用期间有效的内存（可为空表示空文档）。
#[no_mangle]
pub unsafe extern "C" fn matia_open(_ptr: *const u8, _len: usize) -> *mut MatiaHandle {
    let h = Box::new(MatiaHandle {
        state: Mutex::new(State {
            borrowed: None,
            seq: 0,
        }),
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
    drop(unsafe { Box::from_raw(h) });
    Status::Ok
}

/// 触发一次排版（骨架：M1 接入真实布局）。
///
/// # Safety
/// `h` 必须是有效句柄。
#[no_mangle]
pub unsafe extern "C" fn matia_layout(h: *mut MatiaHandle) -> Status {
    if h.is_null() {
        return Status::Invalid;
    }
    Status::Ok
}

/// 借出当前可读帧；若上一次未归还，返回空指针（对应 MT-6003）。
///
/// # Safety
/// `h` 必须有效；返回的指针在此后必须经 `matia_release_frame` 归还。
#[no_mangle]
pub unsafe extern "C" fn matia_acquire_frame(
    h: *mut MatiaHandle,
    width: u32,
    height: u32,
) -> *const FrameView {
    if h.is_null() {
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
    let frame = Box::new(FrameView {
        seq: st.seq,
        width,
        height,
        len: (width as usize)
            .saturating_mul(height as usize)
            .saturating_mul(4),
    });
    let ptr = &*frame as *const FrameView;
    st.borrowed = Some(frame);
    ptr
}

/// 提交渲染。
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ffi_frame_double_buffer() {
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
        let p = matia_version();
        assert!(!p.is_null());
    }
}
