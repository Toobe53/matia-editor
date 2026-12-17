// MIG-1-a：matia-abi v3 的 dart:ffi 薄封装。
//
// 生成的 ABI 绑定负责文档、排版、帧和发布。此处处理内存、文件和异步事件。
import 'dart:convert';
import 'dart:ffi' as ffi;
import 'dart:io';
import 'dart:typed_data';

import 'package:ffi/ffi.dart' as pkg_ffi;

import '../editor/editor_session.dart';
import '../matia_ffi.dart';

/// `FrameView` 的 C 布局镜像（真源：`crates/matia-abi/src/lib.rs::FrameView`）。
///
/// 生成的 `matia_ffi.dart` 里它是 opaque 占位，这里给出字段布局以便读取像素。
final class MatiaFrameView extends ffi.Struct {
  @ffi.Uint32()
  external int abi;

  /// 0 = RGBA8，1 = BGRA8（预乘）
  @ffi.Uint32()
  external int format;

  @ffi.Uint64()
  external int seq;

  @ffi.Uint32()
  external int width;

  @ffi.Uint32()
  external int height;

  @ffi.Uint32()
  external int stride;

  @ffi.Uint64()
  external int len;

  external ffi.Pointer<ffi.Uint8> data;
}

/// 一页的 RGBA8 像素（紧凑排列，stride = width × 4）。
class MatiaPageFrame {
  const MatiaPageFrame({
    required this.width,
    required this.height,
    required this.rgba,
  });

  final int width;
  final int height;
  final Uint8List rgba;
}

/// 壳层看到的文档接口（测试可注入假实现）。
abstract class MatiaDocument {
  int get pageCount;

  /// 渲染第 [page] 页（0 起）。调用方负责在使用完后 `dispose`。
  MatiaPageFrame renderPage(int page, {int dpi = 96});

  void dispose();
}

/// 当前排版中的标题和首次出现的页（0 起）。
class ReaderOutlineEntry {
  const ReaderOutlineEntry({required this.title, required this.page});

  final String title;
  final int page;
}

abstract interface class MatiaOutlinedDocument implements MatiaDocument {
  List<ReaderOutlineEntry> readOutline();
}

class MatiaImageAsset {
  const MatiaImageAsset({required this.name, this.id, this.diagnostic});

  final String name;
  final int? id;
  final String? diagnostic;
}

abstract interface class MatiaImageDocument implements MatiaDocument {
  List<MatiaImageAsset> readImageAssets();

  /// Returns a bounded PNG preview for an ID from [readImageAssets].
  Uint8List readImagePreview(int id);
}

/// Desktop document actions share the same session as the rendered pages.
abstract interface class MatiaDesktopDocument implements MatiaDocument {
  MatiaEditorSession get editor;

  void refreshLayout();

  Future<void> saveCopy(String path);

  Future<void> exportPdf(String path);

  Future<void> exportMdeck(String path);
}

abstract interface class MatiaHeadingPluginDocument
    implements MatiaDesktopDocument {
  void setHeadingPluginEnabled(bool enabled);

  Future<bool> runHeadingPlugin({bool undo = false});
}

/// ABI 调用失败（[code] 是 `matia_last_error` 的 MT 编号，或 ABI 返回的负码）。
class MatiaAbiException implements Exception {
  const MatiaAbiException(this.message, {this.code = 0});

  final String message;
  final int code;

  @override
  String toString() => 'MatiaAbiException($message, code=$code)';
}

/// 找 matia-abi 动态库：先看环境变量 `MATIA_ABI_DYLIB`，再按平台在**当前目录**与
/// **可执行文件目录**向上若干级里找：
///   - Windows：可执行文件同目录的 `matia_abi.dll`（打包产物布局），
///     以及仓库构建目录 `target/{release,debug}/matia_abi.dll`；
///   - macOS：`target/{debug,release}/libmatia_abi.dylib`；
///   - Linux：`target/{debug,release}/libmatia_abi.so`。
String resolveMatiaDylibPath() {
  final fromEnv = Platform.environment['MATIA_ABI_DYLIB'];
  if (fromEnv != null && fromEnv.isNotEmpty) {
    return fromEnv;
  }
  final List<String> rels;
  if (Platform.isWindows) {
    rels = const <String>[
      'matia_abi.dll',
      'target/release/matia_abi.dll',
      'target/debug/matia_abi.dll',
    ];
  } else if (Platform.isMacOS) {
    rels = const <String>[
      'target/debug/libmatia_abi.dylib',
      'target/release/libmatia_abi.dylib',
    ];
  } else {
    rels = const <String>[
      'target/debug/libmatia_abi.so',
      'target/release/libmatia_abi.so',
    ];
  }
  final candidates = <Directory>[
    ..._ancestors(Directory.current),
    ..._ancestors(File(Platform.resolvedExecutable).parent),
  ];
  for (final rel in rels) {
    for (final dir in candidates) {
      final f = File('${dir.path}${Platform.pathSeparator}$rel');
      if (f.existsSync()) {
        return f.path;
      }
    }
  }
  return rels.first;
}

