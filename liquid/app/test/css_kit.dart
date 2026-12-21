import 'dart:async';
import 'dart:convert';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/replica.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/app_view.dart';
import 'package:liquid/src/workspace/css/css_view.dart';

final class CssWorkspace implements LiquidWorkspace {
  final files = <String, String>{};
  final sent = <(int, Object?)>[];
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
  }) async => sent.add((handlerId, jsonDecode(value)));

  @override
  Future<void> confirmAppView({
    required int view,
    required int applied,
  }) async {}

  @override
  Future<void> closeAppView({required int view}) async {}

  @override
  Future<String> appFiles({
    required String page,
    required String block,
  }) async => jsonEncode({'files': files});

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

final class CssKit {
  CssKit(this.tester);

  final WidgetTester tester;
  final workspace = CssWorkspace();
  late final app = AppView(workspace, page: 'p', block: 'b', refused: (_) {})
    ..open();

  CssViewState get state => tester.state(find.byType(CssView));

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
  }) {
    final turn = asked('style').last['turn'];
    arrive(
      jsonEncode({
        ...tree,
        'css': {
          'styles': styles,
          'fonts': fonts,
          'version': 1,
          'turn': turn,
          'timers': timers,
        },
      }),
    );
  }

  void draw(List<Object?> commands) => arrive(
    jsonEncode({
      'type': 'frame',
      'canvas': 0,
      'draw': commands,
      'tree': null,
      'turn': asked('frame').last['turn'],
    }),
  );

  void arrive(String text) => workspace.views.add(
    BridgeAppView(kind: BridgeAppViewKind.tree, text: text),
  );

  Future<void> show(
    Map<String, Object?> tree,
    List<Object?> styles, {
    List<Object?> fonts = const [],
  }) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(Brightness.light),
        home: Scaffold(
          body: RepaintBoundary(
            key: const Key('page'),
            child: Align(
              alignment: Alignment.topLeft,
              child: SizedBox(
                width: 200,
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
                        null => CssView(app: app),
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
    );
    await tester.pump();
    answer(tree, styles, fonts: fonts);
    await tester.pump();
    await tester.pump();
  }

  Future<Color> pixel(int x, int y) async {
    final boundary = tester.renderObject<RenderRepaintBoundary>(
      find.byKey(const Key('page')),
    );
    return (await tester.runAsync(() async {
      final image = await boundary.toImage();
      final bytes = (await image.toByteData(
        format: ui.ImageByteFormat.rawRgba,
      ))!;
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
