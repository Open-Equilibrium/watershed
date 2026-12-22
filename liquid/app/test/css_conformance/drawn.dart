import 'dart:math' as math;
import 'dart:ui';

import 'package:flutter/painting.dart' show TextPainter;
import 'package:liquid/src/workspace/css/css_box.dart';
import 'package:liquid/src/workspace/css/css_control.dart';
import 'package:liquid/src/workspace/css/css_crossed.dart';
import 'package:liquid/src/workspace/css/css_geometry.dart';
import 'package:liquid/src/workspace/css/css_lines.dart';
import 'package:liquid/src/workspace/css/css_scene.dart';
import 'package:liquid/src/workspace/css/css_shape.dart';

import 'cases.dart';

Rect boundsOf(Scene scene, Box box, [Rect? inner]) {
  final Rect(:left, :top, :right, :bottom) = placed(
    scene.root!,
    box,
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
    if (_writes(node['props'])) return;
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

bool _writes(Object? props) =>
    props is Map && !const [null, 'false'].contains(props['contentEditable']);

List<Rect> _written(Scene scene, Box host) {
  final field = host.all.firstWhere((box) => box.tag == 'textarea');
  final (shaper, style) = (scene.measure.shaper, field.style);
  final line = shaper.lineHeight(style);
  final letters = shaper.strut(style);
  final painter = TextPainter(
    text: shaper.written(
      '${field.props['value'] ?? ''}',
      style,
      style.text(shaper.ink.fonts, height: line / style.fontSize),
    ),
    textDirection: style.rtl ? TextDirection.rtl : TextDirection.ltr,
    textAlign: switch (style.leaning) {
      0.5 => TextAlign.center,
      1 => TextAlign.right,
      _ => TextAlign.left,
    },
  )..layout(minWidth: field.size.width, maxWidth: field.size.width);
  final lines = [
    for (final (index, own) in painter.computeLineMetrics().indexed)
      if (own.width > 0)
        boundsOf(
          scene,
          field,
          Rect.fromLTWH(
            own.left,
            index * line + textBaseline(line, letters) - letters.ascent,
            own.width,
            letters.tall,
          ),
        ),
  ];
  painter.dispose();
  return lines;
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
        lines: box != null && _writes(box.props)
            ? _written(scene, box)
            : words.lines[box] ?? const [],
      ),
  ];
}

final class _Words {
  _Words(this.bounds);

  final Rect Function(Box box, [Rect? inner]) bounds;
  final lines = Map<Box, List<Rect>>.identity();

  void read(Box text, TextShaper shaper) {
    final pieces = text.pieces!;
    final parts = text.lines!.parts.whereType<TextPart>();
    for (final (index, piece) in pieces.indexed) {
      final own = [...parts.where((part) => part.piece == index)];
      if (own.isEmpty) continue;
      var host = piece.host;
      while ((host.tag.startsWith('#') || host.tag == '::first-letter') &&
          host.parent != null) {
        host = host.parent!;
      }
      final held = lines.putIfAbsent(host, () => []);
      for (final word in RegExp(r'\S+').allMatches(piece.text)) {
        for (final part in own) {
          final start = math.max(part.from, word.start);
          final end = math.min(part.to, word.end);
          if (start >= end) continue;
          double at(int offset) =>
              part.rect.left + placeIn(shaper, pieces, part, offset);
          final (one, two) = (at(start), at(end));
          final rect = Rect.fromLTRB(
            math.min(one, two),
            part.rect.top,
            math.max(one, two),
            part.rect.bottom,
          );
          final own = part.stood == null
              ? rect
              : stoodIn(text.size.width, rect);
          _add(held, bounds(text, own));
        }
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
