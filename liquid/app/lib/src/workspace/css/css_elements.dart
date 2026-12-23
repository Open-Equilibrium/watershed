import 'dart:math' as math;

import 'package:flutter/painting.dart';

import 'css_box.dart';
import 'css_events.dart';
import 'css_geometry.dart';
import 'css_lines.dart';
import 'css_scene.dart';
import 'css_value.dart';

final class CssElements {
  CssElements(this.scene);

  final Scene scene;
  final _boxes = <int, Box>{};
  final _sent = <int, List<double>>{};
  Rect? window;
  Rect _page = Rect.zero;

  bool get watched => _boxes.isNotEmpty;

  Box? operator [](Object? id) => _boxes[id];

  void track() {
    _boxes
      ..clear()
      ..addEntries([
        for (final box in scene.root!.all)
          if (box.props['ref'] case final int id) MapEntry(id, box),
      ]);
  }

  void reset() {
    _sent.clear();
    _page = Rect.zero;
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
    final (held, line) = _shape(box);
    final outer = _global(held, line);
    final (inner, content) = (box.inner, box.contentRect);
    final (range, whole) = (box.scrollRange, line.size);
    final at = _offset(held) + line.topLeft;
    final seen = _seen(held, outer);
    return [
      ...[outer.left, outer.top, outer.width, outer.height],
      ...[at.dx, at.dy, whole.width, whole.height],
      ...[inner.left, inner.top, inner.width, inner.height],
      ...[box.scroll.dx, box.scroll.dy],
      ...[inner.width + range.width, inner.height + range.height],
      ...[box.padding.left, box.padding.top, content.width, content.height],
      ...[seen.left, seen.top, seen.width, seen.height],
    ].map((side) => tidy(side / scene.scale)).toList();
  }

  (Box, Rect) _shape(Box box) {
    if (box.node >= 0 || box.anchor != null || identical(box, scene.root)) {
      return (box, box.rect);
    }
    for (final text in scene.root!.all) {
      if (!text.isText || !text.inlines.contains(box)) continue;
      final (pieces, parts) = (text.pieces!, text.lines?.parts ?? const []);
      final lines = [
        for (final part in parts.whereType<BoxPart>())
          if (identical(pieces[part.piece].host, box)) part.place,
      ];
      if (lines.isEmpty) break;
      return (text, lines.reduce((a, b) => a.expandToInclude(b)));
    }
    return (box, Rect.zero);
  }

  Rect _global(Box box, Rect rect) => placed(scene.root!, box, rect);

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
      if (up.clips) seen = seen.intersect(_global(up, up.inner));
    }
    return seen.width < 0 || seen.height < 0
        ? const Rect.fromLTWH(0, 0, -1, -1)
        : seen;
  }

  Rect place(Box box) {
    final (held, line) = _shape(box);
    return _global(held, line);
  }
}
