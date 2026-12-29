import 'dart:math' as math;
import 'dart:ui';

import 'package:flutter/painting.dart' show TextPainter;
import 'package:liquid/src/workspace/css/css_box.dart';
import 'package:liquid/src/workspace/css/css_control.dart';
import 'package:liquid/src/workspace/css/css_crossed.dart';
import 'package:liquid/src/workspace/css/css_geometry.dart';
import 'package:liquid/src/workspace/css/css_kinds.dart';
import 'package:liquid/src/workspace/css/css_lines.dart';
import 'package:liquid/src/workspace/css/css_ruby.dart';
import 'package:liquid/src/workspace/css/css_scene.dart';
import 'package:liquid/src/workspace/css/css_tree.dart';
import 'package:liquid/src/workspace/css/css_shape.dart';

import 'cases.dart';

Rect boundsOf(Scene scene, Box box, [Rect? inner]) {
  final Rect(:left, :top, :right, :bottom) = placed(
    scene.root!,
    box,
    inner ?? Offset.zero & box.size,
  );
  final by = scene.scale;
  return .fromLTRB(left / by, top / by, right / by, bottom / by);
}

typedef Shown = ({String tag, Box? box});

List<Shown> shownOf(Scene scene, Map<String, Object?> tree) {
  final root = scene.root!;
  final boxes = {
    for (final box in root.all)
      if (box.id != null) box.id!: box,
  };
  final numbers = numbersOf(tree);
  final made = <Shown>[];
  void visit(Object? children) {
    final nodes = [
      for (final child in children as List? ?? const [])
        if (child case {'type': final String type}
            when numbers.containsKey(child) &&
                type != 'br' &&
                !type.startsWith(':'))
          child as Map<String, Object?>,
    ]..sort((one, other) => numbers[one]! - numbers[other]!);
    for (final node in nodes) {
      final tag = node['type']! as String;
      made.add((tag: tag, box: boxes[numbers[node]]));
      if (const {'svg', 'select', 'img'}.contains(tag)) continue;
      if (!_writes(node['props'])) visit(node['children']);
    }
  }

  visit(switch (tree['children']) {
    [{'type': 'body', 'children': final Object inner}] => inner,
    final own => own,
  });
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
    textDirection: style.rtl ? .rtl : .ltr,
    textAlign: switch (style.leaning) {
      0.5 => .center,
      1 => .right,
      _ => .left,
    },
  )..layout(minWidth: field.size.width, maxWidth: field.size.width);
  final lines = [
    for (final (index, own) in painter.computeLineMetrics().indexed)
      if (own.width > 0)
        boundsOf(
          scene,
          field,
          .fromLTWH(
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
        box: box?.chain.any((up) => up.style.hidden) ?? true
            ? null
            : boundsOf(scene, box!),
        lines: box != null && _writes(box.props)
            ? _written(scene, box)
            : words.lines[box] ?? const [],
      ),
  ];
}

final class _Words(final Rect Function(Box box, [Rect? inner]) bounds) {
  final lines = Map<Box, List<Rect>>.identity();

  void read(Box text, TextShaper shaper) {
    final pieces = text.drawn;
    if (text.lines == null) return;
    final parts = text.lines!.placed.whereType<TextPart>();
    final count = text.pieces!.length;
    final order = [
      for (var at = 0; at < count; at++) ...[
        if (text.leads.isNotEmpty) at + count,
        at,
      ],
    ];
    for (final index in order) {
      final piece = pieces[index];
      final own = [...parts.where((part) => part.piece == index)];
      if (own.isEmpty || piece.host.tag == wordsTag) continue;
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
          final wide = _spread(text, rect, pieces);
          final own = part.stood == null
              ? wide
              : stoodIn(text.size.width, wide);
          _add(held, bounds(text, own));
        }
      }
    }
  }

  Rect _spread(Box text, Rect rect, List<Piece> pieces) {
    final block = text.parent!;
    if (block.tag != baseTag && !block.style.reads) return rect;
    final row = [
      for (final part in text.lines!.placed)
        if (part is TextPart &&
            part.rect.top < rect.bottom &&
            part.rect.bottom > rect.top)
          part.rect,
    ];
    final far = text.lines!.placed.first.stood == null
        ? text.size.width
        : text.size.height;
    return .fromLTRB(
      row.any((other) => other.left < rect.left - 0.01) ? rect.left : 0,
      rect.top,
      row.any((other) => other.right > rect.right + 0.01) ? rect.right : far,
      rect.bottom,
    );
  }

  void _add(List<Rect> held, Rect rect) {
    final last = held.lastOrNull;
    if (last != null &&
        (last.top - rect.top).abs() < 1 &&
        rect.left >= last.left) {
      held.last = .fromLTRB(last.left, last.top, rect.right, last.bottom);
    } else {
      held.add(rect);
    }
  }
}
