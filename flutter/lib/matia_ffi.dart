// GENERATED FILE — DO NOT EDIT.
// Source: abi/v3/functions.txt (matia ABI v3 frozen manifest, 62 functions).
// Regenerate: python3 tools/gen-abi.py --emit-dart <path>
// ignore_for_file: non_constant_identifier_names, camel_case_types

import 'dart:ffi' as ffi;

// Opaque C 对象占位：FrameView 的字段布局单独冻结，这里只生成桩。
final class MatiaHandle extends ffi.Opaque {}

final class FrameView extends ffi.Opaque {}

class MatiaAbiV3 {
  MatiaAbiV3(this.lib);

  final ffi.DynamicLibrary lib;

  // ---- 生命周期 ----

  /// `生命周期` · sync
  late final _matia_kernel_open = lib.lookupFunction<ffi.Uint64 Function(ffi.Pointer<ffi.Uint8> doc, ffi.UintPtr doc_len, ffi.Pointer<ffi.Uint8> font, ffi.UintPtr font_len), int Function(ffi.Pointer<ffi.Uint8> doc, int doc_len, ffi.Pointer<ffi.Uint8> font, int font_len)>('matia_kernel_open');
  int matia_kernel_open(ffi.Pointer<ffi.Uint8> doc, int doc_len, ffi.Pointer<ffi.Uint8> font, int font_len) => _matia_kernel_open(doc, doc_len, font, font_len);

