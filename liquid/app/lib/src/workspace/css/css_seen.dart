import 'package:flutter/painting.dart';
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_border.dart';
import 'css_box.dart';
import 'css_filter.dart';
import 'css_lines.dart';
import 'css_marker.dart';
import 'css_style.dart';
import 'css_value.dart';

const _aside = 1e5;

Rect? reachOf(Box box) => (box.reach ??= (_reach(box),)).$1;

bool unseen(Box box, Offset at, Rect? seen) {
  if (seen == null) return false;
  final reach = reachOf(box);
  return reach != null && !reach.shift(at).overlaps(seen);
}

Rect? cutTo(Rect? seen, Box box, Offset at) {
  final clip = clipShape(box, at).outerRect;
  return seen?.intersect(clip) ?? clip;
}

Rect? unmoved(Rect? seen, Matrix4 matrix, Offset at) {
  if (seen == null || matrix.entry(3, 0) != 0 || matrix.entry(3, 1) != 0) {
    return null;
  }
  final back = Matrix4.tryInvert(matrix);
  if (back == null) return null;
  return MatrixUtils.transformRect(back, seen.shift(-at)).shift(at);
}

Rect? spilt(Rect? seen, List<Object?> filters) {
  var by = 0.0;
  for (final filter in filters) {
    if (namesFilter(filter)) return null;
    by += switch (filter! as List) {
      ['drop-shadow', final num x, final num y, final num blur, _] =>
        x.abs() + y.abs() + 4 * blurOf(blur),
      ['blur', final num radius] => 4 * blurOf(radius),
      _ => 0,
    };
  }
  return seen?.inflate(by);
}

bool holds(Rect outer, Rect inner) =>
    outer.left <= inner.left &&
    outer.top <= inner.top &&
    outer.right >= inner.right &&
    outer.bottom >= inner.bottom;

Rect? _reach(Box box) {
  if (box.flat || box.motion != null || box.columns != null) return null;
  if (box.isText) return _words(box);
  if (box.tag == 'svg' && !box.clips || box.grid?.collapsed == true) {
    return null;
  }
  final spread = _spread(box.style);
  if (spread == null) return null;
  var reach = box.rect.inflate(spread);
  if (marksOutside(box)) {
    reach = .fromLTRB(-_aside, reach.top, _aside, reach.bottom);
  }
  if (box.clips) return reach.expandToInclude(clipShape(box, .zero).outerRect);
  if (box.tag == 'svg' || box.tag == 'img') return reach;
  for (final child in box.children) {
    if (child.layered) continue;
    final inner = reachOf(child);
    if (inner == null) return null;
    reach = reach.expandToInclude(inner.shift(child.pos));
  }
  return reach;
}

Rect? _words(Box text) {
  final lines = text.lines;
  if (lines == null) return null;
  var reach = text.rect;
  for (final part in lines.parts) {
    if (part case AtomicPart(ruby: _?)) return null;
    reach = reach.expandToInclude(part.place);
  }
  var most = 0.0;
  for (final piece in text.drawn) {
    final spread = _spread(piece.style);
    if (spread == null || piece.host.motion != null) return null;
    if (spread > most) most = spread;
  }
  return reach.inflate(most);
}

double? _spread(CssStyle style) {
  if (style.list('border-image-outset').isNotEmpty) return null;
  var far = 0.0;
  for (final name in const ['box-shadow', 'text-shadow']) {
    for (final shadow in style.list(name)) {
      final by = (shadow! as List).whereType<num>().fold(
        0.0,
        (sum, part) => sum + 2 * part.abs(),
      );
      if (by > far) far = by;
    }
  }
  double sized(String name) => style.map[name] == null
      ? 0
      : resolve(style.map[name], style.fontSize).abs();
  return far +
      4 * style.zoom +
      3 * style.fontSize +
      style.n('outline-width', 3 * style.zoom) +
      style.n('outline-offset').abs() +
      style.n('-webkit-text-stroke-width').abs() +
      sized('text-underline-offset') +
      sized('text-decoration-thickness');
}
