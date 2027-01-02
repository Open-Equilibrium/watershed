import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/theme/theme.dart';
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

  testWidgets('a vanishing App button does not refocus the previous input', (
    tester,
  ) async {
    final kit = CssKit(tester);
    Map<String, Object?> tree(bool shown) => el('div', 1, 0, [
      el('input', 2, 1),
      if (shown) el('button', 3, 1, [], _on({'onClick': 3})),
    ]);
    const styles = [
      _block,
      {'display': 'block', 'height': 30, 'width': 100},
    ];
    await kit.show(tree(true), styles);
    final input = kit.state.input.focusOf(kit.state.scene.root!.children.first);
    input.requestFocus();
    await tester.pump();
    expect(input.hasFocus, isTrue);
    await tester.tapAt(_at(tester, 12, 45), kind: .mouse);
    await tester.pump();
    expect(kit.events('onClick'), isNotEmpty);
    kit.answer(tree(false), styles);
    await tester.pumpAndSettle();
    expect(input.hasFocus, isFalse);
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
    final binding = tester.binding;
    addTearDown(() => binding.handleAppLifecycleStateChanged(.resumed));
    binding.handleAppLifecycleStateChanged(.inactive);
    binding.handleAppLifecycleStateChanged(.hidden);
    await tester.pump(const Duration(seconds: 1));
    expect(fired(), isEmpty);
    binding.handleAppLifecycleStateChanged(.inactive);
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
    final busy = Completer<void>();
    kit.workspace.answer = (_, _) => busy.future;
    final answered = fired().length;
    await tester.pump(const Duration(milliseconds: 100));
    await tester.pump(const Duration(milliseconds: 100));
    expect(fired(), hasLength(answered + 1));
    busy.complete();
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    expect(fired(), hasLength(answered + 2));
    final told = {
      for (final (id, value) in kit.workspace.sent)
        if (id != 0) id: (value! as Map)['interval'],
    };
    expect(told, {3: true, 4: null});
    final before = fired().length;
    kit.tell({'timers': <Object?>[]});
    await tester.pump(const Duration(seconds: 1));
    expect(fired(), hasLength(before));
  });

  testWidgets('the two last Apps survive recycling and sleep while away', (
    tester,
  ) async {
    final recent = <VoidCallback>{};
    final kits = List.generate(3, (_) => CssKit(tester, recent: recent));
    final scroll = ScrollController();
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        home: ListView.builder(
          controller: scroll,
          itemExtent: 1400,
          itemCount: kits.length * 2,
          itemBuilder: (_, i) => i.isOdd
              ? const SizedBox()
              : Align(
                  alignment: .topLeft,
                  child: CssView(app: kits[i ~/ 2].app),
                ),
        ),
      ),
    );
    Future<void> visit(int i) async {
      scroll.jumpTo(2800.0 * i);
      await tester.pump();
      await tester.pump();
      if (kits[i].app.tree == null) {
        kits[i].answer(
          el('main', 0, 0),
          const [
            {..._block, 'height': 100},
          ],
          timers: [
            [7, 100],
          ],
        );
      }
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 150));
    }

    await visit(0);
    final first = kits.first.state;
    await visit(1);
    final sent = kits.first.workspace.sent;
    final before = sent.length;
    await tester.pump(const Duration(seconds: 1));
    expect(sent, hasLength(before));
    await visit(0);
    expect(kits.first.state, first);
    expect(sent.length, greaterThan(before));
    await visit(2);
    expect(first.mounted, isTrue);
    expect(find.byType(CssOpening, skipOffstage: false), findsNWidgets(2));
    await tester.pumpWidget(const SizedBox());
    expect(recent, isEmpty);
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
