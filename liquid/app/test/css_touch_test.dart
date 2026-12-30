import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_box.dart';
import 'package:liquid/src/workspace/css/css_view.dart';

import 'css_kit.dart';
import 'steps_kit.dart';

const _heard = [
  'onPointerEnter',
  'onPointerDown',
  'onPointerMove',
  'onPointerUp',
  'onPointerCancel',
  'onPointerLeave',
  'onClick',
];

final class _Hand(final WidgetTester tester) {
  this : kit = CssKit(tester);

  final CssKit kit;
  final page = ScrollController(initialScrollOffset: 50);

  Box get box => kit.state.scene.root!.children.single;

  Future<void> show(
    Map<String, Object?> style, {
    String tag = 'div',
    Map<String, Object?> props = const {},
    Map<String, Object?> outer = const {},
    Map<String, Object?>? inner,
  }) async {
    addTearDown(page.dispose);
    await showAlone(
      tester,
      Align(
        alignment: .topLeft,
        child: SizedBox(
          width: 300,
          height: 300,
          child: Material(
            child: SingleChildScrollView(
              controller: page,
              child: Column(
                children: [
                  const SizedBox(height: 100),
                  CssView(app: kit.app),
                  const SizedBox(height: 1500),
                ],
              ),
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    kit.answer(
      el(
        'main',
        0,
        0,
        [
          el(tag, 1, 1, [if (inner != null) el('div', 2, 2)], props),
        ],
        {
          for (final (at, name) in _heard.indexed) name: {'handler': at + 3},
        },
      ),
      [
        {'display': 'block', ...outer},
        {'display': 'block', 'height': 150, ...style},
        {'display': 'block', ...?inner},
      ],
    );
    await tester.pump();
    await tester.pump();
  }

  String get said => [
    for (final (handler, value) in kit.workspace.sent)
      if (value case {'sent': {'on': final String on}} when handler > 0)
        on.replaceFirst('on', '').replaceFirst('Pointer', ''),
  ].join(' ');

  Future<List<int>> drag(List<Offset> steps, {bool rests = true}) async {
    final from =
        tester.getTopLeft(find.byType(CssView)) + const Offset(150, 70);
    final finger = await tester.startGesture(from);
    var time = Duration.zero;
    for (final step in steps) {
      time += const Duration(milliseconds: 16);
      await finger.moveBy(step, timeStamp: time);
      await tester.pump();
    }
    final seen = [
      for (final at in [box.scroll.dx, box.scroll.dy, page.offset]) at.round(),
    ];
    await finger.up(timeStamp: time + Duration(seconds: rests ? 1 : 0));
    await tester.pumpAndSettle();
    return seen;
  }
}

List<Offset> _steps(double dx, double dy, [int count = 4]) =>
    .filled(count, Offset(dx, dy));

const _scroller = {'overflow-x': 'auto', 'overflow-y': 'auto'};
const _wide = {'width': 900, 'height': 900};

void main() {
  testWidgets('a finger scrolls the page and takes the pointer from the App', (
    tester,
  ) async {
    final hand = _Hand(tester);
    await hand.show({});
    expect(await hand.drag(_steps(0, -10)), [0, 0, 75]);
    expect(hand.said, 'Enter Down Move Move Cancel Leave');
  });

  const up = Offset(0, -40), down = Offset(0, 40), left = Offset(-40, 0);
  for (final (action, moved) in [
    ('auto', [75, 25, 50]),
    ('manipulation', [75, 25, 50]),
    ('none', [50, 50, 50]),
    ('pinch-zoom', [50, 50, 50]),
    ('pan-x', [50, 50, 50]),
    ('pan-y', [75, 25, 50]),
    ('pan-up', [50, 25, 50]),
    ('pan-left pan-down', [75, 50, 50]),
  ]) {
    testWidgets('touch-action: $action lets the page move as in Chromium', (
      tester,
    ) async {
      final hand = _Hand(tester);
      await hand.show({'touch-action': action});
      final seen = <int>[];
      for (final way in [up, down, left]) {
        hand.page.jumpTo(50);
        seen.add((await hand.drag([way])).last);
      }
      expect(seen, moved);
    });
  }

  for (final (name, from, steps, to) in [
    ('along one way', (200.0, 200.0), _steps(0, -10), [200, 225, 50]),
    ('nearly along it', (200.0, 200.0), _steps(-5, -10, 6), [200, 247, 50]),
    ('freely', (200.0, 200.0), _steps(-9, -10, 5), [235, 239, 50]),
    (
      'after a small bend',
      (200.0, 200.0),
      [..._steps(0, -10, 3), ..._steps(-6, 0, 5)],
      [200, 215, 50],
    ),
    ('to its end', (200.0, 740.0), _steps(0, -10), [200, 750, 50]),
    (
      'the page at its end and back',
      (200.0, 750.0),
      [..._steps(0, -10, 3), ..._steps(0, 20, 2)],
      [200, 750, 25],
    ),
  ]) {
    testWidgets('a finger scrolls an area $name', (tester) async {
      final hand = _Hand(tester);
      await hand.show(_scroller, inner: _wide);
      hand.box.scroll = Offset(from.$1, from.$2);
      expect(await hand.drag(steps), to);
    });
  }
}
