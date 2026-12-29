import 'dart:async';
import 'dart:convert';
import 'dart:math';

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart' hide same;
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/css/css_box.dart';
import 'package:liquid/src/workspace/css/css_fonts.dart';
import 'package:liquid/src/workspace/css/css_kinds.dart';
import 'package:liquid/src/workspace/css/css_render.dart';
import 'package:liquid/src/workspace/css/css_value.dart';
import 'package:liquid/src/workspace/css/css_view.dart';

import 'css_kit.dart';

const _tags = ['div', 'p', 'li', 'span', 'b', 'input', 'img', 'svg', 'ol'];

const _fading = {
  'transition-property': ['opacity', 'padding-left'],
  'transition-duration': [0.2],
  'transition-delay': [0],
  'transition-timing-function': [
    ['cb', 0, 0, 1, 1],
  ],
};

final _styles = <Map<String, Object?>>[
  {'display': 'block'},
  {'display': 'inline'},
  {'display': 'inline', 'color': '#ff0000ff', 'font-size': 20},
  {'display': 'block', 'padding-left': 7, 'color': '#00ff00ff'},
  {'display': 'flex'},
  {'display': 'flex', 'flex-direction': 'column', 'order': 1},
  {'display': 'inline-block', 'width': 30, 'height': 12, 'order': -1},
  {'display': 'block', 'height': 30, 'overflow-y': 'auto'},
  {'display': 'block', 'position': 'relative', 'top': 3, 'z-index': 2},
  {'display': 'block', 'position': 'absolute', 'top': 5, 'left': 9},
  {'display': 'block', 'float': 'left', 'width': 25},
  {'display': 'list-item', 'list-style-type': 'decimal', 'margin-left': 20},
  {'display': 'none'},
  {'display': 'contents'},
  {'display': 'table'},
  {'display': 'table', 'border-collapse': 'collapse'},
  {'display': 'table-row'},
  {'display': 'table-cell', 'padding-left': 2, 'vertical-align': 'top'},
  {
    'display': 'table-cell',
    'border-left-width': 3,
    'border-left-style': 'solid',
  },
  {'display': 'block', 'writing-mode': 'vertical-rl', 'height': 40},
  {'display': 'block', 'column-count': 2, 'width': 90},
  {'display': 'block', ..._fading, 'opacity': 0.4, 'padding-left': 3},
  {'display': 'block', ..._fading, 'opacity': 1, 'padding-left': 20},
  {'display': 'block', 'position': 'sticky', 'top': 0},
  {
    'display': 'inline-block',
    'writing-mode': 'vertical-rl',
    'border-top-width': 1,
  },
  {'display': 'block', ..._growing, ..._scrolling},
  {'display': 'inline-block', ..._growing, ..._scrolling},
  {'display': 'inline-block', ..._growing},
  {'display': 'inline', ..._growing},
  {
    'display': 'block',
    ..._growing,
    'font-family': [0],
  },
  {'display': 'block', 'width': 90, 'line-clamp': 1},
  {'display': 'block', 'width': 70, 'line-clamp': 2, 'padding-left': 4},
  for (var twice = 0; twice < 2; twice++) ...[
    for (final display in ['contents', 'block']) ...[
      {'display': display, ..._veil},
      {'display': display, ..._veil, 'visibility': 'hidden'},
      {'display': display, ..._blinking},
    ],
    {'display': 'inline', ..._veil, 'visibility': 'hidden'},
    {'display': 'contents', 'own-visibility': true, 'visibility': 'hidden'},
    for (final display in ['inline', 'block'])
      {'display': display, 'own-visibility': true, 'visibility': 'visible'},
    for (final display in ['inline', 'inline-block', 'block'])
      {'display': display, ..._vanishing},
  ],
];

final _veil = {
  ..._fading,
  'transition-property': ['all'],
};

Map<String, Object?> _halves(
  Map<String, Object?> one,
  Map<String, Object?> two,
) => {
  ..._growing,
  'animation-frames': [
    [
      [0, one, null],
      [0.5, two, null],
      [1, two, null],
    ],
  ],
};

final _vanishing = _halves({'display': 'inline'}, {'display': 'none'});
final _blinking = _halves({'visibility': 'visible'}, {'visibility': 'hidden'});

