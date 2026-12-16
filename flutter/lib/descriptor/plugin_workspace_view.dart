// H-10：插件工作区（`matia.workspace/1`）渲染壳——按描述符布局列拼装白名单面板；
// 非法描述符只显示拒绝原因，不崩；未知字段/类型在顶部提示"插件需要更新"。
import 'package:flutter/material.dart';

import '../screens/workspace_theme.dart';
import 'panel_view.dart';
import 'workspace_descriptor.dart';

class PluginWorkspaceView extends StatelessWidget {
  const PluginWorkspaceView({super.key, required this.result});

  final WorkspaceParseResult result;

  @override
  Widget build(BuildContext context) {
    final WorkspaceDescriptorError? error = result.error;
    if (error != null) {
      return Center(
        key: const Key('matia-descriptor-error'),
        child: Padding(
          padding: const EdgeInsets.all(24),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              const Icon(Icons.block, color: kMatiaWarn, size: 28),
              const SizedBox(height: 8),
              Text(
                '插件工作区描述符被拒绝：${error.code}',
                style: const TextStyle(
                  fontSize: 14,
                  fontWeight: FontWeight.w600,
                  color: kMatiaInk,
                ),
              ),
              const SizedBox(height: 6),
              Text(
                error.message,
                textAlign: TextAlign.center,
                style: const TextStyle(fontSize: 12, color: kMatiaMuted),
              ),
            ],
          ),
        ),
      );
    }
    final WorkspaceDescriptor descriptor = result.descriptor!;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        Padding(
          padding: const EdgeInsets.fromLTRB(12, 10, 12, 4),
          child: Row(
            children: <Widget>[
              const Icon(
                Icons.extension_outlined,
                size: 16,
                color: kMatiaAccent,
              ),
              const SizedBox(width: 6),
              Text(
                '插件工作区 · ${descriptor.label}',
                style: const TextStyle(
                  fontSize: 14,
                  fontWeight: FontWeight.w600,
                ),
              ),
              const SizedBox(width: 8),
              Text(
                'id=${descriptor.id} · dir=${descriptor.dir}',
                style: const TextStyle(
                  fontSize: 11,
                  fontFamily: 'monospace',
                  color: kMatiaFaint,
                ),
              ),
            ],
          ),
        ),
        if (descriptor.needsUpdateHint)
          Container(
            key: const Key('matia-plugin-update-hint'),
            margin: const EdgeInsets.fromLTRB(12, 4, 12, 4),
            padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
            decoration: BoxDecoration(
              color: const Color(0xFFFFF7E6),
              border: Border.all(color: const Color(0xFFF1D9A8)),
              borderRadius: BorderRadius.circular(6),
            ),
            child: Text(
              '插件需要更新：已忽略 ${descriptor.warnings.length} 项未知字段/类型',
              style: const TextStyle(fontSize: 11, color: kMatiaWarn),
            ),
          ),
        Expanded(
          child: LayoutBuilder(
            builder: (BuildContext context, BoxConstraints constraints) {
              final bool compact = constraints.maxWidth < 700;
              if (descriptor.columns.isEmpty) {
                return const Center(
                  key: Key('matia-plugin-empty'),
                  child: Text(
                    '没有可渲染的面板（插件需要更新）',
                    style: TextStyle(fontSize: 12, color: kMatiaMuted),
                  ),
                );
              }
              if (compact) {
                return ListView(
                  padding: const EdgeInsets.all(8),
                  children: <Widget>[
                    for (final WorkspaceColumn column in descriptor.columns)
                      Padding(
                        padding: const EdgeInsets.only(bottom: 8),
                        child: SizedBox(
                          height: 200,
                          child: buildWorkspacePanel(
                            descriptor.panels[column.panel]!,
                          ),
                        ),
                      ),
                  ],
                );
              }
              return Row(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: <Widget>[
                  for (final WorkspaceColumn column in descriptor.columns)
                    if (column.width is int)
                      SizedBox(
                        width: (column.width as int).toDouble(),
                        child: Padding(
                          padding: const EdgeInsets.all(8),
                          child: buildWorkspacePanel(
                            descriptor.panels[column.panel]!,
                          ),
                        ),
                      )
                    else
                      Expanded(
                        child: Padding(
                          padding: const EdgeInsets.all(8),
                          child: buildWorkspacePanel(
                            descriptor.panels[column.panel]!,
                          ),
                        ),
                      ),
                ],
              );
            },
          ),
        ),
      ],
    );
  }
}
