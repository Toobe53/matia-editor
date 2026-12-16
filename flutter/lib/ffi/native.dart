// MIG-1-a：matia-abi v3 的 dart:ffi 薄封装。
//
// 只做三件事：加载 dylib、调用生成的 `MatiaAbiV3`、把 FrameView 的像素拷贝成
// RGBA8 字节。文档判断/排版/分页/光栅化全部在 Rust ABI 内完成（H5/H6）。
import 'dart:ffi' as ffi;
import 'dart:io';
import 'dart:typed_data';

import 'package:ffi/ffi.dart' as pkg_ffi;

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

/// 经 `MatiaAbiV3`（60 函数生成物）打开真实 `.mta` 并逐页取帧。
class MatiaNativeDocument implements MatiaDocument {
  MatiaNativeDocument._(this._abi, this._handle, this._pageCount);

  final MatiaAbiV3 _abi;
  final ffi.Pointer<MatiaHandle> _handle;
  final int _pageCount;
  int _lastPage = -1;
  bool _disposed = false;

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
  MatiaPageFrame renderPage(int page, {int dpi = 96}) {
    if (_disposed) {
      throw const MatiaAbiException('文档已释放');
    }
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
        return MatiaPageFrame(width: view.width, height: view.height, rgba: rgba);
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
    _abi.matia_free(_handle);
  }
}
