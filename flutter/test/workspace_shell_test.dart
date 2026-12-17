// H-10 / MIG-2-a 验收：七工作区导航、12 面板白名单、非法/未知描述符、
// H7（不执行描述符代码/URL）、命令面板条数与只读过滤。
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show rootBundle;
import 'package:flutter_test/flutter_test.dart';
import 'package:matia/descriptor/panel_view.dart';
import 'package:matia/descriptor/plugin_workspace_view.dart';
import 'package:matia/descriptor/workspace_descriptor.dart';
import 'package:matia/palette/command_registry.dart';
import 'package:matia/screens/workspace_area.dart';
import 'package:matia/screens/workspace_shell.dart';

Map<String, Object?> _workspace({
  String schema = 'matia.workspace/1',
  Map<String, Object?>? panels,
  List<Map<String, Object?>>? columns,
  List<Map<String, Object?>>? data,
  Map<String, Object?> extra = const <String, Object?>{},
}) {
  return <String, Object?>{
    'schema': schema,
    'id': 'quizbank',
    'label': '题库',
    'layout': <String, Object?>{
      'dir': 'ltr',
      'columns':
          columns ??
          <Map<String, Object?>>[
            <String, Object?>{'width': '1fr', 'panel': 'main'},
          ],
    },
    'panels':
        panels ??
        <String, Object?>{
          'main': <String, Object?>{'kind': 'list', 'title': '列表'},
        },
    'data': ?data,
    ...extra,
  };
}

WorkspaceParseResult _parse(Map<String, Object?> json) =>
    parseWorkspaceDescriptor(jsonEncode(json));

Widget _app(Widget home) => MaterialApp(home: Scaffold(body: home));

late CommandRegistry _registry;

