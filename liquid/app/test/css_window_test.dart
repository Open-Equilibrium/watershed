import 'dart:convert';
import 'dart:io';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/css/css_limits.dart';
import 'package:liquid/src/workspace/css/css_motion.dart';
import 'package:liquid/src/workspace/css/css_render.dart';
import 'package:liquid/src/workspace/css/css_style.dart';
import 'package:liquid/src/workspace/css/css_view.dart';

import 'css_kit.dart';

const _block = {'display': 'block', 'width': 100, 'height': 40};
const _listens = {
  'window': ['onKeyDown', 'onKeyUp'],
};

Map<String, Object?> _field(int id) =>
    el('div', id, 0, [], {'tabIndex': 0, 'title': 'field'});

void main() {
  testWidgets('window keys come only from inside the App, after Liquid', (
    tester,
  ) async {
    final (listening, other) = (CssKit(tester), CssKit(tester));
    final shortcut = <String>[];
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        home: Scaffold(
          body: CallbackShortcuts(
            bindings: {
              const SingleActivator(.keyK, meta: true): () => shortcut.add('k'),
            },
            child: Column(
              children: [
                const TextField(key: Key('name')),
                const TextField(key: Key('secret'), obscureText: true),
                for (final (name, kit) in [
                  ('listening', listening),
                  ('other', other),
                ])
                  ListenableBuilder(
                    key: Key(name),
                    listenable: kit.app,
                    builder: (_, _) => CssView(app: kit.app),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    listening.answer(el('main', 0, 0, [_field(1)]), [_block], state: _listens);
    other.answer(el('main', 0, 0, [_field(1)]), [_block]);
    await tester.pump();
    await tester.pump();
    Future<List<Object?>> heard(
      String name,
      List<LogicalKeyboardKey> keys,
    ) async {
      final before = listening.events('onKeyDown').length;
      await tester.tapAt(
        tester.getTopLeft(find.byKey(Key(name))) + const Offset(20, 20),
      );
      await tester.pump();
      for (final key in keys) {
        await tester.sendKeyEvent(key);
      }
      return [
        for (final event in listening.events('onKeyDown').skip(before))
          event['key'],
      ];
    }

    const keys = [LogicalKeyboardKey.keyA, LogicalKeyboardKey.arrowUp];
    expect(await heard('name', keys), isEmpty);
    expect(await heard('secret', keys), isEmpty);
    expect(await heard('other', keys), isEmpty);
    expect(await heard('listening', keys), ['a', 'ArrowUp']);
    await tester.sendKeyDownEvent(.metaLeft);
    await tester.sendKeyEvent(.keyK);
    await tester.sendKeyUpEvent(.metaLeft);
    expect(shortcut, ['k']);
    expect(await heard('secret', keys), isEmpty);
    expect(other.events('onKeyDown'), isEmpty);
  });

  testWidgets('animation frames wait for the answer and stop off the screen', (
    tester,
  ) async {
    final kit = CssKit(tester);
    await kit.show(el('html', 0, 0), [_block], state: {'animate': true});
    List<Object?> beats() => [
      for (final asked in kit.asked('animate')) asked['beat'],
    ];
    await tester.pump(const Duration(milliseconds: 16));
    await tester.pump(const Duration(milliseconds: 16));
    expect(beats(), [1]);
    kit.tell({'animate': true, 'beat': 1});
    await tester.pump(const Duration(milliseconds: 16));
    expect(beats(), [1, 2]);
    kit.tell({'animate': false, 'beat': 2});
    await tester.pumpAndSettle();
    expect(beats(), [1, 2]);
  });

  testWidgets('a frame loop rests while its App is scrolled out of view', (
    tester,
  ) async {
    final kit = CssKit(tester);
    final scroll = ScrollController();
    addTearDown(scroll.dispose);
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        home: Material(
          child: SingleChildScrollView(
            controller: scroll,
            child: Column(
              children: [
                CssView(app: kit.app),
                const SizedBox(height: 3000),
              ],
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    kit.answer(el('html', 0, 0), [_block], state: {'animate': true});
    Future<void> frames() async {
      for (var turn = 0; turn < 4; turn++) {
        await tester.pump(const Duration(milliseconds: 16));
        final beat = kit.asked('animate').lastOrNull?['beat'];
        kit.tell({'animate': true, 'beat': beat});
      }
    }

    int beats() => kit.asked('animate').length;
    await frames();
    expect(beats(), greaterThan(1));
    scroll.jumpTo(2000);
    await frames();
    final before = beats();
    await frames();
    expect(beats(), before);
    scroll.jumpTo(0);
    await frames();
    expect(beats(), greaterThan(before));
  });

  testWidgets('a moving SVG file keeps its App awake only where it is seen', (
    tester,
  ) async {
    final kit = CssKit(tester);
    final scroll = ScrollController();
    addTearDown(scroll.dispose);
    Widget page({bool still = false}) => MaterialApp(
      theme: liquidTheme(.light),
      home: MediaQuery(
        data: MediaQueryData(disableAnimations: still),
        child: Material(
          child: SingleChildScrollView(
            controller: scroll,
            child: CssView(app: kit.app, height: 600),
          ),
        ),
      ),
    );
    await tester.pumpWidget(page());
    await tester.pump();
    const moving = {
      'animation-name': ['a'],
      'animation-frames': [
        [
          [
            1.0,
            {'opacity': 0},
            null,
          ],
        ],
      ],
      'animation-duration': [2],
      'animation-iteration-count': [-1],
      'animation-timing-function': ['linear'],
    };
    Map<String, Object?> file(int style) => {
      'type': 'svg',
      'id': null,
      's': 1,
      'props': {'viewBox': '0 0 9 9'},
      'children': [
        {
          'type': 'rect',
          'id': null,
          's': style,
          'props': {'width': '9', 'height': '9'},
          'children': <Object?>[],
        },
      ],
    };
    final styles = [
      {'display': 'block'},
      {'display': 'block', 'width': 40, 'height': 40},
      {'display': 'block', 'height': 3000},
      moving,
      {...moving, 'display': 'none'},
      {'display': 'block', 'height': 100, 'overflow-y': 'auto'},
    ];
    void show(int style) => kit.answer(
      el('html', 0, 0, [
        el('img', 1, 1, [file(style)], {'src': 'a.svg'}),
        el('div', 2, 2),
      ]),
      styles,
    );
    Future<bool> awake() async {
      for (var turn = 0; turn < 4; turn++) {
        await tester.pump(const Duration(seconds: 1));
      }
      return tester.hasRunningAnimations;
    }

    show(3);
    expect(await awake(), isTrue);
    scroll.jumpTo(2000);
    expect(await awake(), isFalse);
    scroll.jumpTo(0);
    expect(await awake(), isTrue);
    show(4);
    expect(await awake(), isFalse);
    show(3);
    expect(await awake(), isTrue);
    kit.answer(
      el('html', 0, 0, [
        el('div', 1, 5, [
          el('div', 2, 2),
          el('img', 3, 1, [file(3)], {'src': 'a.svg'}),
        ]),
      ]),
      styles,
    );
    expect(await awake(), isFalse);
    final list = kit.state.scene.root!.children.single;
    final scrolls = tester
        .widget<SceneView>(find.byType(SceneView))
        .input
        .scrolls;
    scrolls.to(list, null, 3000, smooth: false);
    expect(await awake(), isTrue);
    await tester.pumpWidget(page(still: true));
    expect(await awake(), isFalse);
  });

  testWidgets('an App that its surroundings move into view is drawn there', (
    tester,
  ) async {
    final kit = CssKit(tester);
    final above = ValueNotifier<double>(3000);
    final screen = ValueNotifier<double>(600);
    addTearDown(above.dispose);
    addTearDown(screen.dispose);
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        home: RepaintBoundary(
          key: const Key('page'),
          child: Material(
            color: Colors.white,
            child: Align(
              alignment: .topLeft,
              child: ListenableBuilder(
                listenable: .merge([above, screen]),
                builder: (_, _) => AnimatedContainer(
                  duration: const Duration(milliseconds: 100),
                  height: screen.value,
                  child: SingleChildScrollView(
                    child: Column(
                      children: [
                        SizedBox(height: above.value),
                        CssView(app: kit.app),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    kit.answer(
      el('html', 0, 0, [for (var id = 1; id < 50; id++) el('div', id, 1)]),
      [
        {'display': 'block'},
        {..._block, 'height': 100, 'background-color': '#336699ff'},
      ],
    );
    await tester.pumpAndSettle();
    Future<List<double>> seen() async => [
      for (final y in [5, 290, 590]) (await kit.pixel(10, y)).b,
    ];
    expect(await seen(), [1, 1, 1]);
    above.value = 0;
    await tester.pumpAndSettle();
    expect(await seen(), [0.6, 0.6, 0.6]);
    screen.value = 300;
    await tester.pumpAndSettle();
    expect(kit.asked('style').last['around'], containsPair('height', 300));
    above.value = 2600;
    screen.value = 600;
    await tester.pumpAndSettle();
    expect(await seen(), [1, 1, 1]);
    above.value = 300;
    await tester.pumpAndSettle();
    expect(await seen(), [1, 1, 0.6]);
  });

  testWidgets('a refused mouse press moves no focus', (tester) async {
    final kit = CssKit(tester);
    await kit.show(
      el('main', 0, 0, [
        el('div', 1, 0, [], {
          'tabIndex': 0,
          'onMouseDown': {'handler': 4},
        }),
      ]),
      [_block],
    );
    final at = tester.getTopLeft(find.byType(CssView)) + const Offset(20, 20);
    Future<bool> pressed({required bool refused}) async {
      await tester.tapAt(at, kind: .mouse);
      await tester.pump();
      final sent = kit.events('onPointerDown').last['sent']! as Map;
      kit.tell({
        'heard': sent['seq'],
        'held': [if (refused) sent['seq']],
      });
      await tester.pump();
      return kit.state.scene.root!.all.any(
        (box) =>
            box.tag == 'div' &&
            tester
                .widget<SceneView>(find.byType(SceneView))
                .input
                .focusOf(box)
                .hasFocus,
      );
    }

    expect(await pressed(refused: true), isFalse);
    expect(await pressed(refused: false), isTrue);
  });

  test('a transition that jumps at its start does so at once', () {
    CssStyle look(double opacity) => CssStyle({
      'opacity': opacity,
      'transition-property': const ['all'],
      'transition-duration': const [2],
      'transition-timing-function': const [
        ['steps', 4, 'start'],
      ],
      'transition-delay': const [0],
    });
    final motion = Motion()..retarget(look(1), look(0), 5);
    expect(motion.sample(look(0), 5).n('opacity'), 0.75);
  });

  test('a transition is cancelled and reversed as CSS says', () {
    CssStyle look(Map<String, Object?> more, [String over = 'visibility']) =>
        CssStyle({
          ...more,
          'transition-property': [
            [over],
          ],
          'transition-duration': const [1],
          'transition-delay': const [0],
        });
    const seen = {'visibility': 'visible'};
    const gone = {'visibility': 'hidden'};
    const dim = {'opacity': 0};
    final (plain, hidden) = (look(seen), look(gone));
    final motion = Motion()..retarget(plain, hidden, 0);
    expect(motion.sample(hidden, 0.75).visible, isTrue);
    motion.retarget(hidden, look(gone, 'opacity'), 0.75);
    expect(motion.sample(look(gone, 'opacity'), 0.75).visible, isFalse);
    expect(motion.happened, isEmpty);

    final back = Motion()..retarget(hidden, plain, 0);
    expect(back.sample(plain, 0.25).visible, isTrue);
    back.retarget(plain, hidden, 0.25);
    expect(back.sample(hidden, 0.45).visible, isTrue);
    expect(back.sample(hidden, 0.55).visible, isFalse);
    expect(back.happened.single.time, 0.25);

    final (clear, faded) = (look(const {}, 'opacity'), look(dim, 'opacity'));
    final fade = Motion()..retarget(clear, faded, 0);
    fade.sample(faded, 0.6);
    fade.retarget(faded, clear, 0.6);
    fade.sample(clear, 0.9);
    fade.retarget(clear, faded, 0.9);
    expect(fade.sample(faded, 0.9).opacity, closeTo(0.7, 1e-9));
    expect(fade.sample(faded, 1.59).opacity, greaterThan(0));
    expect(fade.sample(faded, 1.61).opacity, 0);
  });

  testWidgets('scrolling and the end of a transition are heard', (
    tester,
  ) async {
    final kit = CssKit(tester);
    final inner = el('div', 2, 2);
    Map<String, Object?> page(int style) => el('main', 0, 0, [
      el(
        'section',
        1,
        1,
        [inner],
        {
          'onScroll': {'handler': 4},
        },
      ),
      el('p', 3, style, [], {
        'onTransitionEnd': {'handler': 5},
      }),
    ]);
    final fading = {
      'display': 'block',
      'height': 10,
      'transition-property': [
        ['opacity'],
      ],
      'transition-duration': [0.1],
      'transition-timing-function': [
        ['cb', 0, 0, 1, 1],
      ],
      'transition-delay': [0],
    };
    final styles = [
      {'display': 'block'},
      {'display': 'block', 'height': 40, 'overflow-y': 'auto'},
      {'display': 'block', 'height': 400},
      {...fading, 'opacity': 1},
      {...fading, 'opacity': 0.5},
    ];
    await kit.show(page(3), styles);
    await tester.sendEventToBinding(
      PointerScrollEvent(
        position:
            tester.getTopLeft(find.byType(CssView)) + const Offset(20, 20),
        scrollDelta: const Offset(0, 30),
      ),
    );
    await tester.pumpAndSettle();
    expect(kit.events('onScroll'), hasLength(1));
    kit.answer(page(4), styles);
    for (var turn = 0; turn < 12; turn++) {
      await tester.pump(const Duration(milliseconds: 16));
    }
    final ended = kit.events('onTransitionEnd').single;
    expect((ended['propertyName'], ended['elapsedTime']), ('opacity', 0.1));
  });

  testWidgets('a canvas shows what was drawn on it, once for each number', (
    tester,
  ) async {
    final kit = CssKit(tester);
    Map<String, Object?> drawn(int turn, int x) => {
      'draws': [
        [
          turn,
          7,

          100,
          40,
          [1, 0xffff0000, 4, 0.5, 25, x, 0, 20, 40],
        ],
      ],
    };
    final canvas = el('canvas', 1, 0, [], {'ref': 7});
    await kit.show(el('html', 0, 0, [canvas]), [_block], state: drawn(1, 0));
    kit
      ..tell(drawn(1, 0))
      ..tell(drawn(2, 40));
    await tester.pump();
    await tester.pump();
    final once = await kit.pixel(10, 60);
    expect((once.a * 255).round(), closeTo(128, 1));
    expect(await kit.pixel(50, 60), once);
    expect((await kit.pixel(30, 60)).a, 0);
  });

  testWidgets('a canvas shows another as it was when it took it', (
    tester,
  ) async {
    final kit = CssKit(tester);
    final canvas = el('canvas', 1, 0, [], {'ref': 7});
    await kit.show(
      el('html', 0, 0, [canvas]),
      [_block],
      state: {
        'draws': [
          [
            1,
            -1,

            2,
            1,
            [1, 0xffff0000, 25, 0, 0, 1, 1, 1, 0xff0000ff, 25, 1, 0, 1, 1],
          ],
          [
            2,
            7,
            100,
            40,
            [13, 0, 57, -1, 0, 0, 40, 40],
          ],
          [
            3,
            -1,
            2,
            1,
            [1, 0xff00ff00, 25, 0, 0, 2, 1],
          ],
          [
            4,
            7,
            100,
            40,
            [57, -1, 60, 0, 40, 40, 57, 7, 0, 20, 0, 0],
          ],
          [5, -1, 0, 0, <Object?>[]],
        ],
      },
    );
    await tester.pump();
    await tester.pump();
    final [red, blue, none, green] = [
      for (final x in [18, 22, 50, 80]) await kit.pixel(x, 46),
    ];
    expect((red.r, red.b), (1, 0));
    expect((blue.r, blue.b), (0, 1));
    expect(none.a, 0);
    expect((green.g, green.a), (1, 1));
    expect(kit.reported, isEmpty);
  });

  testWidgets('a canvas may be drawn on and taken again many times at once', (
    tester,
  ) async {
    final kit = CssKit(tester);
    final canvas = el('canvas', 1, 0, [], {'ref': 7});
    final draws = [
      for (var at = 0; at < 60; at++) ...[
        [
          at * 2 + 1,
          -1,
          1,
          1,
          [1, at.isEven ? 0xffff0000 : 0xff0000ff, 25, 0, 0, 1, 1],
        ],
        [
          at * 2 + 2,
          7,
          100,
          40,
          [57, -1, at, 0, 1, 40],
        ],
      ],
      for (var id = 2; id < 80; id++) [119 + id, -id, 1, 1, <Object?>[]],
    ];
    await kit.show(
      el('html', 0, 0, [canvas]),
      [_block],
      state: {'draws': draws, 'wait': true},
    );
    await tester.pump();
    await tester.pump();
    for (final at in [0, 1, 58, 59]) {
      final colour = await kit.pixel(at, 46);
      expect((colour.r, colour.b), at.isEven ? (1, 0) : (0, 1), reason: '$at');
    }
    final told = kit.asked('measure').last;
    expect((told['ran'], told['drew']), (0, 198));
  });

  testWidgets('canvases that draw too much at once are refused', (
    tester,
  ) async {
    final kit = CssKit(tester);
    await kit.show(el('html', 0, 0), [_block]);
    kit.tell({
      'draws': [
        for (var turn = 1; turn < 4; turn++)
          [turn, -1, 1, 1, List.filled(maxDrawCommands ~/ 3, 20)],
      ],
    });
    await tester.pump();
    await tester.pump();
    expect(find.byKey(const Key('refused')), findsOneWidget);
  });

  String packed(List<int> pixels) => base64.encode(zlib.encode(pixels));

  testWidgets('pixels replace what the canvas showed, whatever its state', (
    tester,
  ) async {
    final kit = CssKit(tester);
    final canvas = el('canvas', 1, 0, [], {'ref': 7});
    final pixels = [
      for (var at = 0; at < 200; at++) ...[0, 0, 255, at.isEven ? 255 : 0],
    ];
    await kit.show(
      el('html', 0, 0, [canvas]),
      [_block],
      state: {
        'draws': [
          [
            1,
            7,

            100,
            40,
            [
              ...[1, 0xffff0000, 25, 0, 0, 100, 40, 4, 0.1],
              ...[51, 10, 5, 20, 10, packed(pixels)],
              ...[4, 1, 25, 50, 0, 1, 40],
            ],
          ],
        ],
      },
    );
    await tester.pump();
    await tester.pump();
    final [red, blue, none] = [
      for (final x in [5, 10, 11]) await kit.pixel(x, 46),
    ];
    expect((red.r, red.a), (1, 1));
    expect((blue.b, blue.a), (1, 1));
    expect(none.a, 0);
  });

  for (final (name, put) in [
    (
      'too many pixels',
      [
        51,
        0,
        0,
        2048,
        1024,
        packed([0]),
      ],
    ),
    ('no width', [51, 0, 0, 0, 1, packed([])]),
    (
      'too few bytes',
      [
        51,
        0,
        0,
        2,
        2,
        packed([1, 2, 3]),
      ],
    ),
    ('too many bytes', [51, 0, 0, 1, 1, packed(.filled(100000, 0))]),
    ('broken bytes', [51, 0, 0, 1, 1, 'AAAA']),
    ('no base64', [51, 0, 0, 1, 1, '%']),
  ]) {
    testWidgets('a canvas put with $name is refused', (tester) async {
      final kit = CssKit(tester);
      final canvas = el('canvas', 1, 0, [], {'ref': 7});
      await kit.show(el('html', 0, 0, [canvas]), [_block]);
      kit.tell({
        'draws': [
          [1, 7, 100, 40, put],
        ],
      });
      await tester.pump();
      await tester.pump();
      expect(find.byKey(const Key('refused')), findsOneWidget);
    });
  }

  for (final (name, width, height) in [
    ('wide', maxCanvasSide + 1, 1),
    ('large', 8192, 4096),
    ('negative', -1, 10),
  ]) {
    testWidgets('a $name canvas is refused', (tester) async {
      final kit = CssKit(tester);
      final canvas = el('canvas', 1, 0, [], {'ref': 7});
      await kit.show(el('html', 0, 0, [canvas]), [_block]);
      kit.tell({
        'draws': [
          [1, 7, width, height, <Object?>[]],
        ],
      });
      await tester.pump();
      await tester.pump();
      expect(find.byKey(const Key('refused')), findsOneWidget);
    });
  }
}
