import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../ffi/native.dart';

class MatiaImageWorkspace extends StatefulWidget {
  const MatiaImageWorkspace({super.key, required this.document});

  final MatiaImageDocument document;

  @override
  State<MatiaImageWorkspace> createState() => _MatiaImageWorkspaceState();
}

class _MatiaImageWorkspaceState extends State<MatiaImageWorkspace> {
  List<MatiaImageAsset> _assets = const [];
  MatiaImageAsset? _selected;
  Uint8List? _preview;
  String? _listError;
  String? _previewError;

  @override
  void initState() {
    super.initState();
    _loadAssets();
  }

  @override
  void didUpdateWidget(MatiaImageWorkspace oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(widget.document, oldWidget.document)) _loadAssets();
  }

  void _loadAssets() {
    _selected = null;
    _preview = null;
    _previewError = null;
    _assets = const [];
    _listError = null;
    try {
      _assets = widget.document.readImageAssets();
    } catch (error) {
      _listError = '无法列出文档素材：$error';
    }
  }

  void _select(MatiaImageAsset asset) {
    setState(() {
      _selected = asset;
      _preview = null;
      _previewError = null;
      final id = asset.id;
      if (id == null) return;
      try {
        _preview = widget.document.readImagePreview(id);
      } on MatiaAbiException catch (error) {
        _previewError = '${error.message}（MT-${error.code}）';
      } catch (error) {
        _previewError = '无法显示 PNG 预览：$error';
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    final selected = _selected;
    final preview = _preview;
    return Padding(
      padding: const EdgeInsets.all(16),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text('文档图像素材', style: Theme.of(context).textTheme.titleLarge),
          const SizedBox(height: 12),
          if (_listError case final String error)
            Text(error)
          else if (_assets.isEmpty)
            const Text('当前文档没有 PNG 素材')
          else ...[
            Expanded(
              flex: 2,
              child: ListView.builder(
                itemCount: _assets.length,
                itemBuilder: (_, index) {
                  final asset = _assets[index];
                  return ListTile(
                    leading: Icon(
                      asset.diagnostic == null
                          ? Icons.image_outlined
                          : Icons.warning_amber_outlined,
                    ),
                    title: Text(asset.name.isEmpty ? '空素材引用' : asset.name),
                    subtitle: asset.diagnostic == null
                        ? null
                        : Text(asset.diagnostic!),
                    selected: identical(asset, selected),
                    onTap: asset.id == null ? null : () => _select(asset),
                  );
                },
              ),
            ),
            const Divider(),
            Expanded(
              flex: 3,
              child: Center(
                child: preview != null
                    ? Image.memory(
                        preview,
                        fit: BoxFit.contain,
                        semanticLabel: '${selected!.name} 的预览',
                        errorBuilder: (_, _, _) => const Text('无法显示 PNG 预览'),
                      )
                    : Text(_previewError ?? '选择一项素材查看预览'),
              ),
            ),
          ],
        ],
      ),
    );
  }
}
