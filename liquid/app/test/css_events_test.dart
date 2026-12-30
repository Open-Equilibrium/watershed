import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_limits.dart';
import 'package:liquid/src/workspace/css/css_value.dart';
import 'package:liquid/src/workspace/css/css_view.dart';

import 'css_kit.dart';

const _block = {'display': 'block', 'font-size': 10, 'line-height': 1};

Map<String, Object?> _on(Map<String, int> handlers) => {
  for (final MapEntry(key: name, value: id) in handlers.entries)
    name: {'handler': id},
};

Offset _at(WidgetTester tester, double x, double y) =>
    tester.getTopLeft(find.byType(CssView)) + Offset(x, y);

Map<String, Object?> _sent(Map<String, Object?> event) =>
    event['sent']! as Map<String, Object?>;

const _draft = {'text': 'draft'};

typedef _Ends = Future<void> Function();

typedef _Begins = Future<_Ends?> Function(CssKit kit, _Ends answers);

final _begun = <String, ({bool waits, _Begins begins})>{
  'a held press': (
    waits: true,
    begins: (kit, _) async {
      final at = _at(kit.tester, 150, 30);
      return (await kit.tester.startGesture(at, kind: .mouse)).up;
    },
  ),
  'a scroll before the answer': (
    waits: true,
    begins: (kit, _) async {
      final at = _at(kit.tester, 5, 80);
      final finger = await kit.tester.startGesture(at);
      await finger.moveBy(const Offset(0, -30));
      await finger.moveBy(const Offset(0, -10));
      return finger.up;
    },
  ),
  'a paste that waits for the clipboard': (waits: false, begins: _pasted),
  'a paste the App let pass': (waits: false, begins: _pasted),
  'a running glide': (
    waits: false,
    begins: (kit, _) async {
      final box = kit.state.scene.root!.children[2];
      kit.state.input.scrolls.to(box, null, 300, smooth: true);
      await kit.tester.pump();
      await kit.tester.pump(const Duration(milliseconds: 50));
      return null;
    },
  ),
};

Future<_Ends?> _pasted(CssKit kit, _Ends answers) async {
  Actions.invoke(
    kit.tester.element(find.byType(EditableText)),
    const PasteTextIntent(SelectionChangedCause.keyboard),
  );
  await kit.tester.pump();
  return answers;
}

