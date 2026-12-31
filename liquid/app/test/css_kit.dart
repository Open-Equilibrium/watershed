import 'dart:async';
import 'dart:collection';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/replica.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/app_view.dart';
import 'package:liquid/src/workspace/css/css_view.dart';

import 'steps_kit.dart';

final class CssWorkspace() implements LiquidWorkspace {
  final pictures = <String, BridgeAppPicture>{};
  Future<void>? arriving;
  final sent = <(int, Object?)>[];
  Future<void> Function(int handler, Object? value)? answer;
  final views = StreamController<BridgeAppView>(sync: true);

  @override
  Stream<BridgeAppView> openAppView({
    required int view,
    required String page,
    required String block,
    String? role,
  }) => views.stream;

  @override
  Future<void> sendAppEvent({
    required int view,
    required int handlerId,
    required String value,
  }) async {
    sent.add((handlerId, jsonDecode(value)));
    await answer?.call(handlerId, jsonDecode(value));
  }

  @override
  Future<void> confirmAppView({
    required int view,
    required int applied,
  }) async {}

  @override
  Future<void> closeAppView({required int view}) async {}

  @override
  Future<BridgeAppPicture?> appPicture({
    required String page,
    required String block,
    required String path,
  }) async {
    await arriving;
    return pictures[path];
  }

  Future<BridgeAppFonts> Function(List<String> files, List<String> held)? fonts;

  @override
  Future<BridgeAppFonts> appFonts({
    required String page,
    required String block,
    required List<String> files,
    required List<String> held,
  }) => fonts!(files, held);

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

final class Counted<T>(super.source) extends UnmodifiableListView<T> {
  int reads = 0;

  @override
  T operator [](int index) {
    reads++;
    return super[index];
  }
}

Map<String, Object?> el(
  String type,
  int id,
  int style, [
  List<Object?> children = const [],
  Map<String, Object?> props = const {},
  int states = 0,
]) => {
  'type': type,
  'id': id,
  's': style,
  'props': props,
  'children': children,
  if (states != 0) 'd': states,
};

Map<String, Object?> relative(Map<String, Object?> tree) {
  var next = 0;
  Object? told(Object? node) {
    if (node is! Map<String, Object?> || node['type'] == null) return node;
    final id = node['id'] as int?;
    final by = id == null ? null : id - next;
    if (id != null) next = id + 1;
    return {
      for (final MapEntry(:key, :value) in node.entries)
        if (key != 'id') key: value,
      if (by != 0) 'id': by,
      if (node['children'] case final List<Object?> children)
        'children': children.map(told).toList(),
    };
  }

  return told(tree)! as Map<String, Object?>;
}

final class CssKit(
  final WidgetTester tester, {
  final Set<VoidCallback>? recent,
}) {
  final workspace = CssWorkspace();
  final reported = <String>[];
  int _opened = 0;
  late final app = AppView(
    workspace,
    page: 'p',
    block: 'b',
    refused: reported.add,
    recent: recent,
  )..open();

  CssViewState get state => tester.state(find.byType(CssOpening));

  List<Map<String, Object?>> asked(String op) => [
    for (final (handler, value) in workspace.sent)
      if (handler == 0)
        if (value case final Map<String, Object?> held when held['op'] == op)
          held,
  ];

  void answer(
    Map<String, Object?> tree,
    List<Object?> styles, {
    Object? timers,
    List<Object?> fonts = const [],
    Map<String, Object?> state = const {},
  }) {
    final question = asked('style').last;
    final around = question['around']! as Map<String, Object?>;
    if (state case {'turn': null}) _opened++;
    arrive(
      jsonEncode({
        ...tree['since'] == null ? relative(tree) : tree,
        'css': {
          'styles': styles,
          'fonts': fonts,
          'version': 1,
          'turn': question['turn'],
          'opened': _opened,
          'timers': timers,
          'containers': around['containers'],
          ...state,
        },
      }).replaceAll('"1e999"', '1e999'),
    );
  }

  void reopen(Map<String, Object?> tree, List<Object?> styles) => answer(
    tree,
    styles,
    state: const {'turn': null, 'containers': <String, Object?>{}},
  );

  void draw(List<Object?> commands) => arrive(
    jsonEncode({
      'type': 'frame',
      'canvas': 0,
      'draw': commands,
      'tree': null,
      'turn': asked('frame').last['turn'],
    }),
  );

  void tell(Map<String, Object?> state) => arrive(
    jsonEncode({
      'type': 'frame',
      'canvas': null,
      'draw': <Object?>[],
      'tree': null,
      'css': state,
    }),
  );

  Iterable<Map<String, Object?>> events(String on) => [
    for (final (_, value) in workspace.sent)
      if (value case {'sent': {'on': final String name}} when name == on)
        value as Map<String, Object?>,
  ];

  void arrive(String text) =>
      workspace.views.add(BridgeAppView(kind: .tree, text: text));

  Future<void> place(
    Brightness brightness, {
    Widget? loading,
    bool shown = true,
    double width = 200,
  }) => tester.pumpWidget(
    MaterialApp(
      theme: liquidTheme(brightness),
      home: Visibility.maintain(
        visible: shown,
        child: Scaffold(
          body: RepaintBoundary(
            key: const Key('page'),
            child: Align(
              alignment: .topLeft,
              child: SizedBox(
                width: width,
                child: Column(
                  children: [
                    const SizedBox(
                      key: Key('header'),
                      height: 40,
                      width: 200,
                      child: ColoredBox(color: Color(0xff00ff00)),
                    ),
                    ListenableBuilder(
                      listenable: app,
                      builder: (_, _) => switch (app.error) {
                        final error? => Text(error, key: const Key('refused')),
                        null => CssView(app: app, loading: loading),
                      },
                    ),
                    const SizedBox(height: 40),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    ),
  );

  Future<void> show(
    Map<String, Object?> tree,
    List<Object?> styles, {
    List<Object?> fonts = const [],
    Map<String, Object?> state = const {},
  }) async {
    await place(.light);
    await tester.pump();
    answer(tree, styles, fonts: fonts, state: state);
    await tester.pump();
    await tester.pump();
  }

  Future<Color> pixel(int x, int y) async {
    final boundary = tester.renderObject<RenderRepaintBoundary>(keyed('page'));
    return (await tester.runAsync(() async {
      final image = await boundary.toImage();
      final bytes = (await image.toByteData(format: .rawRgba))!;
      final at = (y * image.width + x) * 4;
      return Color.fromARGB(
        bytes.getUint8(at + 3),
        bytes.getUint8(at),
        bytes.getUint8(at + 1),
        bytes.getUint8(at + 2),
      );
    }))!;
  }
}
