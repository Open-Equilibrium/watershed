import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart' hide same;
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/css/css_box.dart';
import 'package:liquid/src/workspace/css/css_value.dart';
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

  testWidgets('grid, text and absolute boxes land where CSS puts them', (
    tester,
  ) async {
    final kit = CssKit(tester);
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

  testWidgets('a layered button inside running text is painted', (
    tester,
  ) async {
    final kit = CssKit(tester);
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
    final kit = CssKit(tester);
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
    final start = tester.getTopLeft(find.byType(CssView));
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

  testWidgets('a screen reader hears the App in reading order', (tester) async {
    final semantics = tester.ensureSemantics();
    final kit = CssKit(tester);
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

  testWidgets('a part that its line cuts away is reached inside its text', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final kit = CssKit(tester);
    var id = 1;
    Map<String, Object?> cut(int style, String name) => el('p', id++, style, [
      'some words ' * 9,
      el('button', id++, 3, const [], {
        'aria-label': name,
        'onClick': {'handler': 7},
      }),
      el('input', id++, 3, const [], {'aria-label': '$name field'}),
    ]);
    await kit.show(el('main', 0, 0, [cut(1, 'Clamped'), cut(2, 'Shortened')]), [
      {'display': 'block'},
      {'display': 'block', 'width': 90, 'line-clamp': 2},
      {
        'display': 'block',
        'width': 90,
        'white-space': 'nowrap',
        'overflow-x': 'hidden',
        'overflow-y': 'hidden',
        'text-overflow': 'ellipsis',
      },
      {'display': 'inline-block', 'width': 30, 'height': 12},
    ]);
    final texts = kit.state.scene.root!.children;
    for (final (at, name) in ['Clamped', 'Shortened'].indexed) {
      final around = texts[at].global & texts[at].size;
      for (final label in [name, '$name field']) {
        final found = find.bySemanticsLabel(label);
        final rect = tester
            .getRect(found.first)
            .shift(-tester.getTopLeft(find.byType(CssView)));
        expect(around.expandToInclude(rect), around, reason: label);
      }
    }
    final reached = <Object?>[];
    for (var at = 0; at < 4; at++) {
      await tester.sendKeyEvent(.tab);
      await tester.pump();
      reached.add(kit.state.input.states['focus']);
    }
    expect(reached, [2, 3, 5, 6]);
    semantics.dispose();
  });

  for (final modal in [false, true]) {
    testWidgets(
      'the keyboard stops where Chromium does${modal ? ' in a dialog' : ''}',
      (tester) async {
        final kit = CssKit(tester);
        Json made({bool more = false}) {
          var id = 0;
          Json part(
            String type,
            String name, {
            int style = 0,
            Json props = const {},
            List<Object?> children = const [],
          }) => {
            'type': type,
            's': style,
            'props': {'key': name, 'title': name, ...props},
            'children': children,
          };
          Json at(String type, String name, int turn) =>
              part(type, name, props: {'tabIndex': turn});
          const off = {'disabled': true};
          final rows = [
            if (more) part('button', 'new'),
            part('button', 'a'),
            at('button', 'b', 2),
            at('input', 'c', 1),
            at('button', 'd', -1),
            at('input', 'dd', -1),
            part('button', 'e', props: off),
            part('input', 'f', props: off),
            part('input', 'ft', props: {...off, 'type': 'checkbox'}),
            part('input', 'fr', props: {...off, 'type': 'range'}),
            part('select', 'fs', props: off),
            part('button', 'g', style: 1),
            part('input', 'gg', style: 1),
            part('button', 'h', style: 2),
            part('input', 'hh', style: 2),
            part('input', 'ht', style: 2, props: {'type': 'checkbox'}),
            part(
              'div',
              'under',
              style: 2,
              children: [part('button', 'i', style: 3)],
            ),
            part('button', 'j', style: 4),
            part('div', 'none', style: 1, children: [part('button', 'k')]),
            at('div', 'o', 0),
            at('div', 'q', 1),
            part('a', 'r', props: {'href': '#x'}),
            part('a', 's'),
            part('input', 't', props: {'type': 'checkbox'}),
            part('select', 'u'),
            part('textarea', 'v'),
            part('button', 'w'),
          ];
          final layer = part(
            'dialog',
            'layer',
            props: {'modal': 1},
            children: rows,
          );
          Object? numbered(Object? node) {
            final held = node! as Json;
            return {
              ...held,
              'id': id++,
              'children': (held['children']! as List).map(numbered).toList(),
            };
          }

          final all = modal ? [layer] : rows;
          return numbered(part('main', 'main', children: all))! as Json;
        }

        const shown = {'width': 20, 'height': 12};
        const open = {...shown, 'display': 'inline-block'};
        const styles = [
          open,
          {...shown, 'display': 'none'},
          {...open, 'visibility': 'hidden'},
          {...open, 'visibility': 'visible'},
          {...open, 'opacity': 0},
        ];
        await kit.show(made(), styles);
        final input = kit.state.input;
        Box named(String name) => kit.state.scene.root!.all.firstWhere(
          (box) => box.props['title'] == name,
        );
        String at() => [
          for (final box in kit.state.scene.root!.all)
            if (box.id != null && input.focusOf(box).hasPrimaryFocus)
              '${box.props['title']}',
        ].join();
        Future<String> tab({bool back = false}) async {
          if (back) await tester.sendKeyDownEvent(.shiftLeft);
          await tester.sendKeyEvent(.tab);
          if (back) await tester.sendKeyUpEvent(.shiftLeft);
          await tester.pump();
          return at();
        }

        Future<String> from(String name, {bool back = false}) async {
          input.focusOf(named(name)).requestFocus();
          await tester.pump();
          expect(at(), name);
          return tab(back: back);
        }

        Future<List<String>> way(int many, {bool back = false}) async => [
          for (var turn = 0; turn < many; turn++) await tab(back: back),
        ];

        expect(await from('c'), 'q');
        expect(await way(10), 'b a i j o r t u v w'.split(' '));
        expect(await way(9, back: true), 'v u t r o j i a b'.split(' '));
        for (final (name, next, before) in [
          ('d', 'i', 'c'),
          ('dd', 'i', 'c'),
          ('a', 'i', 'b'),
        ]) {
          expect(await from(name), next, reason: name);
          expect(await from(name, back: true), before, reason: name);
        }
        for (final off in ['e', 'f', 'ft', 'fr', 'fs', 'h', 'hh', 'ht']) {
          final box = named(off);
          expect(input.focusable(box), false, reason: off);
          input.focusOf(box).requestFocus();
          await tester.pump();
          expect(at(), isNot(off));
        }
        input.focusOf(named('a')).requestFocus();
        await tester.pump();
        kit.answer(made(more: true), styles);
        await tester.pump();
        expect(at(), 'a');
        expect(await way(3), ['i', 'j', 'o']);
        expect(await from('new'), 'a');
        expect(await from('new', back: true), 'b');
        if (modal) {
          expect(await from('w'), 'c');
          expect(await from('c', back: true), 'w');
        }
        await tester.pumpWidget(const SizedBox());
      },
    );
  }

  testWidgets('the keyboard goes through the App in its own order', (
    tester,
  ) async {
    final kit = CssKit(tester);
    await kit.show(
      el('main', 0, 0, [
        el('button', 1, 1, const [], const {'aria-label': 'Last seen'}),
        el('input', 2, 2),
        el('button', 3, 2, const [], const {'aria-label': 'First seen'}),
      ]),
      [
        {'display': 'flex'},
        {'display': 'block', 'width': 30, 'height': 12, 'order': 1},
        {'display': 'block', 'width': 30, 'height': 12},
      ],
    );
    final reached = <Object?>[];
    for (var at = 0; at < 3; at++) {
      await tester.sendKeyEvent(.tab);
      await tester.pump();
      reached.add(kit.state.input.states['focus']);
    }
    expect(reached, [1, 2, 3]);
  });

  testWidgets('a screen reader hears a table with its columns', (tester) async {
    final semantics = tester.ensureSemantics();
    final kit = CssKit(tester);
    var id = 0;
    Map<String, Object?> node(
      String tag,
      int style,
      List<Object?> children, [
      Map<String, Object?> props = const {},
    ]) => el(tag, id++, style, children, props);
    Map<String, Object?> cell(String text) => node('td', 4, [text]);
    Map<String, Object?> row(List<Object?> cells) => node('tr', 3, cells);
    Map<String, Object?> table([Map<String, Object?> props = const {}]) =>
        node('table', 1, [
          node('caption', 5, ['People']),
          node('tbody', 2, [
            row([
              node('th', 4, ['Name']),
              node('th', 4, ['Age']),
              node('th', 4, []),
            ]),
            row([
              node('th', 4, ['Ada']),
              cell('36'),
              node('td', 4, [
                node(
                  'button',
                  0,
                  ['Drop'],
                  {
                    'onClick': {'handler': 7},
                  },
                ),
              ]),
            ]),
          ]),
        ], props);
    await kit.show(
      el('main', id++, 0, [
        table(),
        table({'role': 'presentation'}),
      ]),
      [
        for (final display in [
          'block',
          'table',
          'table-row-group',
          'table-row',
          'table-cell',
          'table-caption',
        ])
          {'display': display},
      ],
    );
    final heard = tester.semantics.simulatedAccessibilityTraversal().map(
      (node) => node.label,
    );
    expect(heard, [
      'table, 2 rows, 3 columns',
      ...['People', 'Name', 'Age', 'Ada', 'Age, 36', 'Drop'],
      ...['People', 'Name', 'Age', 'Ada', '36', 'Drop'],
    ]);
    semantics.dispose();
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
