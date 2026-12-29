import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_box.dart';
import 'package:liquid/src/workspace/css/css_fonts.dart';
import 'package:liquid/src/workspace/css/css_ink.dart';
import 'package:liquid/src/workspace/css/css_limits.dart';
import 'package:liquid/src/workspace/css/css_style.dart';
import 'package:liquid/src/workspace/css/css_svg_place.dart';
import 'package:liquid/src/workspace/css/css_view.dart';

import 'css_kit.dart';
import 'focus_kit.dart';

const _block = {'display': 'block', 'height': 50};
const _glass = {
  ..._block,
  'backdrop-filter': [
    ['blur', 4],
  ],
};

Map<String, Object?> _nested(int depth, {int looks = 1}) =>
    [for (var id = 1; id < depth; id++) id]
        .fold(el('p', 0, 0), (inner, id) => el('div', id, id % looks, [inner]));

Map<String, Object?> _many(int count, [int style = 0]) =>
    el('html', 0, 0, [for (var id = 1; id <= count; id++) el('i', id, style)]);

Map<String, Object?> _moving(Map<String, Object?> style) => {
  ..._block,
  'animation-name': ['glow'],
  'animation-frames': [
    [
      [0, style, null],
    ],
  ],
};

Uint8List _png(int width, int height) {
  Uint8List word(int value) =>
      (ByteData(4)..setUint32(0, value)).buffer.asUint8List();
  int crc(List<int> bytes) {
    var sum = 0xffffffff;
    for (final byte in bytes) {
      sum ^= byte;
      for (var bit = 0; bit < 8; bit++) {
        sum = sum.isOdd ? (sum >> 1) ^ 0xedb88320 : sum >> 1;
      }
    }
    return sum ^ 0xffffffff;
  }

  List<int> chunk(String name, List<int> data) {
    final named = [...ascii.encode(name), ...data];
    return [...word(data.length), ...named, ...word(crc(named))];
  }

  return .fromList([
    ...[137, 80, 78, 71, 13, 10, 26, 10],
    ...chunk('IHDR', [...word(width), ...word(height), 1, 0, 0, 0, 0]),
    ...chunk('IDAT', zlib.encode(Uint8List((width ~/ 8 + 1) * height))),
    ...chunk('IEND', const []),
  ]);
}

