import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/replica.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/app_view.dart';
import 'package:liquid/src/workspace/css/css_layout.dart';
import 'package:liquid/src/workspace/css/css_view.dart';

final class _Workspace implements LiquidWorkspace {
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
  }) async => '{"files":{}}';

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

final class _Kit {
  _Kit(this.tester);

  final WidgetTester tester;
  final workspace = _Workspace();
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
  }) {
    final turn = asked('style').last['turn'];
    workspace.views.add(
      BridgeAppView(
        kind: BridgeAppViewKind.tree,
        text: jsonEncode({
          ...tree,
          'css': {
            'styles': styles,
            'fonts': <Object?>[],
            'version': 1,
            'turn': turn,
            'timers': timers,
          },
        }),
      ),
    );
  }

  Future<void> show(Map<String, Object?> tree, List<Object?> styles) async {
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
                    CssView(app: app),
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
    answer(tree, styles);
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

void main() {
  setUpAll(() {
    final ending = Platform.isMacOS ? 'dylib' : 'so';
    layoutLibraryPath =
        '${Directory.current.path}/../../target/debug/libliquid_app_layout.$ending';
  });

  testWidgets('no style lets an App draw over the header Liquid owns', (
    tester,
  ) async {
    final kit = _Kit(tester);
    await kit.show(
      el('html', 0, 0, [el('div', 1, 1), el('div', 2, 2), el('div', 3, 3)]),
      [
        {'display': 'block'},
        {'display': 'block', 'height': 50, 'background-color': '#0000ffff'},
        {
          'display': 'block',
          'position': 'fixed',
          'top': -40,
          'left': 0,
          'width': 200,
          'height': 45,
          'z-index': 99999,
          'background-color': '#ff0000ff',
        },
        {
          'display': 'block',
          'position': 'absolute',
          'width': 20,
          'height': 20,
          'top': 0,
          'left': 100,
          'background-color': '#ff0000ff',
          'transform': [
            ['scale', 20, 20, 1],
          ],
          'box-shadow': [
            [0, 0, 0, 60, '#ff0000ff', false],
          ],
          'filter': [
            ['blur', 4],
          ],
        },
      ],
    );
    expect(await kit.pixel(100, 20), const Color(0xff00ff00));
    expect(await kit.pixel(100, 39), const Color(0xff00ff00));
    expect(await kit.pixel(100, 42), const Color(0xffff0000));
    expect(await kit.pixel(100, 95), isNot(const Color(0xffff0000)));
  });

  testWidgets('grid, text and absolute boxes land where CSS puts them', (
    tester,
  ) async {
    final kit = _Kit(tester);
    await kit.show(
      el('html', 0, 0, [
        el('div', 1, 1, [
          el('p', 2, 2, ['one']),
          el('p', 3, 2, ['two']),
          el('b', 4, 3),
        ]),
      ]),
      [
        {'display': 'block', 'font-size': 10, 'line-height': 1},
        {
          'display': 'grid',
          'position': 'relative',
          'padding-left': 10,
          'column-gap': 10,
          'grid-template-columns': [
            {'fr': 1},
            {'fr': 2},
          ],
        },
        {'display': 'block', 'font-size': 10, 'line-height': 1},
        {
          'display': 'block',
          'position': 'absolute',
          'right': 5,
          'bottom': 0,
          'width': [0, 50],
          'height': 4,
        },
      ],
    );
    final all = kit.state.scene.root!.all.toList();
    Rect rect(int id) {
      final box = all.firstWhere((box) => box.id == id);
      return box.global & box.size;
    }

    expect(rect(2), const Rect.fromLTWH(10, 0, 60, 10));
    expect(rect(3), const Rect.fromLTWH(80, 0, 120, 10));
    expect(rect(4), const Rect.fromLTWH(95, 6, 100, 4));
  });

  testWidgets('a press reaches the box under the pointer, transform included', (
    tester,
  ) async {
    final kit = _Kit(tester);
    await kit.show(
      el('html', 0, 0, [
        el('div', 1, 1, [
          el(
            'button',
            2,
            2,
            ['Go'],
            {
              'onClick': {'handler': 7},
            },
            1,
          ),
        ]),
      ]),
      [
        {'display': 'block'},
        {'display': 'block', 'height': 100},
        {
          'display': 'block',
          'width': 40,
          'height': 20,
          'transform': [
            ['translate', 100, 50, 0],
          ],
        },
      ],
    );
    final origin = tester.getTopLeft(find.byType(CssView));
    await tester.tapAt(origin + const Offset(20, 10));
    expect(kit.workspace.sent.where((entry) => entry.$1 == 7), isEmpty);
    await tester.tapAt(origin + const Offset(110, 60));
    final (_, event) = kit.workspace.sent.firstWhere((entry) => entry.$1 == 7);
    expect((event! as Map)['x'], 10);

    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: Offset.zero);
    await mouse.moveTo(origin + const Offset(110, 60));
    await tester.pump();
    final (_, style) = kit.workspace.sent.lastWhere((entry) => entry.$1 == 0);
    expect(((style! as Map)['around'] as Map)['hover'], [2, 1, 0]);
  });

  testWidgets('keyframes run without the worker and stop off the screen', (
    tester,
  ) async {
    final kit = _Kit(tester);
    await kit.show(el('html', 0, 0, [el('div', 1, 1)]), [
      {'display': 'block'},
      {
        'display': 'block',
        'height': 10,
        'animation-name': ['move'],
        'animation-duration': [1],
        'animation-iteration-count': [-1],
        'animation-frames': [
          [
            [
              0,
              {
                'transform': [
                  ['translate', 0, 0, 0],
                ],
              },
              null,
            ],
            [
              1,
              {
                'transform': [
                  ['translate', 100, 0, 0],
                ],
              },
              null,
            ],
          ],
        ],
      },
    ]);
    final before = kit.workspace.sent.length;
    for (var frame = 0; frame < 10; frame++) {
      await tester.pump(const Duration(milliseconds: 50));
    }
    final box = kit.state.scene.root!.children.single;
    final moved = (box.style.list('transform').single! as List)[1] as num;
    expect(moved, inInclusiveRange(40, 60));
    expect(kit.workspace.sent.length, before);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('a layered button inside running text is painted', (
    tester,
  ) async {
    final kit = _Kit(tester);
    await kit.show(
      el('html', 0, 0, [
        el('aside', 1, 1, [
          el('p', 2, 0, ['Best']),
          el('button', 3, 2, ['Pin'], {'disabled': true}),
        ]),
      ]),
      [
        {'display': 'block', 'font-size': 10, 'line-height': 1},
        {
          'display': 'block',
          'font-size': 10,
          'line-height': 1,
          'transform': [
            ['translate', 0, 0, 0],
          ],
        },
        {
          'display': 'inline-block',
          'font-size': 10,
          'line-height': 1,
          'height': 30,
          'width': [0, 100],
          'background-color': '#ff0000ff',
          'opacity': 0.5,
        },
      ],
    );
    final button = kit.state.scene.root!.all.firstWhere((box) => box.id == 3);
    expect(button.size, const Size(200, 30));
    expect(await kit.pixel(180, 65), const Color(0x80800000));
  });

  testWidgets('a background clipped to text fills text around a badge', (
    tester,
  ) async {
    final kit = _Kit(tester);
    await kit.show(
      el('p', 0, 0, [
        'AB',
        el('b', 1, 1, ['C']),
        'DE',
      ]),
      [
        {
          'display': 'block',
          'font-size': 20,
          'line-height': 1,
          'color': '#00000000',
          'background-color': '#ff0000ff',
          'background-clip': ['text'],
        },
        {
          'display': 'inline-block',
          'font-size': 20,
          'line-height': 1,
          'color': '#00000000',
        },
      ],
    );
    final start = kit.state.toScreen(Offset.zero);
    for (final x in [10, 50, 90]) {
      expect(
        await kit.pixel(start.dx.round() + x, start.dy.round() + 10),
        const Color(0xffff0000),
        reason: 'at $x',
      );
    }
  });

  testWidgets('hover styles still arrive while a canvas asks for frames', (
    tester,
  ) async {
    final kit = _Kit(tester);
    final tree = el('html', 0, 0, [
      el('canvas', 1, 0, [], {
        'animate': true,
        'draw': {'canvas': 0},
      }, 1),
    ]);
    const styles = [
      {'display': 'block', 'height': 50},
    ];
    await kit.show(tree, styles);
    final at = tester.getTopLeft(find.byType(CssView)) + const Offset(20, 20);
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: Offset.zero);
    final before = kit.asked('style').length;
    await mouse.moveTo(at);
    await tester.pump();
    expect(kit.asked('style'), hasLength(before + 1));
    final frames = kit.asked('frame');
    kit.workspace.views.add(
      BridgeAppView(
        kind: BridgeAppViewKind.tree,
        text: jsonEncode({
          'type': 'frame',
          'canvas': 0,
          'draw': <Object?>[],
          'tree': null,
          'turn': frames.last['turn'],
        }),
      ),
    );
    await tester.pump(const Duration(milliseconds: 16));
    expect(kit.asked('frame').length, greaterThan(frames.length));
    kit.answer(tree, styles);
    await tester.pump();
    await mouse.moveTo(Offset.zero);
    await tester.pump();
    expect(kit.asked('style'), hasLength(before + 2));
  });

  testWidgets('a screen reader hears the App in reading order', (tester) async {
    final semantics = tester.ensureSemantics();
    final kit = _Kit(tester);
    await kit.show(
      el('main', 0, 0, [
        el('h1', 1, 0, ['Title']),
        el(
          'div',
          2,
          0,
          [
            el('p', 3, 0, ['Inside']),
          ],
          {'tabIndex': 0, 'aria-label': 'Board'},
        ),
        el(
          'button',
          4,
          0,
          ['Go'],
          {
            'onClick': {'handler': 7},
          },
        ),
        el('p', 5, 0, ['After']),
      ]),
      [
        {
          'display': 'block',
          'height': [0, 25],
        },
      ],
    );
    final heard = tester.semantics
        .simulatedAccessibilityTraversal(
          startNode: find.semantics.byLabel('Title'),
        )
        .map((node) => node.label);
    expect(heard, ['Title', 'Board', 'Inside', 'Go', 'After']);
    semantics.dispose();
  });
}
