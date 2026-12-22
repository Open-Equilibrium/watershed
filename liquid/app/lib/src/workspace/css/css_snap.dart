import 'dart:math' as math;
import 'dart:ui';

import 'css_box.dart';
import 'css_layers.dart';
import 'css_style.dart';
import 'css_value.dart';

const _near = 1 / 3;

typedef Snap = ({Offset at, Object? across, Object? down});

extension Snapping on CssStyle {
  (String, bool)? get snaps => switch (str('scroll-snap-type').split(' ')) {
    [final axis, final how] => (axis, how == 'mandatory'),
    _ => null,
  };

  (String, String) get snapped => switch (str('scroll-snap-align').split(' ')) {
    [final block, final inline] => (block, inline),
    _ => ('none', 'none'),
  };

  bool get smooth => str('scroll-behavior') == 'smooth';
}

Rect portOf(Box scroller, [Size? view]) {
  final (style, size) = (scroller.style, view ?? scroller.inner.size);
  double pad(String side, double whole) =>
      math.max(0, resolve(style.map['scroll-padding-$side'], whole));
  return Rect.fromLTRB(
    pad('left', size.width),
    pad('top', size.height),
    size.width - pad('right', size.width),
    size.height - pad('bottom', size.height),
  );
}

Rect _spread(Box box, Rect rect) {
  double by(String side) => box.style.n('scroll-margin-$side');
  return Rect.fromLTRB(
    rect.left - by('left'),
    rect.top - by('top'),
    rect.right + by('right'),
    rect.bottom + by('bottom'),
  );
}

Rect pagedArea(Box box, Rect place, Box root, Size view) {
  final (area, port) = (_spread(box, place), portOf(root, view));
  return Rect.fromLTRB(
    area.left - port.left,
    area.top - port.top,
    area.right + view.width - port.right,
    area.bottom + view.height - port.bottom,
  );
}

Rect areaOf(Box box, Box scroller) {
  final at =
      box.global - scroller.global - scroller.border.topLeft + scroller.scroll;
  return _spread(box, at & box.size);
}

String sided(String where, Box scroller) => switch (where) {
  'start' when scroller.style.rtl => 'end',
  'end' when scroller.style.rtl => 'start',
  _ => where,
};

typedef _Line = ({
  double from,
  double to,
  double port,
  double end,
  double least,
  double most,
});
typedef _Found = ({double at, Box box, Rect area});

double? _aligned(String how, _Line line, double wanted) {
  final target = switch (how) {
    'start' => line.from - line.port,
    'end' => line.to - line.end,
    'center' => (line.from + line.to - line.port - line.end) / 2,
    _ => null,
  };
  if (target == null) return null;
  final (first, last) = (line.from - line.port, line.to - line.end);
  final at = last > first ? wanted.clamp(first, last) : target;
  return at.toDouble().clamp(line.least, line.most);
}

final class _Areas {
  _Areas(this.scroller) {
    void visit(Box box) {
      for (final child in box.children) {
        if (child.isText) continue;
        final (block, inline) = child.style.snapped;
        if (block != 'none' || inline != 'none') {
          all.add((child, areaOf(child, scroller)));
        }
        if (!child.style.scrolls && !child.isLayer) visit(child);
      }
      for (final inline in box.inlines) {
        visit(inline);
      }
    }

    visit(scroller);
  }

  final Box scroller;
  final all = <(Box, Rect)>[];
  late final Rect port = portOf(scroller);

  _Found? along(
    Offset from,
    Offset to, {
    required bool across,
    required bool must,
    required bool thrown,
    Object? held,
    Rect? seen,
  }) {
    final size = across ? port.width : port.height;
    final (start, wanted) = across ? (from.dx, to.dx) : (from.dy, to.dy);
    _Found? best;
    _Found? ahead;
    _Found? stop;
    for (final (box, area) in all) {
      if (seen != null && !_meet(area, seen, across: across)) continue;
      final (block, inline) = box.style.snapped;
      final range = scroller.scrollRange;
      final line = across
          ? (
              from: area.left,
              to: area.right,
              port: port.left,
              end: port.right,
              least: scroller.leftmost,
              most: scroller.leftmost + range.width,
            )
          : (
              from: area.top,
              to: area.bottom,
              port: port.top,
              end: port.bottom,
              least: 0.0,
              most: range.height,
            );
      final at = _aligned(
        across ? sided(inline, scroller) : block,
        line,
        wanted,
      );
      if (at == null) continue;
      final found = (at: at, box: box, area: area);
      if (held != null && box.token == held) return found;
      final far = (at - wanted).abs();
      if (!must && far > size * _near) continue;
      if (best == null || far < (best.at - wanted).abs()) best = found;
      if (!thrown || (at - start) * (wanted - start) <= 0) continue;
      if (ahead == null || far < (ahead.at - wanted).abs()) ahead = found;
      if (box.style.str('scroll-snap-stop') != 'always') continue;
      if ((at - start).abs() < 1) continue;
      if (stop == null || (at - start).abs() < (stop.at - start).abs()) {
        stop = found;
      }
    }
    if (stop != null && (stop.at - start).abs() < (wanted - start).abs()) {
      return stop;
    }
    return ahead ?? best;
  }

  static bool _meet(Rect area, Rect seen, {required bool across}) => across
      ? area.top < seen.bottom && area.bottom > seen.top
      : area.left < seen.right && area.right > seen.left;
}

Snap? snapOf(
  Box scroller,
  Offset from,
  Offset to, {
  bool thrown = false,
  Object? across,
  Object? down,
}) {
  final (axis, must) = scroller.style.snaps ?? ('', false);
  if (axis.isEmpty || !scroller.clips) return null;
  final areas = _Areas(scroller);
  if (areas.all.isEmpty) return null;
  _Found? find(bool wide, [Rect? seen]) => areas.along(
    from,
    to,
    across: wide,
    must: must,
    thrown: thrown,
    held: wide ? across : down,
    seen: seen,
  );
  final wide = const {'x', 'inline', 'both'}.contains(axis);
  final tall = const {'y', 'block', 'both'}.contains(axis);
  var (x, y) = (wide ? find(true) : null, tall ? find(false) : null);
  Rect port(double left, double top) => areas.port.shift(Offset(left, top));
  if (x != null && y != null) {
    final seen = port(x.at, y.at);
    if (!x.area.overlaps(seen) || !y.area.overlaps(seen)) {
      if ((x.at - to.dx).abs() <= (y.at - to.dy).abs()) {
        y = find(false, port(x.at, to.dy));
      } else {
        x = find(true, port(to.dx, y.at));
      }
    }
  } else if (x != null && !x.area.overlaps(port(x.at, to.dy))) {
    x = find(true, port(to.dx, to.dy));
  } else if (y != null && !y.area.overlaps(port(to.dx, y.at))) {
    y = find(false, port(to.dx, to.dy));
  }
  if (x == null && y == null) return null;
  return (
    at: Offset(x?.at ?? to.dx, y?.at ?? to.dy),
    across: x?.box.token,
    down: y?.box.token,
  );
}
