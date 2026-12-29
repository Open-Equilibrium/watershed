import 'dart:math' as math;

import 'package:flutter/painting.dart';

import 'css_box.dart';
import 'css_value.dart';

typedef Along = double? Function(
  List<Object?> timeline,
  Object? from,
  Object? to,
);

typedef PageScroll = ({Box? root, double at, double view, double tall});

Along alongOf(Box box, PageScroll page) => (timeline, from, to) {
  final [who, axis] = timeline;
  final seen = who == 'view';
  Box? up = who == 'self' ? box : null;
  if (who == 'nearest' || seen) {
    up = box.tag == unboxedTag ? box.parent : box.anchor;
    while (up != null && !up.style.scrolls) {
      up = up.anchor;
    }
  }
  if (who == 'self' && !box.style.scrolls) return null;
  final style = (up ?? page.root)?.style;
  final down =
      axis == 'y' || axis == ((style?.vertical ?? false) ? 'inline' : 'block');
  double side(Offset at) => down ? at.dy : at.dx;
  double long(Size size) => down ? size.height : size.width;
  final view = up == null
      ? (down ? page.view : page.root?.size.width ?? 0)
      : long(up.inner.size);
  if (seen) {
    final held = up == null
        ? Offset(0, page.at)
        : up.global + up.border.topLeft;
    final wide = long(box.size);
    var start = side(box.global - held);
    if (!down && (style?.rtl ?? false)) start = view - start - wide;
    return _share(0, from, to, (name) => _part(name, start, wide, view));
  }
  final range = up == null
      ? (down ? page.tall - page.view : 0.0)
      : long(up.scrollRange);
  if (range <= 0) return null;
  final at = up == null ? page.at : side(up.scroll).abs();
  return _share(at.clamp(0, range), from, to, (_) => (0, range));
};

double? _share(
  double at,
  Object? from,
  Object? to,
  (double, double) Function(String name) part,
) {
  double edge(Object? given, double usual) {
    final (name, far) = switch (given) {
      [final String name, final far] => (name, far),
      _ => ('cover', [0, usual]),
    };
    final (start, end) = part(name);
    return start + resolve(far, end - start);
  }

  final (start, end) = (edge(from, 0), edge(to, 100));
  if (end <= start) return at < start ? -1 : 2;
  return (at - start) / (end - start);
}

(double, double) _part(String name, double start, double wide, double view) {
  final (enters, leaves) = (start - view, start + wide);
  final (inside, crossed) = (start + wide - view, start);
  return switch (name) {
    'contain' => (math.min(inside, crossed), math.max(inside, crossed)),
    'entry' => (enters, math.min(inside, crossed)),
    'exit' => (math.max(inside, crossed), leaves),
    'entry-crossing' => (enters, inside),
    'exit-crossing' => (crossed, leaves),
    _ => (enters, leaves),
  };
}