  /// `生命周期` · sync
  late final _matia_kernel_close = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel), int Function(int kernel)>('matia_kernel_close');
  int matia_kernel_close(int kernel) => _matia_kernel_close(kernel);

  /// `生命周期` · sync
  late final _matia_abi_version = lib.lookupFunction<ffi.Uint64 Function(ffi.Pointer<ffi.Uint32> major, ffi.Pointer<ffi.Uint32> minor), int Function(ffi.Pointer<ffi.Uint32> major, ffi.Pointer<ffi.Uint32> minor)>('matia_abi_version');
  int matia_abi_version(ffi.Pointer<ffi.Uint32> major, ffi.Pointer<ffi.Uint32> minor) => _matia_abi_version(major, minor);

  /// `生命周期` · sync
  late final _matia_last_error = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel), int Function(int kernel)>('matia_last_error');
  int matia_last_error(int kernel) => _matia_last_error(kernel);

  /// `生命周期` · sync
  late final _matia_free = lib.lookupFunction<ffi.Int32 Function(ffi.Pointer<MatiaHandle> h), int Function(ffi.Pointer<MatiaHandle> h)>('matia_free');
  int matia_free(ffi.Pointer<MatiaHandle> h) => _matia_free(h);

  /// `生命周期` · sync
  late final _matia_version = lib.lookupFunction<ffi.Pointer<ffi.Uint8> Function(), ffi.Pointer<ffi.Uint8> Function()>('matia_version');
  ffi.Pointer<ffi.Uint8> matia_version() => _matia_version();

  // ---- 文档 ----

  /// `文档` · sync
  late final _matia_open = lib.lookupFunction<ffi.Pointer<MatiaHandle> Function(ffi.Pointer<ffi.Uint8> ptr, ffi.UintPtr len), ffi.Pointer<MatiaHandle> Function(ffi.Pointer<ffi.Uint8> ptr, int len)>('matia_open');
  ffi.Pointer<MatiaHandle> matia_open(ffi.Pointer<ffi.Uint8> ptr, int len) => _matia_open(ptr, len);

  /// `文档` · sync
  late final _matia_open_font = lib.lookupFunction<ffi.Pointer<MatiaHandle> Function(ffi.Pointer<ffi.Uint8> ptr, ffi.UintPtr len, ffi.Pointer<ffi.Uint8> font_ptr, ffi.UintPtr font_len), ffi.Pointer<MatiaHandle> Function(ffi.Pointer<ffi.Uint8> ptr, int len, ffi.Pointer<ffi.Uint8> font_ptr, int font_len)>('matia_open_font');
  ffi.Pointer<MatiaHandle> matia_open_font(ffi.Pointer<ffi.Uint8> ptr, int len, ffi.Pointer<ffi.Uint8> font_ptr, int font_len) => _matia_open_font(ptr, len, font_ptr, font_len);

  /// `文档` · sync
  late final _matia_save = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len), int Function(int kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len)>('matia_save');
  int matia_save(int kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len) => _matia_save(kernel, out_ptr, out_len);

  /// `文档` · sync
  late final _matia_doc_len = lib.lookupFunction<ffi.Uint64 Function(ffi.Pointer<MatiaHandle> h), int Function(ffi.Pointer<MatiaHandle> h)>('matia_doc_len');
  int matia_doc_len(ffi.Pointer<MatiaHandle> h) => _matia_doc_len(h);

  /// `文档` · sync
  late final _matia_page_count = lib.lookupFunction<ffi.Uint32 Function(ffi.Pointer<MatiaHandle> h), int Function(ffi.Pointer<MatiaHandle> h)>('matia_page_count');
  int matia_page_count(ffi.Pointer<MatiaHandle> h) => _matia_page_count(h);

  /// `文档` · sync
  late final _matia_apply_txn = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Pointer<ffi.Uint8> txn, ffi.UintPtr txn_len), int Function(int kernel, ffi.Pointer<ffi.Uint8> txn, int txn_len)>('matia_apply_txn');
  int matia_apply_txn(int kernel, ffi.Pointer<ffi.Uint8> txn, int txn_len) => _matia_apply_txn(kernel, txn, txn_len);

  /// `文档` · sync
  late final _matia_undo = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel), int Function(int kernel)>('matia_undo');
  int matia_undo(int kernel) => _matia_undo(kernel);

  /// `文档` · sync
  late final _matia_redo = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel), int Function(int kernel)>('matia_redo');
  int matia_redo(int kernel) => _matia_redo(kernel);

  /// `文档` · sync
  late final _matia_selection_set = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Uint64 start, ffi.Uint64 end), int Function(int kernel, int start, int end)>('matia_selection_set');
  int matia_selection_set(int kernel, int start, int end) => _matia_selection_set(kernel, start, end);

  // ---- 排版/页面 ----

  /// `排版/页面` · sync
  late final _matia_layout = lib.lookupFunction<ffi.Int32 Function(ffi.Pointer<MatiaHandle> h), int Function(ffi.Pointer<MatiaHandle> h)>('matia_layout');
  int matia_layout(ffi.Pointer<MatiaHandle> h) => _matia_layout(h);

  /// `排版/页面` · sync
  late final _matia_set_font = lib.lookupFunction<ffi.Int32 Function(ffi.Pointer<MatiaHandle> h, ffi.Pointer<ffi.Uint8> font_ptr, ffi.UintPtr font_len), int Function(ffi.Pointer<MatiaHandle> h, ffi.Pointer<ffi.Uint8> font_ptr, int font_len)>('matia_set_font');
  int matia_set_font(ffi.Pointer<MatiaHandle> h, ffi.Pointer<ffi.Uint8> font_ptr, int font_len) => _matia_set_font(h, font_ptr, font_len);

  /// `排版/页面` · sync
  late final _matia_set_page = lib.lookupFunction<ffi.Int32 Function(ffi.Pointer<MatiaHandle> h, ffi.Uint32 page), int Function(ffi.Pointer<MatiaHandle> h, int page)>('matia_set_page');
  int matia_set_page(ffi.Pointer<MatiaHandle> h, int page) => _matia_set_page(h, page);

  /// `排版/页面` · sync
  late final _matia_page_size_px = lib.lookupFunction<ffi.Int32 Function(ffi.Pointer<MatiaHandle> h, ffi.Uint32 dpi, ffi.Pointer<ffi.Uint32> out_w, ffi.Pointer<ffi.Uint32> out_h), int Function(ffi.Pointer<MatiaHandle> h, int dpi, ffi.Pointer<ffi.Uint32> out_w, ffi.Pointer<ffi.Uint32> out_h)>('matia_page_size_px');
  int matia_page_size_px(ffi.Pointer<MatiaHandle> h, int dpi, ffi.Pointer<ffi.Uint32> out_w, ffi.Pointer<ffi.Uint32> out_h) => _matia_page_size_px(h, dpi, out_w, out_h);

  /// `排版/页面` · sync
  late final _matia_page_geom = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Uint32 page, ffi.Pointer<ffi.Uint32> out_x, ffi.Pointer<ffi.Uint32> out_y, ffi.Pointer<ffi.Uint32> out_w, ffi.Pointer<ffi.Uint32> out_h), int Function(int kernel, int page, ffi.Pointer<ffi.Uint32> out_x, ffi.Pointer<ffi.Uint32> out_y, ffi.Pointer<ffi.Uint32> out_w, ffi.Pointer<ffi.Uint32> out_h)>('matia_page_geom');
  int matia_page_geom(int kernel, int page, ffi.Pointer<ffi.Uint32> out_x, ffi.Pointer<ffi.Uint32> out_y, ffi.Pointer<ffi.Uint32> out_w, ffi.Pointer<ffi.Uint32> out_h) => _matia_page_geom(kernel, page, out_x, out_y, out_w, out_h);

  /// `排版/页面` · sync
  late final _matia_outline = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len), int Function(int kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len)>('matia_outline');
  int matia_outline(int kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len) => _matia_outline(kernel, out_ptr, out_len);

  // ---- 帧/纹理 ----

  /// `帧/纹理` · sync
  late final _matia_acquire_frame = lib.lookupFunction<ffi.Pointer<FrameView> Function(ffi.Pointer<MatiaHandle> h, ffi.Uint32 width, ffi.Uint32 height), ffi.Pointer<FrameView> Function(ffi.Pointer<MatiaHandle> h, int width, int height)>('matia_acquire_frame');
  ffi.Pointer<FrameView> matia_acquire_frame(ffi.Pointer<MatiaHandle> h, int width, int height) => _matia_acquire_frame(h, width, height);

  /// `帧/纹理` · sync
  late final _matia_present = lib.lookupFunction<ffi.Int32 Function(ffi.Pointer<MatiaHandle> h), int Function(ffi.Pointer<MatiaHandle> h)>('matia_present');
  int matia_present(ffi.Pointer<MatiaHandle> h) => _matia_present(h);

  /// `帧/纹理` · sync
  late final _matia_release_frame = lib.lookupFunction<ffi.Int32 Function(ffi.Pointer<MatiaHandle> h, ffi.Pointer<FrameView> view), int Function(ffi.Pointer<MatiaHandle> h, ffi.Pointer<FrameView> view)>('matia_release_frame');
  int matia_release_frame(ffi.Pointer<MatiaHandle> h, ffi.Pointer<FrameView> view) => _matia_release_frame(h, view);

  /// `帧/纹理` · sync
  late final _matia_set_zoom = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Uint32 zoom_milli), int Function(int kernel, int zoom_milli)>('matia_set_zoom');
  int matia_set_zoom(int kernel, int zoom_milli) => _matia_set_zoom(kernel, zoom_milli);

  /// `帧/纹理` · sync
  late final _matia_request_page = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Uint32 page), int Function(int kernel, int page)>('matia_request_page');
  int matia_request_page(int kernel, int page) => _matia_request_page(kernel, page);

  // ---- 命令 ----

  /// `命令` · sync
  late final _matia_command_list = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len), int Function(int kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len)>('matia_command_list');
  int matia_command_list(int kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len) => _matia_command_list(kernel, out_ptr, out_len);

  /// `命令` · sync
  late final _matia_command_invoke = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Pointer<ffi.Uint8> id, ffi.UintPtr id_len, ffi.Pointer<ffi.Uint8> args, ffi.UintPtr args_len), int Function(int kernel, ffi.Pointer<ffi.Uint8> id, int id_len, ffi.Pointer<ffi.Uint8> args, int args_len)>('matia_command_invoke');
  int matia_command_invoke(int kernel, ffi.Pointer<ffi.Uint8> id, int id_len, ffi.Pointer<ffi.Uint8> args, int args_len) => _matia_command_invoke(kernel, id, id_len, args, args_len);

  /// `命令` · sync
  late final _matia_command_state = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Pointer<ffi.Uint8> id, ffi.UintPtr id_len, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len), int Function(int kernel, ffi.Pointer<ffi.Uint8> id, int id_len, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len)>('matia_command_state');
  int matia_command_state(int kernel, ffi.Pointer<ffi.Uint8> id, int id_len, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len) => _matia_command_state(kernel, id, id_len, out_ptr, out_len);

  /// `命令` · sync
  late final _matia_keymap = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len), int Function(int kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len)>('matia_keymap');
  int matia_keymap(int kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len) => _matia_keymap(kernel, out_ptr, out_len);

  // ---- 查询/事件 ----

  /// `查询/事件` · sync
  late final _matia_poll_event = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len), int Function(int kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len)>('matia_poll_event');
  int matia_poll_event(int kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len) => _matia_poll_event(kernel, out_ptr, out_len);

  /// `查询/事件` · sync
  late final _matia_subscribe = lib.lookupFunction<ffi.Uint64 Function(ffi.Uint64 kernel, ffi.Uint32 mask), int Function(int kernel, int mask)>('matia_subscribe');
  int matia_subscribe(int kernel, int mask) => _matia_subscribe(kernel, mask);

  /// `查询/事件` · sync
  late final _matia_diagnostics = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len), int Function(int kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len)>('matia_diagnostics');
  int matia_diagnostics(int kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len) => _matia_diagnostics(kernel, out_ptr, out_len);

  /// `查询/事件` · async：返回 u64 任务句柄，结果经 matia_poll_event 轮询
  late final _matia_task_submit = lib.lookupFunction<ffi.Uint64 Function(ffi.Uint64 kernel, ffi.Uint32 kind, ffi.Pointer<ffi.Uint8> args, ffi.UintPtr args_len), int Function(int kernel, int kind, ffi.Pointer<ffi.Uint8> args, int args_len)>('matia_task_submit');
  int matia_task_submit(int kernel, int kind, ffi.Pointer<ffi.Uint8> args, int args_len) => _matia_task_submit(kernel, kind, args, args_len);

  // ---- 导出 ----

  /// `导出` · async：返回 u64 任务句柄，结果经 matia_poll_event 轮询
  late final _matia_export_pdf = lib.lookupFunction<ffi.Uint64 Function(ffi.Uint64 kernel, ffi.Pointer<ffi.Uint8> out_path, ffi.UintPtr out_path_len), int Function(int kernel, ffi.Pointer<ffi.Uint8> out_path, int out_path_len)>('matia_export_pdf');
  int matia_export_pdf(int kernel, ffi.Pointer<ffi.Uint8> out_path, int out_path_len) => _matia_export_pdf(kernel, out_path, out_path_len);

  /// `导出` · async：返回 u64 任务句柄，结果经 matia_poll_event 轮询
  late final _matia_export_svg = lib.lookupFunction<ffi.Uint64 Function(ffi.Uint64 kernel, ffi.Pointer<ffi.Uint8> out_path, ffi.UintPtr out_path_len), int Function(int kernel, ffi.Pointer<ffi.Uint8> out_path, int out_path_len)>('matia_export_svg');
  int matia_export_svg(int kernel, ffi.Pointer<ffi.Uint8> out_path, int out_path_len) => _matia_export_svg(kernel, out_path, out_path_len);

  /// `导出` · async：返回 u64 任务句柄，结果经 matia_poll_event 轮询
  late final _matia_export_html = lib.lookupFunction<ffi.Uint64 Function(ffi.Uint64 kernel, ffi.Pointer<ffi.Uint8> out_path, ffi.UintPtr out_path_len), int Function(int kernel, ffi.Pointer<ffi.Uint8> out_path, int out_path_len)>('matia_export_html');
  int matia_export_html(int kernel, ffi.Pointer<ffi.Uint8> out_path, int out_path_len) => _matia_export_html(kernel, out_path, out_path_len);

  /// `导出` · async：返回 u64 任务句柄，结果经 matia_poll_event 轮询
  late final _matia_export_mdeck = lib.lookupFunction<ffi.Uint64 Function(ffi.Uint64 kernel, ffi.Pointer<ffi.Uint8> out_path, ffi.UintPtr out_path_len), int Function(int kernel, ffi.Pointer<ffi.Uint8> out_path, int out_path_len)>('matia_export_mdeck');
  int matia_export_mdeck(int kernel, ffi.Pointer<ffi.Uint8> out_path, int out_path_len) => _matia_export_mdeck(kernel, out_path, out_path_len);

  // ---- 图形 ----

  /// `图形` · sync
  late final _matia_graphics_scene = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Uint64 scene, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len), int Function(int kernel, int scene, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len)>('matia_graphics_scene');
  int matia_graphics_scene(int kernel, int scene, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len) => _matia_graphics_scene(kernel, scene, out_ptr, out_len);

  /// `图形` · sync
  late final _matia_graphics_figure_create = lib.lookupFunction<ffi.Uint64 Function(ffi.Uint64 kernel, ffi.Uint64 scene, ffi.Pointer<ffi.Uint8> figure, ffi.UintPtr figure_len), int Function(int kernel, int scene, ffi.Pointer<ffi.Uint8> figure, int figure_len)>('matia_graphics_figure_create');
  int matia_graphics_figure_create(int kernel, int scene, ffi.Pointer<ffi.Uint8> figure, int figure_len) => _matia_graphics_figure_create(kernel, scene, figure, figure_len);

  /// `图形` · sync
  late final _matia_graphics_path_begin = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Uint64 scene), int Function(int kernel, int scene)>('matia_graphics_path_begin');
  int matia_graphics_path_begin(int kernel, int scene) => _matia_graphics_path_begin(kernel, scene);

  /// `图形` · sync
  late final _matia_graphics_path_line_to = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Uint64 scene, ffi.Uint32 x, ffi.Uint32 y), int Function(int kernel, int scene, int x, int y)>('matia_graphics_path_line_to');
  int matia_graphics_path_line_to(int kernel, int scene, int x, int y) => _matia_graphics_path_line_to(kernel, scene, x, y);

  /// `图形` · sync
  late final _matia_graphics_path_close = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Uint64 scene), int Function(int kernel, int scene)>('matia_graphics_path_close');
  int matia_graphics_path_close(int kernel, int scene) => _matia_graphics_path_close(kernel, scene);

  // ---- 图像 ----

  /// `图像` · sync
  late final _matia_image_decode = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Pointer<ffi.Uint8> data, ffi.UintPtr data_len, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len), int Function(int kernel, ffi.Pointer<ffi.Uint8> data, int data_len, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len)>('matia_image_decode');
  int matia_image_decode(int kernel, ffi.Pointer<ffi.Uint8> data, int data_len, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len) => _matia_image_decode(kernel, data, data_len, out_ptr, out_len);

  /// `图像` · sync
  late final _matia_image_thumbnail = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Uint64 id, ffi.Uint32 width, ffi.Uint32 height, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len), int Function(int kernel, int id, int width, int height, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len)>('matia_image_thumbnail');
  int matia_image_thumbnail(int kernel, int id, int width, int height, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len) => _matia_image_thumbnail(kernel, id, width, height, out_ptr, out_len);

  /// `图像` · sync
  late final _matia_image_metadata = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Uint64 id, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len), int Function(int kernel, int id, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len)>('matia_image_metadata');
  int matia_image_metadata(int kernel, int id, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len) => _matia_image_metadata(kernel, id, out_ptr, out_len);

  /// `图像` · sync
  late final _matia_image_mask = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Uint64 id, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len), int Function(int kernel, int id, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len)>('matia_image_mask');
  int matia_image_mask(int kernel, int id, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len) => _matia_image_mask(kernel, id, out_ptr, out_len);

  /// `图像` · sync
  late final _matia_image_assets = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len), int Function(int kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len)>('matia_image_assets');
  int matia_image_assets(int kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len) => _matia_image_assets(kernel, out_ptr, out_len);

  /// `图像` · sync
  late final _matia_image_preview = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Uint64 id, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len), int Function(int kernel, int id, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len)>('matia_image_preview');
  int matia_image_preview(int kernel, int id, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len) => _matia_image_preview(kernel, id, out_ptr, out_len);

  // ---- 动画 ----

  /// `动画` · sync
  late final _matia_anim_timeline = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len), int Function(int kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len)>('matia_anim_timeline');
  int matia_anim_timeline(int kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len) => _matia_anim_timeline(kernel, out_ptr, out_len);

  /// `动画` · sync
  late final _matia_anim_sample = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Uint64 t_ms, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len), int Function(int kernel, int t_ms, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len)>('matia_anim_sample');
  int matia_anim_sample(int kernel, int t_ms, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len) => _matia_anim_sample(kernel, t_ms, out_ptr, out_len);

  /// `动画` · sync
  late final _matia_anim_play_control = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Uint32 op), int Function(int kernel, int op)>('matia_anim_play_control');
  int matia_anim_play_control(int kernel, int op) => _matia_anim_play_control(kernel, op);

  /// `动画` · sync
  late final _matia_anim_keyframe_set = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Uint64 t_ms, ffi.Pointer<ffi.Uint8> value, ffi.UintPtr value_len), int Function(int kernel, int t_ms, ffi.Pointer<ffi.Uint8> value, int value_len)>('matia_anim_keyframe_set');
  int matia_anim_keyframe_set(int kernel, int t_ms, ffi.Pointer<ffi.Uint8> value, int value_len) => _matia_anim_keyframe_set(kernel, t_ms, value, value_len);

  // ---- 插件 ----

  /// `插件` · sync
  late final _matia_plugin_install = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Pointer<ffi.Uint8> path, ffi.UintPtr path_len), int Function(int kernel, ffi.Pointer<ffi.Uint8> path, int path_len)>('matia_plugin_install');
  int matia_plugin_install(int kernel, ffi.Pointer<ffi.Uint8> path, int path_len) => _matia_plugin_install(kernel, path, path_len);

  /// `插件` · sync
  late final _matia_plugin_enable = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Pointer<ffi.Uint8> plugin_id, ffi.UintPtr plugin_id_len, ffi.Uint32 enabled), int Function(int kernel, ffi.Pointer<ffi.Uint8> plugin_id, int plugin_id_len, int enabled)>('matia_plugin_enable');
  int matia_plugin_enable(int kernel, ffi.Pointer<ffi.Uint8> plugin_id, int plugin_id_len, int enabled) => _matia_plugin_enable(kernel, plugin_id, plugin_id_len, enabled);

  /// `插件` · sync
  late final _matia_plugin_command_invoke = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Pointer<ffi.Uint8> plugin_id, ffi.UintPtr plugin_id_len, ffi.Pointer<ffi.Uint8> command, ffi.UintPtr command_len, ffi.Pointer<ffi.Uint8> args, ffi.UintPtr args_len), int Function(int kernel, ffi.Pointer<ffi.Uint8> plugin_id, int plugin_id_len, ffi.Pointer<ffi.Uint8> command, int command_len, ffi.Pointer<ffi.Uint8> args, int args_len)>('matia_plugin_command_invoke');
  int matia_plugin_command_invoke(int kernel, ffi.Pointer<ffi.Uint8> plugin_id, int plugin_id_len, ffi.Pointer<ffi.Uint8> command, int command_len, ffi.Pointer<ffi.Uint8> args, int args_len) => _matia_plugin_command_invoke(kernel, plugin_id, plugin_id_len, command, command_len, args, args_len);

  /// `插件` · sync
  late final _matia_plugin_workspace_descriptor = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Pointer<ffi.Uint8> plugin_id, ffi.UintPtr plugin_id_len, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len), int Function(int kernel, ffi.Pointer<ffi.Uint8> plugin_id, int plugin_id_len, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len)>('matia_plugin_workspace_descriptor');
  int matia_plugin_workspace_descriptor(int kernel, ffi.Pointer<ffi.Uint8> plugin_id, int plugin_id_len, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len) => _matia_plugin_workspace_descriptor(kernel, plugin_id, plugin_id_len, out_ptr, out_len);

  /// `插件` · sync
  late final _matia_plugin_list = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len), int Function(int kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len)>('matia_plugin_list');
  int matia_plugin_list(int kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len) => _matia_plugin_list(kernel, out_ptr, out_len);

  // ---- 诊断/设置 ----

  /// `诊断/设置` · sync
  late final _matia_font_status = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len), int Function(int kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len)>('matia_font_status');
  int matia_font_status(int kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len) => _matia_font_status(kernel, out_ptr, out_len);

  /// `诊断/设置` · sync
  late final _matia_perf_stats = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len), int Function(int kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len)>('matia_perf_stats');
  int matia_perf_stats(int kernel, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len) => _matia_perf_stats(kernel, out_ptr, out_len);

  /// `诊断/设置` · sync
  late final _matia_settings_get = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Pointer<ffi.Uint8> key, ffi.UintPtr key_len, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len), int Function(int kernel, ffi.Pointer<ffi.Uint8> key, int key_len, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len)>('matia_settings_get');
  int matia_settings_get(int kernel, ffi.Pointer<ffi.Uint8> key, int key_len, ffi.Pointer<ffi.Uint8> out_ptr, ffi.Pointer<ffi.Uint64> out_len) => _matia_settings_get(kernel, key, key_len, out_ptr, out_len);

  /// `诊断/设置` · sync
  late final _matia_settings_set = lib.lookupFunction<ffi.Int32 Function(ffi.Uint64 kernel, ffi.Pointer<ffi.Uint8> key, ffi.UintPtr key_len, ffi.Pointer<ffi.Uint8> value, ffi.UintPtr value_len), int Function(int kernel, ffi.Pointer<ffi.Uint8> key, int key_len, ffi.Pointer<ffi.Uint8> value, int value_len)>('matia_settings_set');
  int matia_settings_set(int kernel, ffi.Pointer<ffi.Uint8> key, int key_len, ffi.Pointer<ffi.Uint8> value, int value_len) => _matia_settings_set(kernel, key, key_len, value, value_len);

}
