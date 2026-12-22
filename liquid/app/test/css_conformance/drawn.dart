import 'package:flutter/rendering.dart';
import 'package:liquid/src/workspace/css/css_box.dart';
import 'package:liquid/src/workspace/css/css_geometry.dart';
import 'package:liquid/src/workspace/css/css_lines.dart';
import 'package:liquid/src/workspace/css/css_scene.dart';
import 'package:liquid/src/workspace/css/css_shape.dart';

import 'cases.dart';

Rect boundsOf(Scene scene, Box box, [Rect? inner]) {
  final Rect(:left, :top, :right, :bottom) = MatrixUtils.transformRect(
    placeOf(scene.root!, box),
    inner ?? Offset.zero & box.size,
  );
  final by = scene.scale;
  return Rect.fromLTRB(left / by, top / by, right / by, bottom / by);
}

typedef Shown = ({String tag, Box? box});

List<Shown> shownOf(Scene scene, Map<String, Object?> tree) {
  final root = scene.root!;
  final boxes = {
    for (final box in root.all)
      if (box.id != null) box.id!: box,
  };
  final made = <Shown>[];
  void visit(Map<String, Object?> node) {
    final tag = node['type']! as String;
    made.add((tag: tag, box: boxes[node['id']]));
    if (const {'svg', 'select', 'img'}.contains(tag)) return;
    final inside = [
      for (final child in (node['children'] as List? ?? const []))
        if (child case {'id': int(), 'type': final String type}
            when type != 'br' && !type.startsWith(':'))
          child as Map<String, Object?>,
    ]..sort((one, other) => (one['id']! as int) - (other['id']! as int));
    inside.forEach(visit);
  }

  final page = tree['children']! as List;
  visit(page.cast<Map<String, Object?>>().firstWhere((n) => n['id'] == 1));
  return made;
}

List<Drawn> drawnOf(Scene scene, Map<String, Object?> tree) {
  final root = scene.root!;
  final words = _Words((box, [inner]) => boundsOf(scene, box, inner));
  for (final text in root.all.where((box) => box.isText)) {
    words.read(text, scene.measure.shaper);
  }
  return [
    for (final (:tag, :box) in shownOf(scene, tree))
      (
        name: tag,
        box: box == null ? null : boundsOf(scene, box),
        lines: words.lines[box] ?? const [],
      ),
  ];
}

final class _Words {
  _Words(this.bounds);

  final Rect Function(Box box, [Rect? inner]) bounds;
  final lines = Map<Box, List<Rect>>.identity();

  void read(Box text, TextShaper shaper) {
    final pieces = text.pieces!;
    for (final part in text.lines!.parts.whereType<TextPart>()) {
      if (part.ellipsis) continue;
      double at(int offset) =>
          part.rect.left + placeIn(shaper, pieces, part, part.from + offset);
      for (final word in RegExp(r'\S+').allMatches(part.text(pieces))) {
        final rect = Rect.fromLTRB(
          at(word.start),
          part.rect.top,
          at(word.end),
          part.rect.bottom,
        );
        final near = pieces[part.piece].host;
        var host = near;
        while (host.tag.startsWith('#table') && host.parent != null) {
          host = host.parent!;
        }
        _add(
          lines.putIfAbsent(host, () => []),
          bounds(text, rect.shift(near.shift + near.drift)),
        );
      }
    }
  }

  void _add(List<Rect> held, Rect rect) {
    final last = held.lastOrNull;
    if (last != null &&
        (last.top - rect.top).abs() < 1 &&
        rect.left >= last.left) {
      held.last = Rect.fromLTRB(last.left, last.top, rect.right, last.bottom);
    } else {
      held.add(rect);
    }
  }
}