const _scrolling = {
  'animation-iteration-count': [1],
  'animation-timeline': [
    ['nearest', 'y'],
  ],
};

const _growing = {
  'animation-name': ['grow'],
  'animation-duration': [1],
  'animation-iteration-count': [-1],
  'animation-timing-function': ['linear'],
  'animation-frames': [
    [
      [
        0,
        {'padding-left': 0, 'font-size': 8},
        null,
      ],
      [
        1,
        {'padding-left': 40, 'font-size': 20},
        null,
      ],
    ],
  ],
};

typedef _Outside = Future<int> Function(WidgetTester tester, CssKit kit);

final _widening = {
  ..._growing,
  'animation-frames': [
    [
      [
        0,
        {'width': 20},
        null,
      ],
      [
        1,
        {'width': 120},
        null,
      ],
    ],
  ],
};

final _picture = BridgeAppPicture(
  bytes: base64Decode(
    'iVBORw0KGgoAAAANSUhEUgAAAAcAAAAFCAYAAACJmvbYAAAAEklEQVR42mP4z8DwHxdmGABJAMDbRbv96OXyAAAAAElFTkSuQmCC',
  ),
  width: 7,
  height: 5,
);

final _gone = _styles.indexWhere((style) => style['display'] == 'none');

final class _Model(final Random chance) {
  late Json tree = {..._node(4), 'type': 'html', 's': 0};
  final _keys = Random(3);
  final _marks = Random(4);
  var _named = 0;

  Json _node(int depth) {
    final tag = _tags[chance.nextInt(_tags.length)];
    final leaf = const ['input', 'img'].contains(tag);
    return {
      'type': tag,
      's': chance.nextInt(_styles.length),
      if (_marks.nextInt(6) == 0) 'ct': true,
      if (_marks.nextInt(3) == 0) 'd': 3,
      'props': <String, Object?>{
        if (_marks.nextInt(8) == 0) 'ref': ++_named,
        if (_marks.nextInt(3) == 0)
          'onClick': <String, Object?>{'handler': 100 + ++_named},
        if (tag == 'input') 'value': 'v${chance.nextInt(3)}',
        if (tag == 'img') 'src': 'p.png',
        if (tag == 'svg') 'viewBox': '0 0 9 9',
        if (chance.nextInt(3) == 0) 'key': 'k${_keys.nextInt(5)}',
        if (chance.nextInt(8) == 0) 'title': 't${chance.nextInt(9)}',
      },
      'children': <Object?>[
        if (tag == 'svg')
          {
            'type': 'rect',
            's': 0,
            'props': {'width': '${chance.nextInt(9)}', 'height': '5'},
            'children': <Object?>[],
          }
        else if (!leaf && depth > 0)
          for (var left = chance.nextInt(5); left > 0; left--)
            chance.nextInt(3) == 0 ? _words() : _node(depth - 1),
      ],
    };
  }

  void _dress(Json node) {
    node['s'] = chance.nextInt(_styles.length);
    (node['children']! as List).whereType<Json>().forEach(_dress);
  }

  String _words() => 'some ${'words ' * chance.nextInt(6)}${chance.nextInt(9)}';

  void change() {
    var node = tree;
    var depth = 4;
    for (;;) {
      final inner = (node['children']! as List).whereType<Json>().toList();
      if (inner.isEmpty || chance.nextInt(5) == 0) break;
      final next = inner[chance.nextInt(inner.length)];
      if (next['type'] == 'rect') break;
      node = next;
      depth--;
    }
    final children = node['children']! as List<Object?>;
    final at = children.isEmpty ? 0 : chance.nextInt(children.length);
    final props = node['props']! as Json;
    final open = !const ['input', 'img', 'svg'].contains(node['type']);
    switch (chance.nextInt(9)) {
      case 8 when open && !identical(node, tree):
        _dress(node);
        children.insert(at, _node(max(0, depth - 1)));
      case 7 when !identical(node, tree):
        final shown = node.remove('shown');
        node['shown'] = shown == null ? node['s'] : null;
        node['s'] = shown ?? _gone;
      case 0 when !identical(node, tree):
        node['s'] = chance.nextInt(_styles.length);
      case 1:
        props['title'] = 'n${chance.nextInt(9)}';
      case 2 when open && children.isNotEmpty:
        children.removeAt(at);
      case 3 when open && children.isNotEmpty:
        children.add(children.removeAt(at));
      case 4 when open:
        children.insert(at, _node(max(0, depth - 1)));
      case _ when open && children.isNotEmpty && children[at] is String:
        children[at] = _words();
      case _:
        props['value'] = 'w${chance.nextInt(9)}';
    }
  }

