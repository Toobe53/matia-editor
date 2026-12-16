// MIG-1-b：Flutter 阅读器（连续滚动/翻页、缩放、目录、快捷键、加载/错误态）。
//
// 壳层只做显示与阅读状态，不含任何排版/分页/编号逻辑（H5）。
import 'dart:async';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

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

/// 目录项：由调用方从文档大纲或 fixture 注入，壳层不解析文档内容。
class ReaderOutlineEntry {
  const ReaderOutlineEntry({required this.title, required this.page});

  final String title;

  /// 0 起的页号。
  final int page;
}

/// 显示层缩放档位：适配（BoxFit.contain）、100%、200%。
enum ReaderZoom { fit, percent100, percent200 }

/// 阅读布局：单页翻页 / 连续滚动。
enum ReaderViewMode { paged, continuous }

/// 文档阅读器：支持翻页与连续滚动、三档缩放、目录跳转、键盘快捷键，
/// 以及页码/加载/错误（可重试）状态。
class MatiaReader extends StatefulWidget {
  const MatiaReader({
    super.key,
    required this.document,
    this.decoder = decodeFrameToImage,
    this.outline = const <ReaderOutlineEntry>[],
  });

  final MatiaDocument document;
  final FrameDecoder decoder;

  /// 可选目录（默认空，目录面板显示空态）。
  final List<ReaderOutlineEntry> outline;

  @override
  State<MatiaReader> createState() => _MatiaReaderState();
}

class _MatiaReaderState extends State<MatiaReader> {
  int _page = 0;
  ui.Image? _image;
  Object? _error;
  bool _loading = true;
  int _request = 0;
  int _failedPage = 0;
  ReaderZoom _zoom = ReaderZoom.fit;
  ReaderViewMode _mode = ReaderViewMode.paged;
  final ScrollController _scrollController = ScrollController();
  final FocusNode _focusNode = FocusNode(debugLabel: 'matia-reader');
  double _viewportHeight = 0;

