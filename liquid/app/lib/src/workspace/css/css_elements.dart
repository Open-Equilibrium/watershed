import 'dart:math' as math;

import 'package:flutter/painting.dart';
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_area_lines.dart';
import 'css_box.dart';
import 'css_events.dart';
import 'css_geometry.dart';
import 'css_input.dart';
import 'css_lines.dart';
import 'css_scene.dart';
import 'css_value.dart';

final class CssElements(
  final Scene scene,
  final CssTextControl? Function(Box box) textOf,
) {
  final _boxes = <int, Box>{};
  final _sent = <int, List<double>>{};
  final _areas = <Object, AreaSize>{};
  Rect? window;
  Rect _page = .zero;

  bool get watched => _boxes.isNotEmpty;

  Box? operator [](Object? id) => _boxes[id];

  void track() {
    _boxes
      ..clear()
      ..addEntries([
        for (final box in scene.root!.all)
          if (box.props['ref'] case final int id) MapEntry(id, box),
      ]);
    final tokens = {for (final box in _boxes.values) box.token};
    _areas.removeWhere((token, _) => !tokens.contains(token));
  }

  void reset() {
    _sent.clear();
    _page = .zero;
  }

  List<Object> fresh() {
    if (scene.relayout) return const [];
    final away = Offset(
      math.max(0, window?.left ?? 0),
      math.max(0, window?.top ?? 0),
    );
    final page = (away / scene.scale) & (scene.whole.size / scene.scale);
    final moved = page != _page;
    _page = page;
    final gone = _sent.keys.where((id) => !_boxes.containsKey(id)).toList()
      ..forEach(_sent.remove);
    final changed = <Object>[
      if (moved)
        [
          0,
          ...[page.left, page.top, page.width, page.height].map(tidy),
        ],
      for (final id in gone) [id],
    ];
    for (final MapEntry(key: id, value: box) in _boxes.entries) {
      final measured = _measure(box);
      if (same(measured, _sent[id])) continue;
      _sent[id] = measured;
      changed.add([id, ...measured]);
    }
    return changed;
  }

  List<double> _measure(Box box) {
    final (held, line) = shape(box);
    final outer = global(held, line);
    final (inner, content) = (box.inner, box.contentRect);
    final (area, whole) = (_area(box), line.size);
    final range = area?.range ?? textOf(box)?.range ?? box.scrollRange;
    final scroll = textOf(box)?.scrolled ?? box.scroll;
    final at = _offset(held) + line.topLeft;
    final seen = _seen(held, outer);
    return [
      ...[outer.left, outer.top, outer.width, outer.height],
      ...[at.dx, at.dy, whole.width, whole.height],
      ...[inner.left, inner.top, inner.width, inner.height],
      ...[scroll.dx, scroll.dy],
      ...[inner.width + range.width, inner.height + range.height],
      ...[box.padding.left, box.padding.top, content.width, content.height],
      ...[seen.left, seen.top, seen.width, seen.height],
      if (area != null) ...[area.tall, area.least],
    ].map((side) => tidy(side / scene.scale)).toList();
  }

  AreaSize? _area(Box box) {
    if (box.tag != 'textarea') return null;
    final words = textOf(box)?.words ?? '${box.props['value'] ?? ''}';
    final held = _areas[box.token];
    if (held != null && held.fits(box, words)) return held;
    return _areas[box.token] = AreaSize(box, scene.measure.shaper, words);
  }

  (Box, Rect) shape(Box box) {
    if (box.node >= 0 || box.anchor != null || identical(box, scene.root)) {
      return (box, box.rect);
    }
    for (final text in scene.root!.all) {
      if (!text.isText || !text.inlines.contains(box)) continue;
      final (pieces, parts) = (text.drawn, text.lines?.parts ?? const []);
      final lines = [
        for (final part in parts.whereType<BoxPart>())
          if (identical(pieces[part.piece].host, box)) part.place,
      ];
      if (lines.isEmpty) break;
      return (text, lines.reduce(united));
    }
    return (box, .zero);
  }

  Rect global(Box box, Rect rect) => placed(scene.root!, box, rect);

  Offset _offset(Box box) {
    var at = box.pos;
    for (var up = box.anchor; up != null; up = up.anchor) {
      if (up.style.positioned) return at - up.border.topLeft;
      at += up.pos;
    }
    return at;
  }

  Rect _seen(Box box, Rect outer) {
    var seen = outer.intersect(scene.whole);
    if (window case final window?) seen = seen.intersect(window);
    for (var up = box.anchor; up != null; up = up.anchor) {
      if (up.clips) seen = seen.intersect(global(up, up.inner));
    }
    return seen.width < 0 || seen.height < 0
        ? const .fromLTWH(0, 0, -1, -1)
        : seen;
  }

  Rect place(Box box) {
    final (held, line) = shape(box);
    return global(held, line);
  }

  Rect within(Box scroller, Box box, Rect part) => MatrixUtils.transformRect(
    Matrix4.tryInvert(placeOf(scene.root!, scroller)) ?? .identity(),
    global(box, part),
  );
}
