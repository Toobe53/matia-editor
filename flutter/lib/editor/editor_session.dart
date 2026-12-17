// MIG-2-b（H-14）：编辑会话——壳层经 ABI 调 presenter 命令与事务。
import 'dart:convert';
import 'dart:ffi' as ffi;

import 'package:ffi/ffi.dart';

import '../ffi/native.dart';
import '../matia_ffi.dart';
import 'editor_state_view.dart';

/// 编辑命令 ID（presenter 注册表里的 230 条中的 8 条已接通命令，H-4）。
class EditorCommands {
  static const String undo = 'edit.cmd00';
  static const String redo = 'edit.cmd01';
  static const String cursorLeft = 'edit.cmd02';
  static const String cursorRight = 'edit.cmd03';
  static const String pageUp = 'edit.cmd04';
  static const String pageDown = 'edit.cmd05';
  static const String selectAll = 'edit.cmd06';
  static const String zoomIn = 'view.cmd00';
}

/// 编辑会话抽象：壳层只调这些方法（真实实现走 ABI，测试可注入 Fake）。
abstract class MatiaEditorSession {
  /// 提交文本事务（中文 IME commit 后调用）。
  Future<void> insertText(String text);

  /// 调用一条已注册命令；成功返回 true。
  Future<bool> invoke(String commandId);

  /// 切换到快照中的段落，在段末放置光标。
  Future<bool> selectParagraph(EditorParagraphView paragraph);

  /// 读取最新编辑态快照。
  Future<EditorStateView> fetchState();

  /// 释放句柄。
  void dispose();
}

/// ABI 实现：`matia_apply_txn`（UTF-8 文本插入）+ `matia_command_invoke` +
/// `matia_command_state`。
class AbiEditorSession implements MatiaEditorSession {
  AbiEditorSession._(this._abi, this._kernel, {required bool ownsKernel})
    : _ownsKernel = ownsKernel;

  /// The document owns the shared kernel and disposes this session before closing it.
  AbiEditorSession.shared(MatiaAbiV3 abi, int kernel)
    : this._(abi, kernel, ownsKernel: false);

  final MatiaAbiV3 _abi;
  final int _kernel;
  final bool _ownsKernel;
  bool _closed = false;

  /// 打开一个 ABI 内核句柄（空文档、无字体）。
  static AbiEditorSession open({String? dylibPath}) {
    final path = dylibPath ?? resolveMatiaDylibPath();
    final ffi.DynamicLibrary dylib;
    try {
      dylib = ffi.DynamicLibrary.open(path);
    } catch (e) {
      throw MatiaAbiException('无法加载 ABI 动态库 $path: $e');
    }
    final abi = MatiaAbiV3(dylib);
    final nullPtr = ffi.Pointer<ffi.Uint8>.fromAddress(0);
    final kernel = abi.matia_kernel_open(nullPtr, 0, nullPtr, 0);
    if (kernel == 0) {
      throw MatiaAbiException(
        'matia_kernel_open 失败',
        code: abi.matia_last_error(0),
      );
    }
    return AbiEditorSession._(abi, kernel, ownsKernel: true);
  }

  @override
  Future<void> insertText(String text) async {
    _ensureOpen();
    final bytes = utf8.encode(text);
    final buf = malloc<ffi.Uint8>(bytes.isEmpty ? 1 : bytes.length);
    try {
      for (var i = 0; i < bytes.length; i++) {
        buf[i] = bytes[i];
      }
      final rc = _abi.matia_apply_txn(_kernel, buf, bytes.length);
      if (rc != 0) {
        throw MatiaAbiException(
          'matia_apply_txn 失败',
          code: _abi.matia_last_error(_kernel),
        );
      }
    } finally {
      malloc.free(buf);
    }
  }

  @override
  Future<bool> invoke(String commandId) async {
    _ensureOpen();
    final id = utf8.encode(commandId);
    final idBuf = malloc<ffi.Uint8>(id.length);
    try {
      for (var i = 0; i < id.length; i++) {
        idBuf[i] = id[i];
      }
      final rc = _abi.matia_command_invoke(
        _kernel,
        idBuf,
        id.length,
        ffi.Pointer<ffi.Uint8>.fromAddress(0),
        0,
      );
      return rc == 0;
    } finally {
      malloc.free(idBuf);
    }
  }

  @override
  Future<bool> selectParagraph(EditorParagraphView paragraph) async {
    _ensureOpen();
    return _abi.matia_selection_set(_kernel, paragraph.end, paragraph.end) == 0;
  }

  @override
  Future<EditorStateView> fetchState() async {
    _ensureOpen();
    const idBytes = 'edit.cmd00';
    final id = utf8.encode(idBytes);
    final idBuf = malloc<ffi.Uint8>(id.length);
    final lenPtr = malloc<ffi.Uint64>();
    try {
      for (var i = 0; i < id.length; i++) {
        idBuf[i] = id[i];
      }
      lenPtr.value = 0;
      var rc = _abi.matia_command_state(
        _kernel,
        idBuf,
        id.length,
        ffi.Pointer<ffi.Uint8>.fromAddress(0),
        lenPtr,
      );
      if (rc != 0) {
        throw MatiaAbiException(
          'matia_command_state 长度查询失败',
          code: _abi.matia_last_error(_kernel),
        );
      }
      final need = lenPtr.value;
      final outBuf = malloc<ffi.Uint8>(need == 0 ? 1 : need);
      try {
        lenPtr.value = need;
        rc = _abi.matia_command_state(
          _kernel,
          idBuf,
          id.length,
          outBuf,
          lenPtr,
        );
        if (rc != 0) {
          throw MatiaAbiException(
            'matia_command_state 读取失败',
            code: _abi.matia_last_error(_kernel),
          );
        }
        final written = lenPtr.value;
        final bytes = List<int>.generate(written, (i) => outBuf[i]);
        return EditorStateView.fromJson(utf8.decode(bytes));
      } finally {
        malloc.free(outBuf);
      }
    } finally {
      malloc.free(idBuf);
      malloc.free(lenPtr);
    }
  }

  void _ensureOpen() {
    if (_closed) {
      throw const MatiaAbiException('编辑会话已释放');
    }
  }

  @override
  void dispose() {
    if (_closed) return;
    _closed = true;
    if (_ownsKernel) _abi.matia_kernel_close(_kernel);
  }
}
