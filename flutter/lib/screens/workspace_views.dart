// H-10：非写作/非插件工作区的只读 fixture 占位视图（后续接五域/ABI 数据）。
import 'package:flutter/material.dart';

import 'workspace_area.dart';
import 'workspace_theme.dart';

class FixtureWorkspaceView extends StatelessWidget {
  const FixtureWorkspaceView({super.key, required this.area});

  final MatiaWorkspaceArea area;

  @override
  Widget build(BuildContext context) {
    final List<String> items = area.fixtureItems;
    return Container(
      key: Key('matia-ws-content-${area.name}'),
      color: kMatiaCanvas,
      padding: const EdgeInsets.all(16),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Text(
            area.title,
            style: const TextStyle(
              fontSize: 16,
              fontWeight: FontWeight.w600,
              color: kMatiaInk,
            ),
          ),
          const SizedBox(height: 10),
          Expanded(
            child: ListView(
              children: <Widget>[
                for (final String item in items)
                  Container(
                    margin: const EdgeInsets.only(bottom: 8),
                    padding: const EdgeInsets.all(12),
                    decoration: BoxDecoration(
                      color: kMatiaSurface,
                      border: Border.all(color: kMatiaLine),
                      borderRadius: BorderRadius.circular(8),
                    ),
                    child: Text(item, style: const TextStyle(fontSize: 13)),
                  ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

/// 插件资产加载中/加载失败时的只读占位。
class PluginAssetPlaceholder extends StatelessWidget {
  const PluginAssetPlaceholder({super.key, required this.message});

  final String message;

  @override
  Widget build(BuildContext context) {
    return Center(
      key: const Key('matia-plugin-placeholder'),
      child: Padding(
        padding: const EdgeInsets.all(24),
        child: Text(
          message,
          textAlign: TextAlign.center,
          style: const TextStyle(fontSize: 12, color: kMatiaMuted),
        ),
      ),
    );
  }
}