Future<void> main() async {
  TestWidgetsFlutterBinding.ensureInitialized();

  setUpAll(() async {
    _registry = await CommandRegistry.load();
  });

  testWidgets('七区导航：写作/图像/演示/交互/发布/设置/插件全部可切换', (tester) async {
    final WorkspaceParseResult plugin = _parse(
      _workspace(
        panels: <String, Object?>{
          'groups': <String, Object?>{'kind': 'outline', 'title': '题组'},
        },
        columns: <Map<String, Object?>>[
          <String, Object?>{'width': '1fr', 'panel': 'groups'},
        ],
      ),
    );
    await tester.pumpWidget(
      _app(
        MatiaWorkspaceShell(
          editorBuilder: (_) =>
              const Text('editor canvas', key: Key('fake-editor')),
          imageBuilder: (_) =>
              const Text('document image assets', key: Key('image-assets')),
          commandRegistry: _registry,
          pluginWorkspace: plugin,
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('matia-shell')), findsOneWidget);
    expect(find.byKey(const Key('fake-editor')), findsOneWidget);
    for (final MatiaWorkspaceArea area in MatiaWorkspaceArea.values) {
      expect(
        find.byKey(Key(area.keyName)),
        findsOneWidget,
        reason: '缺少工作区 ${area.label}',
      );
      await tester.tap(find.byKey(Key(area.keyName)));
      await tester.pumpAndSettle();
      expect(
        find.byKey(Key('matia-ws-body-${area.name}')),
        findsOneWidget,
        reason: '${area.label} 未切换',
      );
      if (area == MatiaWorkspaceArea.image) {
        expect(find.byKey(const Key('image-assets')), findsOneWidget);
      }
    }
    expect(find.byKey(const Key('matia-panel-groups')), findsOneWidget);
  });

  testWidgets('12 面板白名单：12 种 kind 全部可渲染', (tester) async {
    expect(kWorkspacePanelKinds.length, 12);
    final Map<String, Object?> panels = <String, Object?>{
      for (final String kind in kWorkspacePanelKinds)
        'p-$kind': <String, Object?>{'kind': kind, 'title': kind},
    };
    final WorkspaceParseResult result = _parse(
      _workspace(
        panels: panels,
        columns: <Map<String, Object?>>[
          for (final String kind in kWorkspacePanelKinds)
            <String, Object?>{'width': '1fr', 'panel': 'p-$kind'},
        ],
      ),
    );
    expect(result.isValid, isTrue, reason: result.error?.toString());
    expect(result.descriptor!.panels.length, 12);
    await tester.pumpWidget(
      _app(
        SingleChildScrollView(
          child: Wrap(
            children: <Widget>[
              for (final WorkspacePanel panel
                  in result.descriptor!.panels.values)
                SizedBox(
                  width: 300,
                  height: 260,
                  child: buildWorkspacePanel(panel),
                ),
            ],
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    for (final String kind in kWorkspacePanelKinds) {
      expect(find.byKey(Key('matia-panel-p-$kind')), findsOneWidget);
      expect(find.byKey(Key('matia-panel-kind-$kind')), findsOneWidget);
    }
  });

  testWidgets('非法描述符：结构错误整份拒绝且页面不崩', (tester) async {
    final List<String> invalidSources = <String>[
      '不是 JSON',
      '[1,2,3]',
      jsonEncode(_workspace(schema: 'matia.workspace/2')),
      jsonEncode(<String, Object?>{'schema': 'matia.workspace/1', 'id': 'x'}),
      jsonEncode(_workspace(panels: <String, Object?>{})),
      jsonEncode(<String, Object?>{
        'schema': 'matia.workspace/1',
        'id': 'x',
        'label': 'X',
        'layout': <String, Object?>{'columns': <Object?>[]},
        'panels': <String, Object?>{
          'p': <String, Object?>{'kind': 'list'},
        },
      }),
      jsonEncode(<String, Object?>{
        'schema': 'matia.workspace/1',
        'id': 'x',
        'label': 'X',
        'layout': <String, Object?>{
          'columns': <Object?>[
            <String, Object?>{'width': 1.5, 'panel': 'p'},
          ],
        },
        'panels': <String, Object?>{
          'p': <String, Object?>{'kind': 'list'},
        },
      }),
      jsonEncode(<String, Object?>{
        'schema': 'matia.workspace/1',
        'id': 'x',
        'label': 'X',
        'layout': <String, Object?>{
          'columns': <Object?>[
            <String, Object?>{'width': '1fr', 'panel': 'p'},
          ],
        },
        'panels': <String, Object?>{
          'p': <String, Object?>{'kind': 'hologram'},
        },
      }),
    ];
    for (final String source in invalidSources) {
      final WorkspaceParseResult result = parseWorkspaceDescriptor(source);
      expect(result.isValid, isFalse, reason: source);
      expect(result.error!.code, kWorkspaceInvalidCode, reason: source);
      await tester.pumpWidget(_app(PluginWorkspaceView(result: result)));
      await tester.pump();
      expect(find.byKey(const Key('matia-descriptor-error')), findsOneWidget);
      expect(find.textContaining('插件工作区描述符被拒绝'), findsOneWidget);
      expect(tester.takeException(), isNull);
    }
  });

  testWidgets('超限描述符：64 KiB / 深度 / 面板数 / 字符串长度 → MT-7025', (tester) async {
    final String base = jsonEncode(_workspace());
    final Map<String, Object?> deep = <String, Object?>{'g': 1};
    Object? cursor = deep;
    for (int i = 0; i < 9; i++) {
      cursor = <String, Object?>{'n': cursor};
    }
    final List<String> cases = <String>[
      '${' ' * (65 * 1024)}$base',
      jsonEncode(<String, Object?>{
        'schema': 'matia.workspace/1',
        'id': 'x',
        'label': 'X',
        'layout': <String, Object?>{'columns': <Object?>[]},
        'panels': <String, Object?>{
          'p': <String, Object?>{'kind': 'list'},
        },
        'extra': cursor,
      }),
      jsonEncode(
        _workspace(
          panels: <String, Object?>{
            for (int i = 0; i < 33; i++)
              'p$i': <String, Object?>{'kind': 'list', 'title': '列 $i'},
          },
        ),
      ),
      jsonEncode(
        _workspace(
          panels: <String, Object?>{
            'main': <String, Object?>{'kind': 'list', 'title': 'x' * 257},
          },
        ),
      ),
    ];
    for (final String source in cases) {
      final WorkspaceParseResult result = parseWorkspaceDescriptor(source);
      expect(result.isValid, isFalse);
      expect(
        result.error!.code,
        kWorkspaceTooLargeCode,
        reason: result.error!.message,
      );
    }
    await tester.pumpWidget(
      _app(
        PluginWorkspaceView(
          result: WorkspaceParseResult.failure(
            const WorkspaceDescriptorError(
              kWorkspaceTooLargeCode,
              '描述符超过 64 KiB 上限',
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    expect(find.byKey(const Key('matia-descriptor-error')), findsOneWidget);
  });

  testWidgets('未知字段/未知类型容错：忽略 + 提示"插件需要更新" + 不崩', (tester) async {
    final WorkspaceParseResult result = _parse(
      _workspace(
        panels: <String, Object?>{
          'main': <String, Object?>{
            'kind': 'form',
            'title': '题目',
            'unknownPanelField': 1,
            'children': <Object?>[
              <String, Object?>{
                'kind': 'text',
                'label': '题干',
                'bind': 'q.stem',
                'foo': 'bar',
              },
              <String, Object?>{'kind': 'slider', 'label': '新控件'},
            ],
          },
          'future': <String, Object?>{'kind': 'hologram', 'title': '未来面板'},
        },
        columns: <Map<String, Object?>>[
          <String, Object?>{'width': '1fr', 'panel': 'main'},
          <String, Object?>{'width': '1fr', 'panel': 'future'},
        ],
        extra: <String, Object?>{'futureTopLevel': 'x'},
      ),
    );
    expect(result.isValid, isTrue, reason: result.error?.toString());
    final WorkspaceDescriptor descriptor = result.descriptor!;
    expect(descriptor.needsUpdateHint, isTrue);
    expect(descriptor.warnings.any((String w) => w.contains('插件需要更新')), isTrue);
    expect(descriptor.panels.containsKey('future'), isFalse);
    expect(descriptor.panels['main']!.children.length, 1);
    expect(descriptor.columns.length, 1);
    await tester.pumpWidget(_app(PluginWorkspaceView(result: result)));
    await tester.pump();
    expect(find.byKey(const Key('matia-plugin-update-hint')), findsOneWidget);
    expect(find.textContaining('插件需要更新'), findsOneWidget);
    expect(find.byKey(const Key('matia-panel-main')), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('命令面板：230 条只读命令 + 过滤 + 关闭', (tester) async {
    expect(_registry.count, 230);
    expect(_registry.commands.length, 230);
    expect(_registry.groups.length, 14);
    expect(_registry.commands.first.id, 'file.cmd00');
    expect(_registry.commands.last.id, 'help.cmd11');
    final int groupSum = _registry.groups.fold<int>(
      0,
      (int sum, CommandGroupCount g) => sum + g.count,
    );
    expect(groupSum, 230);

    await tester.pumpWidget(
      _app(
        MatiaWorkspaceShell(
          editorBuilder: (_) => const Text('editor'),
          commandRegistry: _registry,
          pluginWorkspace: _parse(_workspace()),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.textContaining('230 条'), findsOneWidget);
    await tester.tap(find.byKey(const Key('matia-open-palette')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('matia-palette')), findsOneWidget);
    expect(find.byKey(const Key('matia-palette-count')), findsOneWidget);
    expect(find.text('230 / 230 条命令'), findsOneWidget);
    expect(
      find.byKey(const Key('matia-palette-item-file.cmd00')),
      findsOneWidget,
    );

    await tester.enterText(
      find.byKey(const Key('matia-palette-search')),
      'file.cmd0',
    );
    await tester.pumpAndSettle();
    expect(find.text('10 / 230 条命令'), findsOneWidget);
    expect(
      find.byKey(const Key('matia-palette-item-file.cmd00')),
      findsOneWidget,
    );
    expect(
      find.byKey(const Key('matia-palette-item-help.cmd11')),
      findsNothing,
    );

    await tester.enterText(
      find.byKey(const Key('matia-palette-search')),
      'help',
    );
    await tester.pumpAndSettle();
    expect(find.text('12 / 230 条命令'), findsOneWidget);

    await tester.tap(find.byKey(const Key('matia-palette-close')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('matia-palette')), findsNothing);
  });

  test('命令注册表结构校验：count 不一致抛错', () {
    final Map<String, Object?> raw = <String, Object?>{
      'schema': 'matia.command-registry/1',
      'source': 'test',
      'count': 1,
      'groups': <Object?>[
        <String, Object?>{'id': 'file', 'count': 1},
      ],
      'commands': <Object?>[
        <String, Object?>{
          'id': 'file.cmd00',
          'title_key': 'file.cmd00.title',
          'group': 'file',
        },
        <String, Object?>{
          'id': 'file.cmd01',
          'title_key': 'file.cmd01.title',
          'group': 'file',
        },
      ],
    };
    expect(
      () => CommandRegistry.parse(jsonEncode(raw)),
      throwsA(isA<CommandRegistryError>()),
    );
  });

  testWidgets('H7：webview 不启用；非 plugin:// 数据源被忽略（不执行 URL）', (tester) async {
    final WorkspaceParseResult result = _parse(
      _workspace(
        panels: <String, Object?>{
          'w': <String, Object?>{
            'kind': 'webview',
            'title': '外部页',
            'source': 'https://evil.example/x',
          },
        },
        columns: <Map<String, Object?>>[
          <String, Object?>{'width': '1fr', 'panel': 'w'},
        ],
        data: <Map<String, Object?>>[
          <String, Object?>{
            'id': 'ext',
            'uri': 'https://evil.example/a.csv',
            'mode': 'read',
          },
          <String, Object?>{
            'id': 'bank',
            'uri': 'plugin://quizbank/bank.csv',
            'mode': 'read',
          },
          <String, Object?>{
            'id': 'js',
            'uri': 'javascript:alert(1)',
            'mode': 'read',
          },
        ],
      ),
    );
    expect(result.isValid, isTrue, reason: result.error?.toString());
    final WorkspaceDescriptor descriptor = result.descriptor!;
    expect(descriptor.data.length, 1);
    expect(descriptor.data.single.uri, 'plugin://quizbank/bank.csv');
    expect(
      descriptor.warnings.any((String w) => w.contains('不执行 URL')),
      isTrue,
    );

    await tester.pumpWidget(_app(PluginWorkspaceView(result: result)));
    await tester.pump();
    expect(find.byKey(const Key('matia-webview-disabled')), findsOneWidget);
    expect(find.textContaining('不加载 URL'), findsOneWidget);
    expect(find.byType(Image), findsNothing);
    expect(find.byType(SelectableText), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('表单按钮只读：描述符命令不可执行', (tester) async {
    final WorkspaceParseResult result = _parse(
      _workspace(
        panels: <String, Object?>{
          'main': <String, Object?>{
            'kind': 'form',
            'title': '题目',
            'children': <Object?>[
              <String, Object?>{
                'kind': 'button',
                'label': '保存到文档',
                'command': 'quizbank.apply',
              },
            ],
          },
        },
      ),
    );
    expect(result.isValid, isTrue);
    await tester.pumpWidget(_app(PluginWorkspaceView(result: result)));
    await tester.pump();
    final Finder button = find.byKey(const Key('matia-form-button-保存到文档'));
    expect(button, findsOneWidget);
    expect(tester.widget<FilledButton>(button).onPressed, isNull);
  });

  testWidgets('插件工作区资产：quizbank 三列布局渲染', (tester) async {
    final String text = await rootBundle.loadString(kPluginWorkspaceAsset);
    final WorkspaceParseResult result = parseWorkspaceDescriptor(text);
    expect(result.isValid, isTrue, reason: result.error?.toString());
    final WorkspaceDescriptor descriptor = result.descriptor!;
    expect(descriptor.id, 'quizbank');
    expect(descriptor.label, '题库');
    expect(descriptor.panels.length, 3);
    expect(descriptor.columns.length, 3);
    expect(descriptor.columns[0].width, 244);
    expect(descriptor.columns[1].width, '1fr');
    expect(descriptor.columns[2].width, 268);

    await tester.pumpWidget(
      _app(
        MatiaWorkspaceShell(
          editorBuilder: (_) => const Text('editor'),
          commandRegistry: _registry,
          pluginWorkspace: result,
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('matia-ws-plugin')));
    await tester.pumpAndSettle();
    expect(find.textContaining('插件工作区 · 题库'), findsOneWidget);
    for (final String id in <String>['groups', 'editor', 'inspector']) {
      expect(find.byKey(Key('matia-panel-$id')), findsOneWidget);
    }
    expect(find.byKey(const Key('matia-plugin-update-hint')), findsNothing);
  });
}
