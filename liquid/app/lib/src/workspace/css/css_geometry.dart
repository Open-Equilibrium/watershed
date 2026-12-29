import 'dart:math' as math;

import 'package:flutter/painting.dart';
import 'package:flutter/rendering.dart' show PointerEvent;
import 'package:vector_math/vector_math_64.dart' show Matrix4, Vector4;

import 'css_box.dart';
import 'css_lines.dart';
import 'css_space.dart';
import 'css_transform.dart';
import 'css_value.dart';

bool pinned(Box box) =>
    box.style.position == 'fixed' && box.anchor?.window != null;

bool keepsUp(Box box) =>
    pinned(box) && _following(box).dy == box.anchor!.window!.from;

Offset _following(Box box) {
  if (!pinned(box)) return .zero;
  final (:from, view: _, :tall) = box.anchor!.window!;
  final own = box.global & box.size;
  bool auto(String side) => (box.style.map[side] ?? 'auto') == 'auto';
  final least = auto('top') && !auto('bottom') ? math.min(0.0, -own.top) : 0.0;
  return Offset(0, from.clamp(least, math.max(0, tall - own.bottom)));
}

Rect? _windowed(Box box) {
  var top = box;
  var follows = false;
  for (Box? up = box; up != null; up = up.anchor) {
    follows |= pinned(up);
    top = up;
  }
  return switch (top.window) {
    (:final from, :final view, tall: _) => .fromLTWH(
      0,
      follows ? 0 : from,
      top.size.width,
      view,
    ),
    null => null,
  };
}

Rect? windowOver(Box box, Offset at) {
  var root = box;
  for (Box? up = box; up != null; up = up.parent) {
    if (up.style.transformed || up.style.list('filter').isNotEmpty) return null;
    root = up;
  }
  final window = root.window;
  if (window == null) return null;
  final shown = MatrixUtils.getAsTranslation(placeOf(root, box));
  if (shown == null) return null;
  return .fromLTWH(
    0,
    window.from,
    root.size.width,
    window.view,
  ).shift(at - shown);
}

const _grouping = {
  'table-row',
  'table-row-group',
  'table-header-group',
  'table-footer-group',
};

Box? _around(Box box) {
  var up = box.parent;
  while (up != null && _grouping.contains(up.style.display)) {
    up = up.parent;
  }
  return up;
}

Offset stuck(Box box) {
  if (box.style.position != 'sticky') return _following(box);
  var up = box.anchor;
  while (up != null && !up.style.scrolls) {
    up = up.anchor;
  }
  final frame = up;
  final parent = _around(box);
  final view = frame?.contentRect.shift(frame.global) ?? _windowed(box);
  if (view == null || parent == null) return .zero;
  final own = box.global & box.size;
  final held = frame != null && identical(parent, frame)
      ? frame.padding.deflateRect(
          (frame.inner.topLeft + frame.global - frame.scroll).translate(
                frame.leftmost,
                0,
              ) &
              frame.inner.size + frame.scrollRange.bottomRight(.zero),
        )
      : parent.contentRect.shift(parent.global);
  double margin(String side) =>
      resolve(box.style.layout['margin-$side'], parent.contentRect.width);
  double? edge(String side, double basis) {
    final value = box.style.map[side];
    return value == null || value == 'auto' ? null : resolve(value, basis);
  }

  double along(
    double? near,
    double? far,
    (double, double) own,
    (double, double) view,
    (double, double) held,
  ) {
    var by = 0.0;
    if (far != null) {
      final wanted = math.min(0.0, view.$2 - far - own.$2);
      by = math.max(wanted, math.min(0.0, held.$1 - own.$1));
    }
    if (near != null) {
      final wanted = math.max(0.0, view.$1 + near - own.$1);
      final moved = math.min(wanted, math.max(0.0, held.$2 - own.$2));
      if (moved > 0) by = moved;
    }
    return by;
  }

  return Offset(
    along(
      edge('left', view.width),
      edge('right', view.width),
      (own.left, own.right),
      (view.left, view.right),
      (held.left + margin('left'), held.right - margin('right')),
    ),
    along(
      edge('top', view.height),
      edge('bottom', view.height),
      (own.top, own.bottom),
      (view.top, view.bottom),
      (held.top + margin('top'), held.bottom - margin('bottom')),
    ),
  );
}

Offset? unmapped(Matrix4 matrix, Offset at) {
  if (!inverts(matrix)) return null;
  final flat = PointerEvent.removePerspectiveTransform(matrix);
  final inverse = Matrix4.tryInvert(flat);
  if (inverse == null) return null;
  final found = inverse.transformed(Vector4(at.dx, at.dy, 0, 1));
  return found.w > 0 ? Offset(found.x, found.y) / found.w : null;
}

Matrix4 placeOf(Box root, Box box) {
  final chain = <Box>[];
  Box? up = box.owner;
  while (up != null && !identical(up, root)) {
    chain.add(up);
    up = spaceOf(up).anchor?.owner;
  }
  final matrix = Matrix4.identity();
  var from = root.global;
  var within = root;
  Offset column(Box box) {
    final columns = identical(within, root) ? null : within.columns;
    if (columns == null) return .zero;
    return columns.offset(columns.span(within, box).$1);
  }

  for (final owner in chain.reversed) {
    final start = spaceOf(owner);
    final by = start.global - from + stuck(start) + column(start);
    from = owner.global;
    within = owner;
    matrix.translateByDouble(by.dx, by.dy, 0, 1);
    final own = inSpace(owner) ? spaceMatrix(owner) : boxMatrix(owner);
    if (own != null) matrix.multiply(own);
  }
  final by = box.global - from + column(box);
  return finite(matrix..translateByDouble(by.dx, by.dy, 0, 1));
}

Offset localTo(Box root, Box box, Offset at) =>
    unmapped(placeOf(root, box), at) ?? at;

Rect placed(Box root, Box box, Rect rect) {
  Box? strip = box.owner;
  while (strip != null && !identical(strip, root) && strip.columns == null) {
    strip = spaceOf(strip).anchor?.owner;
  }
  final columns = identical(strip, root) ? null : strip?.columns;
  if (columns == null || identical(strip, box)) {
    return MatrixUtils.transformRect(placeOf(root, box), rect);
  }
  if (box.flat && rect == box.rect) {
    final (text, pieces) = (box.anchor!, box.anchor!.drawn);
    return [
      for (final part in text.lines!.placed.whereType<BoxPart>())
        if (identical(pieces[part.piece].host, box))
          placed(root, text, part.place),
    ].reduce(united);
  }
  final inner = MatrixUtils.transformRect(placeOf(strip!, box), rect);
  final (first, last) = columns.span(strip, box);
  return placed(
    root,
    strip.parent!,
    first == last ? inner.shift(columns.offset(first)) : columns.around(inner),
  );
}