void main() {
  for (final (name, from, to, focus) in const [
    ('shows', 0, 0, 3),
    ('replaces the old one', 1, 0, 3),
    ('hides again', 0, 2, 2),
    ('loses to another', 0, 0, 4),
  ]) {
    testWidgets('no key counts while Tab waits for a field that $name', (
      tester,
    ) async {
      final kit = CssKit(tester);
      Map<String, Object?> tree(int from, int to) => el('div', 1, 0, [
        for (final (id, tag, style) in [
          (2, 'button', from),
          (3, 'input', to),
          (4, 'button', 0),
        ])
          el(tag, id, style, [], {
            'key': '$id',
            ..._on({'onKeyDown': id, 'onKeyUp': id, 'onClick': id}),
          }),
      ]);
      const styles = [
        {'display': 'block', 'height': 20},
        {'display': 'none'},
        {'display': 'block', 'height': 20, 'visibility': 'hidden'},
      ];
      await kit.show(tree(0, 1), styles);
      FocusNode node(int id) => kit.state.input.focusOf(
        kit.state.scene.root!.all.singleWhere((box) => box.id == id),
      );
      List<Object?> told(String key) => [
        for (final (_, value) in kit.workspace.sent)
          if (value case {'key': final said} when said == key) key,
      ];
      node(2).requestFocus();
      await tester.pump();
      await tester.sendKeyEvent(.tab);
      final seq = _sent(kit.events('onKeyDown').last)['seq'];
      kit.answer(tree(from, 0), styles, state: {'heard': seq});
      await tester.sendKeyDownEvent(.enter);
      if (to != 0) kit.answer(tree(from, to), styles);
      if (focus == 4) node(4).requestFocus();
      await tester.pump();
      await tester.pump();
      await tester.sendKeyUpEvent(.enter);
      expect(node(focus).hasPrimaryFocus, isTrue);
      expect([...told('Enter'), ...kit.events('onClick')], isEmpty);
      await tester.sendKeyEvent(.keyX);
      expect(told('x'), hasLength(2));
    });
  }

  testWidgets('a press climbs to every listener with its place in each', (
    tester,
  ) async {
    final kit = CssKit(tester);
    await kit.show(
      el('html', 0, 0, [
        el('form', 1, 1, [
          el('button', 2, 1, ['Go'], _on({'onClick': 7})),
        ], _on({'onClick': 8})),
      ]),
      [
        _block,
        {..._block, 'padding-left': 10, 'height': 20},
      ],
    );
    await tester.tapAt(_at(tester, 25, 5));
    final press = kit.events('onClick').single;
    expect((press['x'], press['clientX']), (15, 25));
    expect(_sent(press), containsPair('target', 2));
    expect(_sent(press)['path'], [
      [8, 25, 5, 200, 20],
    ]);
    expect(_sent(press)['then'], isEmpty);
  });

  testWidgets('keys reach the focused element one by one and climb from it', (
    tester,
  ) async {
    final kit = CssKit(tester);
    await kit.show(
      el(
        'main',
        0,
        0,
        [
          el('div', 1, 1, [], {
            'tabIndex': 0,
            ..._on({'onKeyDown': 5}),
          }),
        ],
        {
          'tabIndex': 0,
          ..._on({'onKeyDown': 6}),
        },
      ),
      [
        {..._block, 'height': 40},
        {..._block, 'height': 20},
      ],
    );
    await tester.tapAt(_at(tester, 5, 5));
    await tester.pump();
    for (final key in [
      LogicalKeyboardKey.arrowUp,
      LogicalKeyboardKey.keyA,
      LogicalKeyboardKey.arrowUp,
    ]) {
      await tester.sendKeyEvent(key);
    }
    final keys = kit.events('onKeyDown').toList();
    expect(
      [for (final key in keys) (key['key'], key['code'])],
      [('ArrowUp', 'ArrowUp'), ('a', 'KeyA'), ('ArrowUp', 'ArrowUp')],
    );
    expect([for (final key in keys) _sent(key)['seq']], [1, 2, 3]);
    expect(_sent(keys.first)['path'], [
      [6],
    ]);
  });

  for (final MapEntry(key: name, value: (:waits, :begins)) in _begun.entries) {
    testWidgets('$name in an App never reaches the one that took its place', (
      tester,
    ) async {
      final copied = Completer<Object?>();
      final defaults = name == 'a paste the App let pass';
      var reads = 0;
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        (call) async => switch (call.method) {
          'Clipboard.getData' when defaults && reads++ == 0 => _draft,
          'Clipboard.getData' => await copied.future,
          _ => null,
        },
      );
      final kit = CssKit(tester);
      Json page(int handler) => el('html', 0, 0, [
        el('input', 1, 1, [], {
          'value': '',
          ..._on({'onInput': handler, if (defaults) 'onPaste': handler}),
        }),
        el('button', 2, 1, ['Go'], _on({'onClick': handler})),
        el('div', 3, 2, [el('p', 4, 3)], _on({'onScroll': handler})),
      ]);
      const styles = [
        _block,
        {..._block, 'width': 200, 'height': 20},
        {..._block, 'height': 50, 'overflow-y': 'auto'},
        {..._block, 'height': 400},
      ];
      List<int> heard() => [
        for (final (handler, value) in kit.workspace.sent)
          if (value case {'sent': _, 'opened': 1}) handler,
      ];
      await kit.show(page(6), styles);
      await tester.tap(find.byType(TextField));
      await tester.pump();
      Future<_Ends?> begun() => begins(kit, () async {
        copied.complete(_draft);
        await tester.pump();
      });
      var ends = waits ? null : await begun();
      kit.reopen(page(8), styles);
      await tester.pump();
      if (waits) ends = await begun();
      kit.answer(page(8), styles);
      await tester.pump();
      await ends?.call();
      await tester.pump(const Duration(seconds: 1));
      expect(heard(), isEmpty);
      final typed = tester.widget<TextField>(find.byType(TextField));
      expect(typed.controller!.text, '');
      await tester.enterText(find.byType(TextField), 'Run');
      expect(heard(), [8]);
    });
  }

  testWidgets('an App stays as it was last seen until its next picture', (
    tester,
  ) async {
    final kit = CssKit(tester);
    List<Object?> tall(double height) => [
      {..._block, 'height': height},
    ];
    double height() => tester.getSize(find.byType(CssView)).height;
    await kit.show(el('html', 0, 0), tall(30));
    kit.reopen(el('html', 0, 0), tall(170));
    await tester.pump();
    kit.answer(el('html', 0, 0), tall(170));
    kit.reopen(el('html', 0, 0), tall(90));
    await tester.pump();
    expect(height(), 30);
    kit.answer(el('html', 0, 0), tall(90));
    await tester.pump();
    expect(height(), 90);
  });

  testWidgets('an App that opens again before its first picture is asked '
      'for it again', (tester) async {
    final kit = CssKit(tester);
    await kit.place(.light);
    await tester.pump();
    final asked = kit.asked('style').length;
    for (final more in [0, 1]) {
      kit.reopen(el('html', 0, 0), const [_block]);
      await tester.pump();
      expect(kit.asked('style'), hasLength(asked + more));
    }
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('a mouse press is held only while an element captures it', (
    tester,
  ) async {
    final kit = CssKit(tester);
    final tree = el('html', 0, 0, [
      el('div', 1, 1, [], {
        'ref': 4,
        ..._on({'onPointerMove': 5, 'onPointerUp': 6}),
      }),
    ]);
    final styles = [
      {..._block, 'height': 60},
      {..._block, 'height': 20},
    ];
    await kit.show(tree, styles);
    final mouse = await tester.startGesture(_at(tester, 5, 5), kind: .mouse);
    await tester.pump();
    await mouse.moveTo(_at(tester, 5, 50));
    await tester.pump();
    expect(kit.events('onPointerMove'), isEmpty);
    kit.tell({
      'asks': [
        [1, 4, 'capture'],
      ],
    });
    await tester.pump();
    await mouse.moveTo(_at(tester, 9, 50));
    await tester.pump();
    final move = kit.events('onPointerMove').single;
    expect((move['x'], move['y'], move['buttons']), (9, 50, 1));
    await mouse.up();
    expect(kit.events('onPointerUp'), hasLength(1));
    await mouse.moveTo(_at(tester, 12, 50));
    await tester.pump();
    expect(kit.events('onPointerMove'), hasLength(1));
  });

  testWidgets('a wheel that the App refuses scrolls nothing', (tester) async {
    final kit = CssKit(tester);
    await kit.show(
      el('html', 0, 0, [
        el('div', 1, 1, [el('p', 2, 2)], _on({'onWheel': 5})),
      ]),
      [
        _block,
        {..._block, 'height': 50, 'overflow-y': 'auto', 'overflow-x': 'auto'},
        {..._block, 'height': 300},
      ],
    );
    final box = kit.state.scene.root!.children.single;
    final mouse = TestPointer(1, .mouse);
    mouse.hover(_at(tester, 5, 5));
    Future<void> wheel({required bool refused}) async {
      await tester.sendEventToBinding(mouse.scroll(const Offset(0, 30)));
      final seq = _sent(kit.events('onWheel').last)['seq'];
      expect(kit.events('onWheel').last['deltaY'], 30);
      kit.tell({
        'heard': seq,
        'held': [if (refused) seq],
      });
      await tester.pump();
    }

    await wheel(refused: true);
    expect(box.scroll.dy, 0);
    await wheel(refused: false);
    expect(box.scroll.dy, 30);
  });

  testWidgets('a timer fires once or again and ends with its App', (
    tester,
  ) async {
    final kit = CssKit(tester);
    const styles = [_block];
    await kit.show(el('p', 0, 0), styles);
    List<int> fired() => [
      for (final (id, _) in kit.workspace.sent)
        if (id != 0) id,
    ];
    kit.tell({
      'timers': [
        [3, 100],
        [4, 60, 1],
      ],
    });
    await tester.pump(const Duration(milliseconds: 70));
    kit.tell({
      'timers': [
        [3, 100],
        [4, 60, 1],
      ],
    });
    await tester.pump(const Duration(milliseconds: 200));
    expect(fired().where((id) => id == 4), hasLength(1));
    expect(fired().where((id) => id == 3).length, greaterThanOrEqualTo(1));
    final before = fired().length;
    kit.tell({'timers': <Object?>[]});
    await tester.pump(const Duration(seconds: 1));
    expect(fired(), hasLength(before));
  });

  testWidgets('an App behind another area stands still until it is back', (
    tester,
  ) async {
    final kit = CssKit(tester);
    await kit.show(
      el('html', 0, 0, [
        el('canvas', 1, 0, [], {
          'draw': {'canvas': 0},
        }),
      ]),
      const [
        {..._block, 'height': 50},
      ],
      state: {
        'animate': true,
        'timers': [
          [3, 100],
        ],
      },
    );
    kit.draw(const []);
    Future<int> heard() async {
      final before = kit.workspace.sent.length;
      for (var turn = 0; turn < 5; turn++) {
        await tester.pump(const Duration(milliseconds: 100));
      }
      return kit.workspace.sent.length - before;
    }

    expect(await heard(), greaterThan(0));
    await kit.place(.light, shown: false);
    await tester.pump();
    expect(await heard(), 0);
    await kit.place(.light);
    expect(await heard(), greaterThan(0));
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('a canvas is drawn again when the theme changes', (tester) async {
    final kit = CssKit(tester);
    final tree = el('html', 0, 0, [
      el('canvas', 1, 0, [], {
        'draw': {'canvas': 0},
      }),
    ]);
    const styles = [
      {..._block, 'height': 50},
    ];
    await kit.show(tree, styles);
    kit.draw(const []);
    await tester.pump();
    final frames = kit.asked('frame').length;
    await kit.place(.dark);
    await tester.pumpAndSettle();
    final around = kit.asked('style').last['around']! as Map;
    expect(around['dark'], true);
    kit.answer(tree, styles);
    await tester.pump();
    expect(kit.asked('frame').length, greaterThan(frames));
  });

  for (final (name, state) in <(String, Map<String, Object?>)>[
    (
      'too many asks',
      {
        'asks': List.filled(maxAsks + 1, [1, 1, 'focus']),
      },
    ),
    (
      'an ask of the wrong shape',
      {
        'asks': [
          ['1', 1, 'focus'],
        ],
      },
    ),
    (
      'a timer without a name',
      {
        'timers': [
          [null, 100],
        ],
      },
    ),
    (
      'a timer beyond every clock',
      {
        'timers': [
          [1, maxTimerMs + 1],
        ],
      },
    ),
  ]) {
    testWidgets('$name shows an error instead of the App', (tester) async {
      final kit = CssKit(tester);
      await kit.show(el('p', 0, 0), [_block]);
      kit.tell(state);
      await tester.pump();
      await tester.pump();
      expect(find.byKey(const Key('refused')), findsOneWidget);
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets('more followed elements than a view may have are refused', (
    tester,
  ) async {
    final kit = CssKit(tester);
    await kit.show(el('p', 0, 0), [_block]);
    kit.answer(
      el('html', 0, 0, [
        for (var id = 1; id <= maxWatched + 1; id++)
          el('p', id, 0, [], {'ref': id}),
      ]),
      [_block],
    );
    await tester.pump();
    await tester.pump();
    expect(find.byKey(const Key('refused')), findsOneWidget);
  });
}