  Json get now {
    var id = 0;
    Object? copy(Object? child) => child is! Json
        ? child
        : {
            ...child,
            'id': switch (child['type']) {
              'rect' => null,
              'img' => id += 2,
              _ => id++,
            },
            'shown': null,
            'props': {...child['props']! as Json},
            'children': (child['children']! as List).map(copy).toList(),
          };
    return copy(tree)! as Json;
  }
}

Json? _root(Json last, Json next) {
  final (old, now) = (relative(last), relative(next));
  return same(old, now) ? null : _changed(old, now);
}

Json _changed(Json old, Json next) {
  (Object?, Object?) Function(Object?) names() {
    final counts = <Object?, int>{};
    return (child) {
      if (child is! Json) return (null, null);
      final name = (child['type'], (child['props']! as Json)['key']);
      return (name, counts.update(name, (n) => n + 1, ifAbsent: () => 0));
    };
  }

  final before = old['children']! as List<Object?>;
  final places = <(Object?, Object?), int>{};
  final (known, given) = (names(), names());
  for (final (at, child) in before.indexed) {
    if (child is Json) places[known(child)] = at;
  }
  return {
    ...next,
    'children': [
      for (final child in next['children']! as List<Object?>)
        if (places.remove(given(child)) case final from?)
          if (same(before[from], child))
            {
              'same': [from, 1],
            }
          else
            {..._changed(before[from]! as Json, child! as Json), 'from': from}
        else
          child,
    ],
  };
}

List<String> _shown(CssKit kit) {
  final all = kit.state.scene.root!.all;
  final places = Map<Box, int>.identity()
    ..addEntries([for (final (at, box) in all.indexed) MapEntry(box, at)]);
  return [
    for (final box in all)
      [
        box.tag,
        box.id,
        places[box.parent],
        places[box.anchor],
        box.isText ? null : places[box.owner],
        box.pos,
        box.size,
        box.content,
        box.padding,
        box.border,
        box.scroll,
        box.gone,
        box.visible,
        box.hidden,
        jsonEncode(box.style.map),
        box.tabled,
        box.lines?.parts.map((part) => part.place),
        box.pieces?.map((piece) => (piece.kind, piece.text)),
      ].join(' '),
  ];
}

List<String> _spoken(WidgetTester tester) {
  final said = <String>[];
  void visit(SemanticsNode node) {
    final data = node.getSemanticsData();
    said.add(
      '${data.label}|${data.value}|${data.tooltip}|${node.rect}|'
      '${data.flagsCollection}|${data.actions}',
    );
    node.visitChildren((child) {
      visit(child);
      return true;
    });
  }

  visit(tester.getSemantics(find.byType(SceneView)));
  return said;
}

Future<int> _painted(WidgetTester tester) async {
  final page = tester.renderObject<RenderRepaintBoundary>(
    find.byKey(const Key('page')),
  );
  return (await tester.runAsync(() async {
    final image = await page.toImage();
    final bytes = await image.toByteData();
    image.dispose();
    return Object.hashAll(bytes!.buffer.asUint32List());
  }))!;
}

void _calm(WidgetTester tester, bool calm) =>
    tester.platformDispatcher.accessibilityFeaturesTestValue =
        FakeAccessibilityFeatures(disableAnimations: calm);

Future<void> _arrived(WidgetTester tester, CssKit kit) async {
  final images = kit.state.scene.ink.images;
  var tries = 0;
  do {
    expect(tries++, lessThan(1000));
    await tester.runAsync(pumpEventQueue);
    await tester.pump();
  } while (images('p.png') == null || kit.state.scene.relayout);
}