  @override
  void initState() {
    super.initState();
    _scrollController.addListener(_onScroll);
    _load(0);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) {
        _focusNode.requestFocus();
      }
    });
  }

  @override
  void didUpdateWidget(covariant MatiaReader oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.document, widget.document)) {
      _request++;
      _image?.dispose();
      _image = null;
      _page = 0;
      _failedPage = 0;
      _error = null;
      if (_mode == ReaderViewMode.continuous) {
        _loading = false;
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (mounted && _scrollController.hasClients) {
            _scrollController.jumpTo(0);
          }
        });
      } else {
        _loading = true;
        _load(0);
      }
    }
  }

  @override
  void dispose() {
    _request++;
    _scrollController.removeListener(_onScroll);
    _scrollController.dispose();
    _focusNode.dispose();
    _image?.dispose();
    super.dispose();
  }

  Future<void> _load(int page) async {
    final total = widget.document.pageCount;
    if (page < 0 || page >= total) {
      return;
    }
    final request = ++_request;
    _failedPage = page;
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

  void _retry() {
    _load(_failedPage);
  }

  void _onScroll() {
    if (!mounted || _mode != ReaderViewMode.continuous) {
      return;
    }
    if (!_scrollController.hasClients || _viewportHeight <= 0) {
      return;
    }
    final total = widget.document.pageCount;
    if (total <= 0) {
      return;
    }
    final page = (_scrollController.offset / _viewportHeight).round().clamp(
      0,
      total - 1,
    );
    if (page != _page) {
      setState(() => _page = page);
    }
  }

  void _goToPage(int page) {
    final total = widget.document.pageCount;
    if (page < 0 || page >= total) {
      return;
    }
    if (_mode == ReaderViewMode.continuous) {
      if (_scrollController.hasClients && _viewportHeight > 0) {
        final target = page * _viewportHeight;
        final max = _scrollController.position.maxScrollExtent;
        _scrollController.jumpTo(target > max ? max : target);
      }
      if (page != _page) {
        setState(() => _page = page);
      }
      return;
    }
    if (_loading) {
      return;
    }
    _load(page);
  }

  void _setMode(ReaderViewMode mode) {
    if (mode == _mode) {
      return;
    }
    _request++;
    _image?.dispose();
    _image = null;
    setState(() {
      _mode = mode;
      _error = null;
      _loading = mode == ReaderViewMode.paged;
    });
    if (mode == ReaderViewMode.paged) {
      _load(_page);
    } else {
      _scheduleScrollToPage(_page);
    }
  }

  void _scheduleScrollToPage(int page) {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || _mode != ReaderViewMode.continuous) {
        return;
      }
      if (!_scrollController.hasClients || _viewportHeight <= 0) {
        return;
      }
      final target = page * _viewportHeight;
      final max = _scrollController.position.maxScrollExtent;
      _scrollController.jumpTo(target > max ? max : target);
    });
  }

  void _setZoom(ReaderZoom zoom) {
    if (_zoom == zoom) {
      return;
    }
    setState(() => _zoom = zoom);
  }

  KeyEventResult _handleKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    final key = event.logicalKey;
    if (key == LogicalKeyboardKey.arrowRight ||
        key == LogicalKeyboardKey.pageDown) {
      _goToPage(_page + 1);
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.arrowLeft ||
        key == LogicalKeyboardKey.pageUp) {
      _goToPage(_page - 1);
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  void _showOutline() {
    showDialog<void>(
      context: context,
      builder: (dialogContext) {
        final entries = widget.outline;
        final total = widget.document.pageCount;
        return AlertDialog(
          title: const Text('目录'),
          content: SizedBox(
            width: 320,
            child: entries.isEmpty
                ? const Center(
                    child: Text('目录为空', key: Key('matia-outline-empty')),
                  )
                : ListView.separated(
                    shrinkWrap: true,
                    itemCount: entries.length,
                    separatorBuilder: (context, index) =>
                        const Divider(height: 1),
                    itemBuilder: (context, index) {
                      final entry = entries[index];
                      final valid = entry.page >= 0 && entry.page < total;
                      return ListTile(
                        key: Key('matia-outline-entry-$index'),
                        dense: true,
                        enabled: valid,
                        title: Text(entry.title),
                        subtitle: Text('第 ${entry.page + 1} 页'),
                        onTap: valid
                            ? () {
                                Navigator.of(dialogContext).pop();
                                _goToPage(entry.page);
                              }
                            : null,
                      );
                    },
                  ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.of(dialogContext).pop(),
              child: const Text('关闭'),
            ),
          ],
        );
      },
    );
  }

  @override
  Widget build(BuildContext context) {
    final total = widget.document.pageCount;
    final pageLoading = _mode == ReaderViewMode.paged && _loading;
    return Focus(
      focusNode: _focusNode,
      autofocus: true,
      onKeyEvent: _handleKey,
      child: Column(
        children: [
          Expanded(child: _buildViewport()),
          const Divider(height: 1),
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
            child: Wrap(
              alignment: WrapAlignment.center,
              crossAxisAlignment: WrapCrossAlignment.center,
              spacing: 4,
              runSpacing: 2,
              children: [
                IconButton(
                  key: const Key('matia-prev-page'),
                  icon: const Icon(Icons.chevron_left),
                  tooltip: '上一页',
                  onPressed: _page > 0 && !pageLoading
                      ? () => _goToPage(_page - 1)
                      : null,
                ),
                Text('第 ${_page + 1} / $total 页'),
                IconButton(
                  key: const Key('matia-next-page'),
                  icon: const Icon(Icons.chevron_right),
                  tooltip: '下一页',
                  onPressed: _page + 1 < total && !pageLoading
                      ? () => _goToPage(_page + 1)
                      : null,
                ),
                _zoomButton(ReaderZoom.fit, '适配', const Key('matia-zoom-fit')),
                _zoomButton(
                  ReaderZoom.percent100,
                  '100%',
                  const Key('matia-zoom-100'),
                ),
                _zoomButton(
                  ReaderZoom.percent200,
                  '200%',
                  const Key('matia-zoom-200'),
                ),
                IconButton(
                  key: const Key('matia-outline-button'),
                  icon: const Icon(Icons.list_alt),
                  tooltip: '目录',
                  onPressed: _showOutline,
                ),
                _modeButton(
                  ReaderViewMode.paged,
                  '翻页',
                  const Key('matia-mode-paged'),
                ),
                _modeButton(
                  ReaderViewMode.continuous,
                  '滚动',
                  const Key('matia-mode-continuous'),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }

  Widget _zoomButton(ReaderZoom zoom, String label, Key key) {
    final selected = _zoom == zoom;
    return TextButton(
      key: key,
      onPressed: () => _setZoom(zoom),
      style: TextButton.styleFrom(
        minimumSize: const Size(44, 36),
        padding: const EdgeInsets.symmetric(horizontal: 8),
        backgroundColor: selected
            ? Theme.of(context).colorScheme.secondaryContainer
            : null,
      ),
      child: Text(label),
    );
  }

  Widget _modeButton(ReaderViewMode mode, String label, Key key) {
    final selected = _mode == mode;
    return TextButton(
      key: key,
      onPressed: () => _setMode(mode),
      style: TextButton.styleFrom(
        minimumSize: const Size(44, 36),
        padding: const EdgeInsets.symmetric(horizontal: 8),
        backgroundColor: selected
            ? Theme.of(context).colorScheme.secondaryContainer
            : null,
      ),
      child: Text(label),
    );
  }

  Widget _buildViewport() {
    if (_mode == ReaderViewMode.continuous) {
      return _buildContinuousView();
    }
    return Container(
      color: const Color(0xFFE8E8E8),
      alignment: Alignment.center,
      padding: const EdgeInsets.all(16),
      child: _buildBody(),
    );
  }

  Widget _buildBody() {
    if (_error != null) {
      return Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Text(
            '加载失败：$_error',
            key: const Key('matia-reader-error'),
            textAlign: TextAlign.center,
          ),
          const SizedBox(height: 8),
          FilledButton(
            key: const Key('matia-retry-button'),
            onPressed: _retry,
            child: const Text('重试'),
          ),
        ],
      );
    }
    if (_loading) {
      return const CircularProgressIndicator(key: Key('matia-reader-loading'));
    }
    final image = _image;
    if (image == null) {
      return const Text('无页面');
    }
    return _PageImage(
      image: image,
      zoom: _zoom,
      imageKey: const Key('matia-page-image'),
    );
  }

  Widget _buildContinuousView() {
    final total = widget.document.pageCount;
    return Container(
      color: const Color(0xFFE8E8E8),
      child: LayoutBuilder(
        builder: (context, constraints) {
          final height = constraints.maxHeight;
          _viewportHeight = height;
          if (total <= 0) {
            return const Center(child: Text('无页面'));
          }
          return ListView.builder(
            key: const Key('matia-continuous-list'),
            controller: _scrollController,
            itemExtent: height,
            itemCount: total,
            itemBuilder: (context, index) {
              return _ContinuousPage(
                key: ValueKey<int>(index),
                document: widget.document,
                decoder: widget.decoder,
                page: index,
                zoom: _zoom,
                height: height,
              );
            },
          );
        },
      ),
    );
  }
}

/// 显示层缩放：适配用 BoxFit.contain；100%/200% 按页面像素的 1×/2× 显示。
class _PageImage extends StatelessWidget {
  const _PageImage({
    required this.image,
    required this.zoom,
    required this.imageKey,
  });

  final ui.Image image;
  final ReaderZoom zoom;
  final Key imageKey;

  @override
  Widget build(BuildContext context) {
    if (zoom == ReaderZoom.fit) {
      return RawImage(key: imageKey, image: image, fit: BoxFit.contain);
    }
    final double factor = zoom == ReaderZoom.percent200 ? 2.0 : 1.0;
    final double width = image.width * factor;
    final double height = image.height * factor;
    return LayoutBuilder(
      builder: (context, constraints) {
        final double minWidth = constraints.maxWidth.isFinite
            ? constraints.maxWidth
            : width;
        final double minHeight = constraints.maxHeight.isFinite
            ? constraints.maxHeight
            : height;
        return SingleChildScrollView(
          child: SingleChildScrollView(
            scrollDirection: Axis.horizontal,
            child: ConstrainedBox(
              constraints: BoxConstraints(
                minWidth: minWidth,
                minHeight: minHeight,
              ),
              child: Center(
                child: RawImage(
                  key: imageKey,
                  image: image,
                  width: width,
                  height: height,
                  fit: BoxFit.contain,
                ),
              ),
            ),
          ),
        );
      },
    );
  }
}

/// 连续滚动模式中的单页：独立加载/解码，只做显示。
class _ContinuousPage extends StatefulWidget {
  const _ContinuousPage({
    super.key,
    required this.document,
    required this.decoder,
    required this.page,
    required this.zoom,
    required this.height,
  });

  final MatiaDocument document;
  final FrameDecoder decoder;
  final int page;
  final ReaderZoom zoom;
  final double height;

  @override
  State<_ContinuousPage> createState() => _ContinuousPageState();
}

class _ContinuousPageState extends State<_ContinuousPage> {
  ui.Image? _image;
  Object? _error;
  bool _loading = true;
  int _request = 0;

  @override
  void initState() {
    super.initState();
    _startLoad();
  }

  @override
  void didUpdateWidget(covariant _ContinuousPage oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.document, widget.document) ||
        oldWidget.page != widget.page) {
      _request++;
      _image?.dispose();
      _image = null;
      _error = null;
      _loading = true;
      _startLoad();
    }
  }

  @override
  void dispose() {
    _request++;
    _image?.dispose();
    super.dispose();
  }

  Future<void> _startLoad() async {
    final request = ++_request;
    try {
      final frame = widget.document.renderPage(widget.page);
      final image = await widget.decoder(frame);
      if (!mounted || request != _request) {
        image.dispose();
        return;
      }
      setState(() {
        _image?.dispose();
        _image = image;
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

  void _retry() {
    setState(() {
      _loading = true;
      _error = null;
    });
    _startLoad();
  }

  @override
  Widget build(BuildContext context) {
    return SizedBox(
      key: Key('matia-continuous-page-${widget.page}'),
      height: widget.height,
      width: double.infinity,
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: ClipRect(child: _buildChild()),
      ),
    );
  }

  Widget _buildChild() {
    if (_error != null) {
      return Center(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(
              '加载失败：$_error',
              key: Key('matia-reader-error-${widget.page}'),
              textAlign: TextAlign.center,
            ),
            const SizedBox(height: 8),
            FilledButton(
              key: Key('matia-retry-page-${widget.page}'),
              onPressed: _retry,
              child: const Text('重试'),
            ),
          ],
        ),
      );
    }
    if (_loading) {
      return Center(
        child: CircularProgressIndicator(
          key: Key('matia-reader-loading-${widget.page}'),
        ),
      );
    }
    final image = _image;
    if (image == null) {
      return const Center(child: Text('无页面'));
    }
    return Center(
      child: _PageImage(
        image: image,
        zoom: widget.zoom,
        imageKey: Key('matia-continuous-image-${widget.page}'),
      ),
    );
  }
}
