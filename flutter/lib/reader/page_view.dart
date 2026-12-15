// MIG-1-a：把 ABI 帧（RGBA8 字节）转成 ui.Image 并显示第一页。
//
// 壳层只做显示与翻页按钮，不含任何排版/分页/编号逻辑（H5）。
import 'dart:async';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';

import '../ffi/native.dart';

/// 帧 → ui.Image 的解码方式（测试可注入）。
typedef FrameDecoder = Future<ui.Image> Function(MatiaPageFrame frame);

/// 默认解码：RGBA8 像素 → ui.Image。
Future<ui.Image> decodeFrameToImage(MatiaPageFrame frame) {
  final completer = Completer<ui.Image>();
  ui.decodeImageFromPixels(
    frame.rgba,
    frame.width,
    frame.height,
    ui.PixelFormat.rgba8888,
    completer.complete,
  );
  return completer.future;
}

/// 文档阅读器：一次显示一页，支持上一页/下一页。
class MatiaReader extends StatefulWidget {
  const MatiaReader({
    super.key,
    required this.document,
    this.decoder = decodeFrameToImage,
  });

  final MatiaDocument document;
  final FrameDecoder decoder;

  @override
  State<MatiaReader> createState() => _MatiaReaderState();
}

class _MatiaReaderState extends State<MatiaReader> {
  int _page = 0;
  ui.Image? _image;
  Object? _error;
  bool _loading = true;
  int _request = 0;

  @override
  void initState() {
    super.initState();
    _load(0);
  }

  @override
  void dispose() {
    _image?.dispose();
    super.dispose();
  }

  Future<void> _load(int page) async {
    final request = ++_request;
    setState(() {
      _loading = true;
      _error = null;
    });
    try {
      final frame = widget.document.renderPage(page);
      final image = await widget.decoder(frame);
      if (!mounted || request != _request) {
        image.dispose();
        return;
      }
      setState(() {
        _image?.dispose();
        _image = image;
        _page = page;
        _loading = false;
        _error = null;
      });
    } catch (e) {
      if (!mounted || request != _request) {
        return;
      }
      setState(() {
        _loading = false;
        _error = e;
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final total = widget.document.pageCount;
    return Column(
      children: [
        Expanded(
          child: Container(
            color: const Color(0xFFE8E8E8),
            alignment: Alignment.center,
            padding: const EdgeInsets.all(16),
            child: _buildBody(),
          ),
        ),
        const Divider(height: 1),
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
          child: Row(
            mainAxisAlignment: MainAxisAlignment.center,
            children: [
              IconButton(
                key: const Key('matia-prev-page'),
                icon: const Icon(Icons.chevron_left),
                tooltip: '上一页',
                onPressed: _page > 0 && !_loading ? () => _load(_page - 1) : null,
              ),
              Text('第 ${_page + 1} / $total 页'),
              IconButton(
                key: const Key('matia-next-page'),
                icon: const Icon(Icons.chevron_right),
                tooltip: '下一页',
                onPressed:
                    _page + 1 < total && !_loading ? () => _load(_page + 1) : null,
              ),
            ],
          ),
        ),
      ],
    );
  }

  Widget _buildBody() {
    if (_error != null) {
      return Text(
        '加载失败：$_error',
        key: const Key('matia-reader-error'),
        textAlign: TextAlign.center,
      );
    }
    if (_loading) {
      return const CircularProgressIndicator();
    }
    final image = _image;
    if (image == null) {
      return const Text('无页面');
    }
    return RawImage(
      key: const Key('matia-page-image'),
      image: image,
      fit: BoxFit.contain,
    );
  }
}