void main() {
  final hostile = <String, (Map<String, Object?>, List<Object?>, Object?)>{
    'more parts than a view may hold': (_many(maxParts), [_block], null),
    'an element id past the last element': (
      el('p', maxNodes, 0),
      [_block],
      null,
    ),
    'nesting past the limit': (_nested(maxDepth + 1), [_block], null),
    'glass on too many elements': (
      _many(maxEffects + 1, 1),
      [_block, _glass],
      null,
    ),
    'long rows of tints on too many elements': (
      _many(maxEffects + 1, 1),
      [
        _block,
        {
          ..._block,
          'filter': List.filled(maxTints + 1, ['invert', 1]),
        },
      ],
      null,
    ),
    'glass that arrives with keyframes': (
      _many(maxEffects + 1, 1),
      [_block, _moving(_glass)],
      null,
    ),
    'too many layers in one style': (
      el('p', 0, 0),
      [
        {
          ..._block,
          'box-shadow': List.filled(maxLayers + 1, [
            0,
            0,
            9,
            0,
            '#ff0000ff',
            false,
          ]),
        },
      ],
      null,
    ),
    'too many colour stops': (
      el('p', 0, 0),
      [
        {
          ..._block,
          'background-image': [
            {
              'g': 'linear',
              'a': 0,
              's': List.filled(maxStops + 1, ['#ff0000ff', null]),
            },
          ],
        },
      ],
      null,
    ),
    'a timer without a pause': (
      el('p', 0, 0),
      [_block],
      [
        [1, 0],
      ],
    ),
    'too many timers': (
      el('p', 0, 0),
      [_block],
      List.filled(maxTimers + 1, [1, 1000]),
    ),
    'a table with too many places': (
      el('table', 0, 0, [
        el('tr', 1, 1, [
          for (var id = 2; id < 103; id++)
            el('td', id, 2, [], {'colSpan': 1000, 'rowSpan': 0}),
        ]),
        for (var id = 103; id < 220; id++) el('tr', id, 1),
      ]),
      const [
        {'display': 'table'},
        {'display': 'table-row'},
        {'display': 'table-cell'},
      ],
      null,
    ),
    'a field with too many choices': (
      el('input', 0, 0, [], {
        'choices': List.filled(maxChoices + 1, const ['a', 'a']),
      }),
      [_block],
      null,
    ),
    'a drawing with too many filtered shapes': (
      el('svg', 0, 0, [
        for (var id = 1; id <= maxEffects + 1; id++) el('g', id, 1),
      ]),
      [
        _block,
        {
          'filter': [
            ['url', 'soft'],
          ],
        },
      ],
      null,
    ),
    'a filter with too many steps': (
      el('svg', 0, 0, [
        el('filter', 1, 0, [
          for (var id = 2; id < maxFilterSteps + 3; id++) el('feOffset', id, 0),
        ]),
      ]),
      [_block],
      null,
    ),
    'more columns than fit a drawing': (
      el('div', 0, 1, [el('div', 1, 0, [])]),
      [
        {'display': 'block', 'height': maxColumns + 1},
        {'display': 'block', 'height': 1, 'column-width': 10},
      ],
      null,
    ),
    'columns in columns in columns': (
      _nested(maxColumnDepth + 2),
      [
        {..._block, 'column-count': 2},
      ],
      null,
    ),
    'writing modes in writing modes': (
      _nested(maxCrossings + 2, looks: 2),
      [
        {..._block, 'writing-mode': 'vertical-rl'},
        {..._block, 'writing-mode': 'horizontal-tb'},
      ],
      null,
    ),
    'a style that is not in the table': (el('p', 0, 9), [_block], null),
    for (final MapEntry(key: name, value: (times, steps)) in {
      'more steps than allowed': (
        [for (var at = 0; at <= maxGlideSteps + 1; at++) at],
        List.filled(maxGlideSteps + 1, 0),
      ),
      'no step': (const [0], const <int>[]),
      'times that fall': (const [0, 2, 1], const [0, 0]),
      'a time beyond every number': (const [0, '1e999'], const [0]),
      'a time too few': (const [0, 1], const [0, 0]),
      'a late start': (const [1, 2], const [0]),
      'a style that is not in the table': (const [0, 1], const [9]),
    }.entries)
      'a slow change with $name': (
        {
          ...el('p', 0, 0),
          'mv': [times, steps, const []],
        },
        [_block],
        null,
      ),
    'a transform of the wrong shape': (
      el('html', 0, 0, [el('p', 1, 1)]),
      [
        _block,
        {
          ..._block,
          'transform': [
            ['translate', 1],
          ],
        },
      ],
      null,
    ),
  };
  for (final MapEntry(key: name, value: (tree, styles, timers))
      in hostile.entries) {
    testWidgets('$name shows an error instead of the App', (tester) async {
      final kit = CssKit(tester);
      await kit.show(el('p', 0, 0), [_block]);
      kit.answer(tree, styles, timers: timers);
      await tester.pump();
      await tester.pump();
      expect(find.byType(CssView), findsNothing);
      expect(find.byKey(const Key('refused')), findsOneWidget);
      expect(tester.takeException(), isNull);
      expect(await kit.pixel(100, 20), const Color(0xff00ff00));
    });
  }

  testWidgets('a number beyond every number is refused, a later tree draws', (
    tester,
  ) async {
    final kit = CssKit(tester);
    await kit.show(el('p', 0, 0), [_block]);
    kit.arrive(
      '{"type":"p","id":0,"s":0,"props":{},"children":[],"css":{"styles":'
      '[{"display":"block","height":1e999}],"fonts":[],"turn":1,"opened":0}}',
    );
    await tester.pump();
    expect(find.byKey(const Key('refused')), findsOneWidget);
    kit.answer(el('p', 0, 0), [_block]);
    await tester.pump();
    expect(find.byType(CssView), findsOneWidget);
  });

  for (final (name, commands) in <(String, List<Object?>)>[
    ('draws too often', .filled(maxDrawCommands + 1, 20)),
    ('ends inside a command', [25, 1, 2]),
    ('sends a command nobody knows', [99]),
  ]) {
    testWidgets('a canvas that $name shows an error', (tester) async {
      final kit = CssKit(tester);
      final canvas = el('canvas', 1, 0, [], {
        'draw': {'canvas': 0},
      });
      await kit.show(el('html', 0, 0, [canvas]), [_block]);
      kit.draw(commands);
      await tester.pump();
      await tester.pump();
      expect(find.byKey(const Key('refused')), findsOneWidget);
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets('an image is decoded only when its pixels fit', (tester) async {
    final kit = CssKit(tester);
    kit.workspace.pictures.addAll({
      'small.png': .new(bytes: _png(8, 4), width: 8, height: 4),
      'turned.png': .new(bytes: _png(8, 4), width: 4, height: 8),
      'bomb.png': .new(bytes: _png(8000, 4000), width: 8000, height: 4000),
      'liar.png': .new(bytes: _png(8, 4), width: 8, height: 8),
      'broken.png': .new(
        bytes: ascii.encode('not an image'),
        width: 8,
        height: 4,
      ),
    });
    await kit.show(
      el('html', 0, 0, [
        for (final (id, name) in kit.workspace.pictures.keys.indexed)
          el('img', id + 1, 1, [], {'src': name}),
      ]),
      [
        _block,
        {'display': 'block'},
      ],
    );
    final images = kit.state.scene.ink.images;
    await answer(
      tester,
      'The end of every decoding',
      () => images('small.png') != null && !kit.state.loading,
    );
    expect(images('small.png')?.width, 8);
    expect(images('turned.png')?.width, 8);
    expect(images('bomb.png'), isNull);
    expect(images('liar.png'), isNull);
    expect(images('broken.png'), isNull);
    expect(tester.takeException(), isNull);
  });

  test('dashes, layers and tiles stop growing at the budget of one frame', () {
    final ink = AppInk(fonts: CssFonts(), images: (_) => null);
    final line = Path()..lineTo(1e6, 0);
    expect(ink.dashed(line, [0.01, 0.01]), same(line));
    expect(
      [for (var one = 0; one <= maxFilterLayers; one++) ink.spendLayer()],
      [...List.filled(maxFilterLayers, true), false],
    );
    ink.renew();
    expect(ink.spendLayer(), isTrue);
    expect(
      ink.dashed(Path()..lineTo(100, 0), [6, 4]).computeMetrics(),
      hasLength(10),
    );

    double pixels(Size tile) {
      final scale = ink.tileScale(tile);
      expect(tile.longestSide * scale, lessThanOrEqualTo(maxTileSide));
      return tile.width * tile.height * scale * scale;
    }

    expect(ink.tileScale(const Size(20, 20)), 2);
    final spent = [
      for (var tile = 0; tile < 50; tile++) pixels(const Size(1e6, 1e6)),
    ].reduce((sum, pixels) => sum + pixels);
    expect(spent, lessThanOrEqualTo(maxTilePixels));
  });

  testWidgets('a line paints its marks until the budget is spent', (
    tester,
  ) async {
    final kit = CssKit(tester);
    final points = ['5,5', ...List.filled(maxMarks, '20,5'), '80,5', '90,5'];
    await kit.show(
      el(
        'svg',
        0,
        0,
        [
          el(
            'marker',
            1,
            1,
            [
              el('rect', 2, 2, const [], {'width': 6, 'height': 6}),
            ],
            {'id': 'dot', 'markerWidth': 6, 'markerHeight': 6},
          ),
          el('polyline', 3, 3, const [], {'points': points.join(' ')}),
        ],
        {'width': 100, 'height': 20},
      ),
      [
        {'display': 'block', 'width': 100, 'height': 20},
        {'display': 'block'},
        {'display': 'block', 'fill': '#ff0000ff'},
        {
          'display': 'block',
          'fill': 'none',
          'marker-mid': {'id': 'dot'},
        },
      ],
    );
    expect(await kit.pixel(22, 47), const Color(0xffff0000));
    expect(await kit.pixel(82, 47), isNot(const Color(0xffff0000)));
  });

  test('shapes that turn around their own middle are measured once each', () {
    const look = {
      'transform-box': 'fill-box',
      'transform': [
        ['rotate', 0, 0, 1, 90],
      ],
    };
    var tree = Box('text', const {}, CssStyle(const {}));
    for (var depth = 0; depth < maxDepth; depth++) {
      tree = Box('g', const {}, CssStyle(look))..children.add(tree);
    }
    var measured = 0;
    final bounds = boundsOf(tree, const .fromLTWH(0, 0, 9, 9), (_) {
      measured++;
      return const .fromLTWH(0, 0, 4, 2);
    });
    expect(bounds, isNotNull);
    expect(measured, 1);
  });
}
