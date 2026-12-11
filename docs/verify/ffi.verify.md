# ffi 必须验证清单

- [ ] 未归还帧时不得借出新帧（MT-6003）（test_ffi_frame_double_buffer）
- [ ] 版本号可读取（test_ffi_version_not_empty）
- [ ] 两个 handle 的帧状态互相独立（test_ffi_handles_are_isolated）
- [ ] 用别的 handle 归还帧必须被拒绝（test_ffi_release_wrong_pointer_rejected）
