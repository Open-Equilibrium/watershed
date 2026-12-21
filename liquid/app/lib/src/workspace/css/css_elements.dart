import 'package:flutter/painting.dart';

import 'css_box.dart';
import 'css_events.dart';
import 'css_geometry.dart';
import 'css_scene.dart';
import 'css_value.dart';

final class CssElements {
  CssElements(this.scene);

  final Scene scene;
  final _boxes = <int, Box>{};
  final _sent = <int, List<double>>{};
  Rect? window;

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

  void reset() => _sent.clear();

  List<Object> fresh() {
    if (scene.relayout || _boxes.isEmpty && _sent.isEmpty) return const [];
    final gone = _sent.keys.where((id) => !_boxes.containsKey(id)).toList()
      ..forEach(_sent.remove);
    final changed = <Object>[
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
    ].map(tidy).toList();
  }

  (Box, Rect) _shape(Box box) {
    if (box.node >= 0 || box.anchor != null || identical(box, scene.root)) {
      return (box, box.rect);
    }
    for (final text in scene.root!.all) {
      if (!text.isText || !text.inlines.contains(box)) continue;
      var (at, from, to) = (0, -1, 0);
      for (final piece in text.pieces!) {
        final next = at + piece.text.length;
        if (piece.box?.within(box) ?? false) {
          if (from < 0) from = at;
          to = next;
        }
        at = next;
      }
      if (from < 0) break;
      final lines = text.painter!.getBoxesForSelection(
        TextSelection(baseOffset: from, extentOffset: to),
      );
      if (lines.isEmpty) break;
      return (
        text,
        lines
            .map((line) => line.toRect())
            .reduce((a, b) => a.expandToInclude(b)),
      );
    }
    return (box, Rect.zero);
  }

  Rect _global(Box box, Rect rect) {
    var held = rect.shift(box.global - box.owner.global);
    for (Box? up = box.owner; up != null;) {
      if (identical(up, scene.root)) break;
      if (boxMatrix(up) case final matrix?) {
        held = MatrixUtils.transformRect(matrix, held);
      }
      final outer = up.anchor?.owner;
      held = held.shift(up.global - (outer?.global ?? Offset.zero) + stuck(up));
      up = outer;
    }
    return held;
  }

  Offset _offset(Box box) {
    var at = box.pos;
    for (var up = box.anchor; up != null; up = up.anchor) {
      if (up.style.positioned) return at - up.border.topLeft;
      at += up.pos;
    }
    return at;
  }

  Rect _seen(Box box, Rect outer) {
    var seen = outer.intersect(scene.root!.rect);
    if (window case final window?) seen = seen.intersect(window);
    for (var up = box.anchor; up != null; up = up.anchor) {
      if (up.clips) seen = seen.intersect(_global(up, up.inner));
    }
    return seen.width < 0 || seen.height < 0
        ? const Rect.fromLTWH(0, 0, -1, -1)
        : seen;
  }

  Rect place(Box box) => _global(box, box.rect);
}