List<Directory> _ancestors(Directory start) {
  final out = <Directory>[];
  var dir = start;
  for (var i = 0; i < 12; i++) {
    out.add(dir);
    final parent = dir.parent;
    if (parent.path == dir.path) {
      break;
    }
    dir = parent;
  }
  return out;
}

/// 经生成的 `MatiaAbiV3` 打开真实 `.mta` 并逐页取帧。
class MatiaNativeDocument
    implements
        MatiaHeadingPluginDocument,
        MatiaOutlinedDocument,
        MatiaImageDocument {
  MatiaNativeDocument._(this._abi, this._handle, this._pageCount) {
    editor = AbiEditorSession.shared(_abi, _handle.address);
  }

  final MatiaAbiV3 _abi;
  final ffi.Pointer<MatiaHandle> _handle;
  @override
  late final MatiaEditorSession editor;
  int _pageCount;
  int _lastPage = -1;
  bool _disposed = false;
  bool _taskRunning = false;

  /// 打开 `.mta` 字节 + 字体字节并完成排版。
  static MatiaNativeDocument open({
    required Uint8List document,
    required Uint8List font,
    String? dylibPath,
  }) {
    final path = dylibPath ?? resolveMatiaDylibPath();
    final ffi.DynamicLibrary lib;
    try {
      lib = ffi.DynamicLibrary.open(path);
    } on ArgumentError catch (e) {
      throw MatiaAbiException('无法加载 ABI 动态库 $path: $e');
    }
    final abi = MatiaAbiV3(lib);

    final docPtr = _copyToNative(document);
    final fontPtr = _copyToNative(font);
    final ffi.Pointer<MatiaHandle> handle;
    try {
      handle = abi.matia_open_font(
        docPtr,
        document.length,
        fontPtr,
        font.length,
      );
    } finally {
      if (docPtr != ffi.nullptr) {
        pkg_ffi.malloc.free(docPtr);
      }
      if (fontPtr != ffi.nullptr) {
        pkg_ffi.malloc.free(fontPtr);
      }
    }
    if (handle == ffi.nullptr) {
      throw MatiaAbiException(
        'matia_open_font 返回空指针',
        code: abi.matia_last_error(0),
      );
    }

    final layoutRc = abi.matia_layout(handle);
    if (layoutRc != 0) {
      final code = abi.matia_last_error(handle.address);
      abi.matia_free(handle);
      throw MatiaAbiException('matia_layout 失败', code: code);
    }
    final pages = abi.matia_page_count(handle);
    if (pages <= 0) {
      abi.matia_free(handle);
      throw const MatiaAbiException('排版后页数为 0');
    }
    return MatiaNativeDocument._(abi, handle, pages);
  }

  static ffi.Pointer<ffi.Uint8> _copyToNative(Uint8List bytes) {
    if (bytes.isEmpty) {
      return ffi.nullptr;
    }
    final ptr = pkg_ffi.malloc.allocate<ffi.Uint8>(bytes.length);
    ptr.asTypedList(bytes.length).setAll(0, bytes);
    return ptr;
  }

  @override
  int get pageCount => _pageCount;

  @override
  List<ReaderOutlineEntry> readOutline() {
    _ensureOpen();
    final bytes = _readOutput(
      (out, size) => _abi.matia_outline(_handle.address, out, size),
      '读取目录失败',
    );
    final entries = jsonDecode(utf8.decode(bytes)) as List;
    return List.unmodifiable(
      entries.map(
        (entry) => ReaderOutlineEntry(
          title: entry['title'] as String,
          page: entry['page'] as int,
        ),
      ),
    );
  }

  @override
  List<MatiaImageAsset> readImageAssets() {
    _ensureOpen();
    final bytes = _readOutput(
      (out, size) => _abi.matia_image_assets(_handle.address, out, size),
      '读取文档素材失败',
    );
    final entries = jsonDecode(utf8.decode(bytes)) as List;
    return List.unmodifiable(
      entries.map(
        (entry) => MatiaImageAsset(
          name: entry['name'] as String,
          id: entry['id'] as int?,
          diagnostic: entry['diagnostic'] as String?,
        ),
      ),
    );
  }

  @override
  Uint8List readImagePreview(int id) {
    _ensureOpen();
    return _readOutput(
      (out, size) => _abi.matia_image_preview(_handle.address, id, out, size),
      '无法读取或解码 PNG',
    );
  }

  @override
  void refreshLayout() {
    _ensureOpen();
    if (_abi.matia_page_count(_handle) > 0 && _lastPage != 0) {
      _check(_abi.matia_set_page(_handle, 0), '定位首页失败');
    }
    _check(_abi.matia_layout(_handle), '更新排版失败');
    _pageCount = _abi.matia_page_count(_handle);
    _lastPage = 0;
  }

  static const _headingPluginId = 'com.matia.example.heading';
  static const _headingTask = 1;

  @override
  void setHeadingPluginEnabled(bool enabled) {
    _ensureOpen();
    final id = utf8.encode(_headingPluginId);
    final ptr = _copyToNative(id);
    try {
      _check(
        _abi.matia_plugin_enable(
          _handle.address,
          ptr,
          id.length,
          enabled ? 1 : 0,
        ),
        enabled ? '授权插件失败' : '停用插件失败',
      );
    } finally {
      pkg_ffi.malloc.free(ptr);
    }
  }

  @override
  Future<bool> runHeadingPlugin({bool undo = false}) async {
    final command = undo ? 'undo_prefix_heading' : 'prefix_heading';
    final event = await _runTask(
      '标题插件',
      'plugin.$_headingPluginId.$command',
      (kernel, ptr, length) =>
          _abi.matia_task_submit(kernel, _headingTask, ptr, length),
    );
    final error = event.error;
    if (error != 0) {
      final message = switch (error) {
        7003 => '请先授权并启用插件',
        7004 => '插件执行超时，可以重试',
        7005 => 'Python 插件运行失败，请检查 Python 安装后重试',
        _ => '标题插件任务失败，可以重试',
      };
      throw MatiaAbiException(message, code: error);
    }
    return event.changed;
  }

  @override
  Future<void> saveCopy(String path) async {
    _ensureOpen();
    final bytes = _readOutput(
      (out, size) => _abi.matia_save(_handle.address, out, size),
      '生成文档副本失败',
    );
    final destination = File(path).absolute;
    final staging = await destination.parent.createTemp('.matia-save-');
    try {
      final file = File.fromUri(staging.uri.resolve('document.mta'));
      await file.writeAsBytes(bytes, flush: true);
      await file.rename(destination.path);
    } finally {
      await staging.delete(recursive: true);
    }
  }

  @override
  Future<void> exportPdf(String path) =>
      _export(path, 'PDF', _abi.matia_export_pdf);

  @override
  Future<void> exportMdeck(String path) => _export(
    path,
    '演示包',
    _abi.matia_export_mdeck,
    invalidContent: '此文档没有可导出的演示时间轴',
  );

  Future<void> _export(
    String path,
    String format,
    int Function(int, ffi.Pointer<ffi.Uint8>, int) submit, {
    String? invalidContent,
  }) async {
    final event = await _runTask(
      '导出 $format',
      File(path).absolute.path,
      submit,
    );
    final error = event.error;
    if (error != 0) {
      final reason = switch (error) {
        4002 => '无法写入所选位置，请检查权限和剩余空间',
        4001 => '文档含有当前无法导出的内容',
        8001 when invalidContent != null => invalidContent,
        _ => '排版或导出失败',
      };
      throw MatiaAbiException(reason, code: error);
    }
  }

  Future<({int error, bool changed})> _runTask(
    String label,
    String argument,
    int Function(int, ffi.Pointer<ffi.Uint8>, int) submit,
  ) async {
    _ensureOpen();
    if (_taskRunning) throw const MatiaAbiException('已有任务正在执行');
    _taskRunning = true;
    try {
      final bytes = utf8.encode(argument);
      final ptr = _copyToNative(bytes);
      final int taskId;
      try {
        taskId = submit(_handle.address, ptr, bytes.length);
      } finally {
        pkg_ffi.malloc.free(ptr);
      }
      if (taskId == 0) {
        _check(-1, '无法开始$label');
      }
      while (true) {
        final output = _readOutput(
          (out, size) => _abi.matia_poll_event(_handle.address, out, size),
          '读取任务结果失败',
        );
        if (output.isEmpty) {
          await Future<void>.delayed(const Duration(milliseconds: 50));
          _ensureOpen();
          continue;
        }
        final event = jsonDecode(utf8.decode(output));
        if (event is! Map ||
            event['task_id'] != taskId ||
            event['error'] is! int) {
          throw MatiaAbiException('无法识别$label结果');
        }
        return (
          error: event['error'] as int,
          changed: event['changed'] == true,
        );
      }
    } finally {
      _taskRunning = false;
    }
  }

  Uint8List _readOutput(
    int Function(ffi.Pointer<ffi.Uint8>, ffi.Pointer<ffi.Uint64>) read,
    String errorMessage,
  ) {
    final size = pkg_ffi.calloc<ffi.Uint64>();
    try {
      _check(read(ffi.nullptr, size), errorMessage);
      if (size.value == 0) return Uint8List(0);
      final ptr = pkg_ffi.malloc<ffi.Uint8>(size.value);
      try {
        _check(read(ptr, size), errorMessage);
        return Uint8List.fromList(ptr.asTypedList(size.value));
      } finally {
        pkg_ffi.malloc.free(ptr);
      }
    } finally {
      pkg_ffi.calloc.free(size);
    }
  }

  void _ensureOpen() {
    if (_disposed) {
      throw const MatiaAbiException('文档已释放');
    }
  }

  void _check(int rc, String message) {
    if (rc != 0) {
      throw MatiaAbiException(
        message,
        code: _abi.matia_last_error(_handle.address),
      );
    }
  }

  @override
  MatiaPageFrame renderPage(int page, {int dpi = 96}) {
    _ensureOpen();
    if (page < 0 || page >= _pageCount) {
      throw MatiaAbiException('页号越界: $page（共 $_pageCount 页）');
    }
    if (page != _lastPage) {
      final rc = _abi.matia_set_page(_handle, page);
      if (rc != 0) {
        throw MatiaAbiException(
          'matia_set_page 失败',
          code: _abi.matia_last_error(_handle.address),
        );
      }
      _lastPage = page;
    }

    final outW = pkg_ffi.malloc.allocate<ffi.Uint32>(4);
    final outH = pkg_ffi.malloc.allocate<ffi.Uint32>(4);
    final int rc;
    try {
      rc = _abi.matia_page_size_px(_handle, dpi, outW, outH);
      if (rc != 0) {
        throw MatiaAbiException(
          'matia_page_size_px 失败',
          code: _abi.matia_last_error(_handle.address),
        );
      }
      final w = outW.value;
      final h = outH.value;
      final viewPtr = _abi.matia_acquire_frame(_handle, w, h);
      if (viewPtr == ffi.nullptr) {
        throw MatiaAbiException(
          'matia_acquire_frame 返回空指针',
          code: _abi.matia_last_error(_handle.address),
        );
      }
      try {
        final view = viewPtr.cast<MatiaFrameView>().ref;
        final len = view.len;
        if (len <= 0 || view.data == ffi.nullptr) {
          throw const MatiaAbiException('FrameView 为空帧');
        }
        final rgba = Uint8List(len);
        rgba.setAll(0, view.data.asTypedList(len));
        if (view.format == 1) {
          // BGRA8 → RGBA8
          for (var i = 0; i + 3 < len; i += 4) {
            final b = rgba[i];
            rgba[i] = rgba[i + 2];
            rgba[i + 2] = b;
          }
        } else if (view.format != 0) {
          throw MatiaAbiException('未知像素格式: ${view.format}');
        }
        return MatiaPageFrame(
          width: view.width,
          height: view.height,
          rgba: rgba,
        );
      } finally {
        _abi.matia_release_frame(_handle, viewPtr);
      }
    } finally {
      pkg_ffi.malloc.free(outW);
      pkg_ffi.malloc.free(outH);
    }
  }

  @override
  void dispose() {
    if (_disposed) {
      return;
    }
    _disposed = true;
    editor.dispose();
    _abi.matia_free(_handle);
  }
}