void main() {
  Future<List<List<String>>> play(
    WidgetTester tester,
    int seed, {
    required bool whole,
  }) async {
    final speech = tester.ensureSemantics();
    final kit = CssKit(tester);
    final chance = Random(seed);
    final model = _Model(Random(seed));
    final seen = <List<String>>[];
    var last = model.now;
    var sent = 1;
    final outside = Random(seed + 1000);
    final picture = Completer<void>();
    kit.workspace
      ..pictures['p.png'] = _picture
      ..arriving = picture.future;
    var state = <String, Object?>{};
    final told = kit.workspace.sent;
    var heard = 0;
    var (light, width) = (true, 200.0);
    _calm(tester, false);
    tester.view.physicalSize = const Size(800, 3000);
    await kit.show({...last, 'sent': sent}, _styles);
    final mouse = await tester.createGesture(kind: .mouse, pointer: 9);
    await mouse.addPointer(location: .zero);
    for (var turn = 0; turn < 24; turn++) {
      switch (outside.nextInt(12)) {
        case 0:
          width = width == 200 ? 140 : 200;
        case 1:
          final short = tester.view.physicalSize.height == 2600;
          tester.view.physicalSize = Size(800, short ? 3000 : 2600);
        case 2:
          light = !light;
        case 3:
          _calm(
            tester,
            !tester.platformDispatcher.accessibilityFeatures.disableAnimations,
          );
        case 4:
          state = {'scale': state['scale'] == 1.25 ? 1 : 1.25};
        case 5:
          kit.state.scene.ink
            ..fonts = CssFonts({
              0: CssFace('Helvetica', {'ascent': 1 + turn / 24}),
            })
            ..renew();
          kit.state.scene.forget();
        case 6 when !picture.isCompleted:
          picture.complete();
          await _arrived(tester, kit);
        case 7:
          kit.reopen({...last, 'sent': ++sent}, _styles);
      }
      await kit.place(light ? .light : .dark, width: width);
      await tester.pump();
      for (var many = chance.nextInt(3); many >= 0; many--) {
        model.change();
      }
      final next = model.now;
      void answer() {
        final told = {...state, 'version': turn + 2};
        if (whole) {
          kit.answer({...next, 'sent': ++sent}, _styles, state: told);
        } else {
          final root = _root(last, next);
          final tree = {'since': sent, 'sent': ++sent, 'root': root};
          kit.answer(tree, const [], state: told);
        }
        last = next;
      }

      answer();
      await tester.pump();
      if (outside.nextBool()) {
        for (var asked = 0; asked != kit.asked('style').length;) {
          asked = kit.asked('style').length;
          answer();
          await tester.pump();
        }
        final around = kit.asked('style').last['around']! as Json;
        expect((around['containers']! as Json).keys.toSet(), {
          for (final box in kit.state.scene.containers)
            if (box.id case final id?) '$id',
        }, reason: 'seed $seed turn $turn');
      }
      expect(kit.app.error, isNull);
      await tester.pump(const Duration(milliseconds: 40));
      final all = kit.state.scene.root!.all;
      final box = all[chance.nextInt(all.length)];
      final to = chance.nextInt(40).toDouble();
      final view = tester.widget<SceneView>(find.byType(SceneView));
      final focused = [
        for (final (at, field) in all.indexed)
          if (field.isField && view.input.focusOf(field).hasFocus) at,
      ];
      final head = tester.getTopLeft(find.byType(CssView));
      final spot = Offset(
        outside.nextInt(200).toDouble(),
        outside.nextInt(300).toDouble(),
      );
      await mouse.moveTo(head + spot);
      if (outside.nextInt(3) == 0) {
        await mouse.down(head + spot);
        await mouse.up();
      }
      if (box.style.scrolls) {
        view.input.scrolls.to(box, null, to, smooth: false);
      } else if (box.isField) {
        view.input.focus(box);
      }
      await tester.pump(const Duration(milliseconds: 20));
      final bytes = turn % 6 == 5 ? await _painted(tester) : null;
      await tester.pump();
      final follows = all.any(
        (box) => box.base.list('animation-timeline').isNotEmpty,
      );
      if (turn % 6 == 4 && !follows) {
        final kept = _shown(kit);
        kit.state.scene.forget();
        await tester.pump();
        expect(kept, _shown(kit), reason: 'seed $seed turn $turn');
      }
      seen.add([
        '$bytes',
        '$focused',
        ..._shown(kit),
        ..._spoken(tester),
        jsonEncode([
          for (final (handler, value) in told.skip(heard)) [handler, value],
        ]),
      ]);
      heard = told.length;
    }
    await mouse.removePointer();
    await tester.pumpWidget(const SizedBox());
    speech.dispose();
    return seen;
  }

  testWidgets('parts of one key keep their boxes', (tester) async {
    final kit = CssKit(tester);
    Json row(String said) => el('p', 1, 0, [said], const {'key': 'k'});
    await kit.show({
      ...el('main', 0, 0, [row('a'), row('b'), row('c')]),
      'sent': 1,
    }, _styles);
    List<Box> rows() => kit.state.scene.root!.children;
    final before = rows();
    kit.answer({
      'since': 1,
      'sent': 2,
      'root': el('main', 0, 0, [
        {
          'same': [0, 2],
        },
        {...row('d'), 'from': 2},
      ]),
    }, const []);
    await tester.pump();
    expect(
      [for (final (at, box) in rows().indexed) identical(box, before[at])],
      [true, true, false],
    );
  });

  testWidgets('parts that claim one key never share a box', (tester) async {
    final kit = CssKit(tester);
    Json tree(List<int> counts) => el('main', 0, 0, [
      for (final (at, count) in counts.indexed)
        el(
          'div',
          at * 4 + 1,
          0,
          [
            for (var n = 0; n < count; n++)
              el('p', at * 4 + n + 2, 0, const [], const {'key': 9}),
          ],
          {'key': at + 1},
        ),
    ]);
    await kit.show({
      ...tree([1, 1]),
      'sent': 1,
    }, _styles);
    kit.answer({
      ...tree([0, 3]),
      'sent': 2,
    }, _styles);
    await tester.pump();
    final tokens = {for (final box in kit.state.scene.root!.all) box.token};
    expect(tokens, hasLength(6));
  });

  testWidgets('a kept part answers to its new number', (tester) async {
    final kit = CssKit(tester);
    Json row(int id, String key) => {
      ...el(
        'p',
        id,
        1,
        [key],
        {
          'key': key,
          'onClick': {'handler': 5},
        },
        3,
      ),
      'ct': true,
    };
    List<Object?> rows(String keys) => [
      for (final (at, key) in keys.split('').indexed) row(at + 1, key),
    ];
    final styles = [
      {'display': 'block'},
      {'display': 'block', 'height': 30},
      {'display': 'block', 'height': 50},
    ];
    Json last = el('main', 0, 0, rows('abc'));
    await kit.show({...last, 'sent': 1}, styles);
    final box = kit.state.scene.root!.children[1];
    final head = tester.getTopLeft(find.byType(CssView));
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: head + const Offset(5, 45));
    await tester.pump();
    var turn = 1;
    for (final (keys, at) in [('nabc', 2), ('bca', 0), ('cxb', 2), ('b', 0)]) {
      final next = el('main', 0, 0, rows(keys));
      kit.answer({
        'since': turn,
        'sent': ++turn,
        'root': _root(last, next),
      }, const []);
      last = next;
      await tester.pump();
      expect(identical(kit.state.scene.root!.children[at], box), true);
      final from = kit.workspace.sent.length;
      await mouse.moveTo(head + Offset(5, at * 30 + 15));
      await mouse.down(head + Offset(5, at * 30 + 15));
      await mouse.up();
      await tester.pump(const Duration(milliseconds: 20));
      expect(
        [
          for (final (_, value) in kit.workspace.sent.skip(from))
            if (value case {'sent': {'on': 'onClick', 'target': final target}})
              target,
        ],
        [at + 1],
        reason: keys,
      );
      final view = tester.widget<SceneView>(find.byType(SceneView));
      expect(view.input.states['hover'], containsAll([0, at + 1]));
    }
    await mouse.removePointer();
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('a question that waited names parts by the new tree', (
    tester,
  ) async {
    final kit = CssKit(tester);
    Json tree(String keys) => el('main', 0, 0, [
      for (final (at, key) in keys.split('').indexed)
        {
          ...el('p', at + 1, key == 'a' ? 1 : 0, const [], {'key': key}, 1),
          if (key == 'a') 'ct': true,
        },
    ]);
    await kit.show(
      {...tree('ab'), 'sent': 1},
      [
        {'display': 'block'},
        {'display': 'block', 'height': 30},
      ],
    );
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: .zero);
    await mouse.moveTo(
      tester.getTopLeft(find.byType(CssView)) + const Offset(5, 15),
    );
    for (final width in [150.0, 160.0]) {
      await kit.place(.light, width: width);
      await tester.pump();
    }
    final asked = kit.asked('style').length;
    kit.answer(
      {'since': 1, 'sent': 2, 'root': _root(tree('ab'), tree('nab'))},
      const [],
      state: {
        'containers': {
          '2': [150, 30],
        },
      },
    );
    final again = kit.asked('style').skip(asked).single['around']! as Json;
    expect(again['hover'], containsAll([0, 2]));
    expect((again['containers']! as Json).keys, ['2']);
    await mouse.removePointer();
    await tester.pumpWidget(const SizedBox());
  });

  for (final (name, reopens) in const [
    ('a reopened App hears the sizes of its containers', true),
    ('a container that took the place of another is measured', false),
  ]) {
    testWidgets(name, (tester) async {
      final kit = CssKit(tester);
      Json tree(int at) => el('main', 0, 0, [
        for (var id = 1; id < 3; id++)
          {...el(id == at ? 'section' : 'p', id, 1), if (id == at) 'ct': true},
      ]);
      const styles = [
        {'display': 'block'},
        {'display': 'block', 'height': 30},
      ];
      Object? held() =>
          (kit.asked('style').last['around']! as Json)['containers'];
      await kit.show({...tree(1), 'sent': 1}, styles);
      await tester.pump();
      const size = [200, 30];
      expect(held(), {'1': size});
      kit.answer({...tree(1), 'sent': 2}, styles);
      await tester.pump();
      final asked = kit.asked('style').length;
      if (reopens) {
        kit.reopen({...tree(1), 'sent': 3}, styles);
        await tester.pump();
        expect(held(), isEmpty);
        kit.answer({...tree(1), 'sent': 4}, styles);
      } else {
        const lost = {'version': 2, 'containers': <String, Object?>{}};
        kit.answer({...tree(2), 'sent': 3}, styles, state: lost);
      }
      await tester.pump();
      expect(kit.asked('style').length, greaterThan(asked));
      expect(held(), {reopens ? '1' : '2': size});
      await tester.pumpWidget(const SizedBox());
    });
  }

  for (final gone in [false, true]) {
    testWidgets('a late event of a ${gone ? 'gone' : 'changed'} part', (
      tester,
    ) async {
      final kit = CssKit(tester);
      Json tree(String keys, String title) => el('main', 0, 0, [
        for (final (at, key) in keys.split('').indexed)
          el(
            'div',
            at + 1,
            1,
            ['words ' * 90],
            {
              'key': key,
              'title': title,
              'onScroll': {'handler': 5},
            },
          ),
      ]);
      await kit.show(
        {...tree('ab', 'one'), 'sent': 1},
        [
          {'display': 'block'},
          {'display': 'block', 'height': 30, 'overflow-y': 'auto'},
        ],
      );
      final view = tester.widget<SceneView>(find.byType(SceneView));
      final box = kit.state.scene.root!.children.first;
      view.input.scrolls.to(box, null, 20, smooth: false);
      kit.answer({
        'since': 1,
        'sent': 2,
        'root': _root(tree('ab', 'one'), tree(gone ? 'nb' : 'nab', 'two')),
      }, const []);
      await tester.pump();
      expect(
        [
          for (final (_, value) in kit.workspace.sent)
            if (value case {'sent': {'on': 'onScroll', 'target': final target}})
              target,
        ],
        [gone ? null : 2],
      );
    });
  }

  for (final (name, held, outside) in <(String, Json, _Outside)>[
    (
      'a longer scroll range',
      el('div', 1, 1, [el('p', 1, 2), el('div', 1, 3)]),
      (tester, kit) async {
        final box = kit.state.scene.root!.children.first;
        final view = tester.widget<SceneView>(find.byType(SceneView));
        view.input.scrolls.to(box, null, 40, smooth: false);
        await tester.pump();
        kit.answer({
          'since': 1,
          'sent': 2,
          'root': el('main', 0, 0, [
            {
              ...el('div', 1, 1, [
                {
                  'same': [0, 2],
                },
                el('div', 1, 3),
              ]),
              'from': 0,
            },
            {
              'same': [1, 1],
            },
          ]),
        }, const []);
        await tester.pump();
        return 2;
      },
    ),
    (
      'less motion while it was hidden',
      el('div', 1, 4),
      (tester, kit) async {
        await tester.pump(const Duration(milliseconds: 300));
        await kit.place(.light, shown: false);
        await tester.pump();
        _calm(tester, true);
        await tester.pump();
        return 1;
      },
    ),
    (
      'a lower window',
      el('div', 1, 6, [
        el('b', 1, 5, ['some words ' * 30]),
      ]),
      (tester, kit) async {
        tester.view.physicalSize = const Size(800, 500);
        await tester.pump();
        return 1;
      },
    ),
  ]) {
    testWidgets('a part that stays the same notices $name', (tester) async {
      tester.view
        ..physicalSize = const Size(800, 900)
        ..devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      _calm(tester, false);
      addTearDown(
        tester.platformDispatcher.clearAccessibilityFeaturesTestValue,
      );
      final kit = CssKit(tester);
      Json said(String title) => el('p', 1, 0, ['words'], {'title': title});
      await kit.show(
        {
          ...el('main', 0, 0, [held, said('one')]),
          'sent': 1,
        },
        [
          {'display': 'block'},
          {'display': 'block', 'height': 50, 'overflow-y': 'auto'},
          {
            'display': 'block',
            'height': 5,
            ..._widening,
            'animation-iteration-count': [1],
            'animation-timeline': [
              ['nearest', 'y'],
            ],
          },
          {'display': 'block', 'height': 200},
          {'display': 'block', 'height': 5, ..._widening},
          {'display': 'inline-block', 'writing-mode': 'vertical-rl'},
          {'display': 'block', 'position': 'absolute'},
        ],
      );
      final sent = await outside(tester, kit);
      kit.answer({
        'since': sent,
        'sent': sent + 1,
        'root': el('main', 0, 0, [
          {
            'same': [0, 1],
          },
          {...said('two'), 'from': 1},
        ]),
      }, const []);
      await tester.pump();
      final shown = _shown(kit);
      kit.state.scene.forget();
      await tester.pump();
      expect(shown, _shown(kit));
      await tester.pumpWidget(const SizedBox());
    });
  }

  for (final display in const ['inline', 'inline-block']) {
    for (final (moment, first, sent) in const [
      ('while it moves', 10, false),
      ('from the start', 900, false),
      ('with a later tree', 10, true),
    ]) {
      testWidgets('a clamped $display part returns $moment', (tester) async {
        _calm(tester, false);
        addTearDown(
          tester.platformDispatcher.clearAccessibilityFeaturesTestValue,
        );
        final kit = CssKit(tester);
        final line = el('p', 1, 1, [
          'some ',
          el('b', 2, 2, ['word']),
        ]);
        Json said(String title) => el('p', 3, 0, ['x'], {'title': title});
        await kit.show(
          {
            ...el('main', 0, 0, [line, said('one')]),
            'sent': 1,
          },
          [
            {'display': 'block'},
            {'display': 'block', 'width': 190, 'line-clamp': 1},
            {
              'display': display,
              ..._growing,
              'animation-delay': [-first / 1000],
              'animation-frames': [
                [
                  [
                    0,
                    {'padding-left': 0},
                    null,
                  ],
                  [
                    1,
                    {'padding-left': 200},
                    null,
                  ],
                ],
              ],
            },
          ],
        );
        final scene = kit.state.scene;
        List<Object?> words() => [
          for (final box in scene.root!.all)
            ...?box.lines?.parts.map((part) => part.place),
        ];
        bool stands() => scene.root!.all.any(
          (box) =>
              box.parent?.tag == 'p' &&
              (box.lines?.parts.any(
                    (part) =>
                        part.piece >= 0 &&
                        box.drawn[part.piece].host.tag == 'b',
                  ) ??
                  false),
        );
        var hidden = !stands();
        for (var at = first; at < 950; at += 100) {
          await tester.pump(const Duration(milliseconds: 100));
          hidden |= !stands();
        }
        if (sent) {
          await kit.place(.light, shown: false);
          await tester.pump(const Duration(milliseconds: 100));
          kit.answer({
            'since': 1,
            'sent': 2,
            'root': el('main', 0, 0, [
              {
                'same': [0, 1],
              },
              {...said('two'), 'from': 1},
            ]),
          }, const []);
          await kit.place(.light);
        }
        await tester.pump(const Duration(milliseconds: 100));
        final shown = words();
        expect((hidden, stands()), (true, true));
        scene.forget();
        await tester.pump();
        expect(shown, words());
        await tester.pumpWidget(const SizedBox());
      });
    }
  }

  testWidgets('hidden parts hold no box of an earlier tree', (tester) async {
    final kit = CssKit(tester);
    Json group(int at, {bool shown = true}) => el('div', 1, shown ? 0 : _gone, [
      el('p', 1, 0, ['group $at']),
    ]);
    final groups = [for (var at = 0; at < 12; at++) group(at)];
    await kit.show({...el('main', 0, 0, groups), 'sent': 1}, _styles);
    for (var at = 0; at < 11; at++) {
      kit.answer({
        'since': at + 1,
        'sent': at + 2,
        'root': el('main', 0, 0, [
          if (at > 0)
            {
              'same': [0, at],
            },
          {
            ...group(at, shown: false),
            'from': at,
            'children': [
              {
                'same': [0, 1],
              },
            ],
          },
          {
            'same': [at + 1, 11 - at],
          },
        ]),
      }, const []);
      await tester.pump();
    }
    final scene = kit.state.scene;
    final held = Set<Box>.identity();
    final left = [scene.root!, ...scene.kept.boxes];
    while (left.isNotEmpty) {
      final box = left.removeLast();
      if (!held.add(box)) continue;
      left.addAll([
        ...box.children,
        ...box.inlines,
        ...?box.layout?.boxes,
        ?box.parent,
        ?box.anchor,
        ?box.held,
      ]);
    }
    expect(held.length, scene.root!.all.length);
  });

  testWidgets('a kept item in a block counts the new one before it', (
    tester,
  ) async {
    final kit = CssKit(tester);
    final style = _styles.indexWhere(
      (style) => style['display'] == 'list-item',
    );
    Json item(int id) => {
      ...el('li', id, style, const [], {'key': id}),
      'n': 1,
    };
    final list = [
      item(2),
      el('div', 3, 0, [item(4)]),
      el('ol', 5, 0, [item(6)]),
      item(7),
    ];
    await kit.show({
      ...el('main', 0, 0, [el('ol', 1, 0, list)]),
      'sent': 1,
    }, _styles);
    kit.answer({
      'since': 1,
      'sent': 2,
      'root': el('main', 0, 0, [
        {
          ...el('ol', 0, 0, [
            {...item(9), 'id': 0},
            {
              'same': [0, 4],
            },
          ]),
          'from': 0,
        },
      ]),
    }, const []);
    await tester.pump();
    final items = kit.state.scene.root!.all.where((box) => box.tag == 'li');
    expect(items.map((box) => box.number), [1, 2, 3, 1, 4]);
  });

  testWidgets('a change shows what the whole tree would show', (tester) async {
    tester.view
      ..physicalSize = const Size(800, 3000)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    for (var seed = 0; seed < 32; seed++) {
      final whole = await play(tester, seed, whole: true);
      final parts = await play(tester, seed, whole: false);
      for (final (turn, wanted) in whole.indexed) {
        final given = parts[turn];
        for (var at = 0; at < min(wanted.length, given.length); at++) {
          expect(given[at], wanted[at], reason: 'seed $seed turn $turn at $at');
        }
        expect(given.length, wanted.length);
      }
    }
  });
}
