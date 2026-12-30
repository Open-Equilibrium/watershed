import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart' hide same;
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/css/css_view.dart';

import 'css_kit.dart';

void main() {
  testWidgets('no style lets an App draw over the header Liquid owns', (
    tester,
  ) async {
    final kit = CssKit(tester);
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

  testWidgets('an App whose change cannot be read fails and shows again', (
    tester,
  ) async {
    final kit = CssKit(tester);
    const styles = [
      {'display': 'block'},
    ];
    Map<String, Object?> page(int sent, String word) => {
      ...el('html', 0, 0, [word]),
      'sent': sent,
    };
    await kit.show(page(1, 'one'), styles);
    final broken = <Map<String, Object?>>[
      {'since': 7, 'root': null},
      {
        'since': 1,
        'root': el('html', 0, 0, [
          {
            'same': [0, 9],
          },
        ]),
      },
      {
        'since': 1,
        'root': el('html', 0, 0, [
          {...el('p', 1, 0), 'from': 4},
        ]),
      },
    ];
    for (final change in broken) {
      kit.answer({...change, 'sent': 2}, const []);
      await tester.pump();
      expect(find.byKey(const Key('refused')), findsOneWidget);
      expect(kit.app.tree, isNull);
      kit.arrive('5');
      kit.arrive('{');
      await tester.pump();
      expect(kit.app.error, startsWith('Liquid cannot draw this App'));
      kit.answer(page(1, 'two'), styles);
      await tester.pump();
      await tester.pump();
      expect(kit.app.error, isNull);
      expect(find.byType(CssView), findsOneWidget);
    }
  });

  testWidgets('a press reaches the box under the pointer, transform included', (
    tester,
  ) async {
    final kit = CssKit(tester);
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

    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: .zero);
    await mouse.moveTo(origin + const Offset(110, 60));
    await tester.pump();
    final (_, style) = kit.workspace.sent.lastWhere((entry) => entry.$1 == 0);
    expect(((style! as Map)['around'] as Map)['hover'], [2, 1, 0]);
  });

  testWidgets('keyframes run without the worker and stop off the screen', (
    tester,
  ) async {
    final kit = CssKit(tester);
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

  testWidgets('hover styles still arrive while a canvas asks for frames', (
    tester,
  ) async {
    final kit = CssKit(tester);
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
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: .zero);
    final before = kit.asked('style').length;
    await mouse.moveTo(at);
    await tester.pump();
    expect(kit.asked('style'), hasLength(before + 1));
    final frames = kit.asked('frame');
    kit.draw(const []);
    await tester.pump(const Duration(milliseconds: 16));
    expect(kit.asked('frame').length, greaterThan(frames.length));
    kit.answer(tree, styles);
    await tester.pump();
    await mouse.moveTo(.zero);
    await tester.pump();
    expect(kit.asked('style'), hasLength(before + 2));
  });

  testWidgets('a full height is the part of the page the App can fill', (
    tester,
  ) async {
    final kit = CssKit(tester);
    Future<void> page(double height) => tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        home: Align(
          alignment: .topLeft,
          child: SizedBox(
            width: 200,
            height: height,
            child: CssView(app: kit.app, height: height - 30),
          ),
        ),
      ),
    );
    List<Object?> heights() => [
      for (final asked in kit.asked('style'))
        (asked['around']! as Map)['height'],
    ];

    await page(400);
    await tester.pump();
    expect(heights(), [370]);

    kit.answer(el('html', 0, 0), [
      {'display': 'block'},
    ]);
    await page(300);
    await tester.pump();
    expect(heights(), [370, 270]);
  });

  testWidgets('a press goes to the side of a cube that faces the reader', (
    tester,
  ) async {
    final kit = CssKit(tester);
    Map<String, Object?> side(int angle) => {
      'display': 'block',
      'position': 'absolute',
      'top': 0,
      'left': 0,
      'width': 100,
      'height': 100,
      'transform': [
        ['rotate', 0, 1, 0, angle],
        ['translate', 0, 0, 50],
      ],
    };
    await kit.show(
      el('html', 0, 0, [
        el('div', 1, 1, [
          el('button', 2, 2, const [], {
            'onClick': {'handler': 7},
          }),
          el('button', 3, 3, const [], {
            'onClick': {'handler': 8},
          }),
        ]),
      ]),
      [
        {'display': 'block'},
        {
          'display': 'block',
          'position': 'relative',
          'width': 100,
          'height': 100,
          'transform-style': 'preserve-3d',
        },
        side(0),
        side(180),
      ],
    );
    await tester.tapAt(
      tester.getTopLeft(find.byType(CssView)) + const Offset(50, 50),
    );
    await tester.pump();
    expect(
      [
        for (final (handler, _) in kit.workspace.sent)
          if (handler > 0) handler,
      ],
      [7],
    );
  });

  for (final (name, cut) in <(String, Map<String, Object?>)>[
    ('a clamp', {'line-clamp': 1}),
    ('an ellipsis', {'white-space': 'nowrap', 'text-overflow': 'ellipsis'}),
  ]) {
    testWidgets('what $name cuts away is not drawn or pressed', (tester) async {
      const red = {'width': 40, 'height': 12, 'background-color': '#ff0000ff'};
      final kit = CssKit(tester);
      Map<String, Object?> row(
        int id,
        int style, [
        List<Object?> inside = const [],
      ]) => el('p', id, 1, [
        'some words here ',
        el('b', id + 1, style, inside, {
          'onClick': {'handler': 7},
        }),
      ]);
      await kit.show(
        el('main', 0, 0, [
          row(1, 2),
          row(3, 3, ['words']),
          row(5, 2, [el('i', 7, 4)]),
          row(8, 5),
        ]),
        [
          {'display': 'block'},
          {
            'display': 'block',
            'width': 100,
            'height': 20,
            'color': '#ffffffff',
            'background-color': '#ffffffff',
            'overflow-x': 'hidden',
            'overflow-y': 'hidden',
            ...cut,
          },
          {'display': 'inline-block', ...red},
          {'display': 'inline', 'position': 'relative', ...red},
          {'display': 'block', 'position': 'relative', ...red},
          {'display': 'inline-block', 'position': 'relative', ...red},
        ],
      );
      expect(tester.takeException(), isNull);
      for (var row = 0; row < 4; row++) {
        final at = Offset(3, 40 + row * 20 + 4);
        expect(
          await kit.pixel(at.dx.toInt(), at.dy.toInt()),
          const Color(0xffffffff),
          reason: 'row $row',
        );
        await tester.tapAt(at);
        await tester.pump();
      }
      expect(kit.workspace.sent.where((sent) => sent.$1 == 7), isEmpty);
    });
  }
}
