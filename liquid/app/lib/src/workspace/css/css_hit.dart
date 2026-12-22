import 'package:flutter/painting.dart';

import 'css_border.dart';
import 'css_box.dart';
import 'css_clip.dart';
import 'css_geometry.dart';
import 'css_lines.dart';
import 'css_space.dart';
import 'css_svg_hit.dart';

Box? hitBox(Box root, Offset at, Rect whole) {
  if (!whole.contains(at)) return null;
  return _owned(root, root, at) ?? root;
}

Box? _owned(Box root, Box box, Offset at) {
  var local = at;
  if (!identical(box, root)) {
    if (box.style.deepens && !inSpace(box)) return _space(root, box, at);
    if (!inSpace(box)) {
      if (turnedAway(box)) return null;
      if (boxMatrix(box) case final matrix?) {
        final found = unmapped(matrix, at);
        if (found == null) return null;
        local = found;
      }
    }
    final path = clipPath(box, box.rect);
    if (path != null && !path.contains(local)) return null;
  }
  final start = box.global;
  final layers = box.style.deepens
      ? box.layers.reversed.where((layer) => !identical(layer.parent, box))
      : box.layers.reversed;
  Box? through(Iterable<Box> layers) {
    for (final layer in layers) {
      var open = true;
      for (var up = layer.anchor; up != null; up = up.anchor) {
        if (up.clips && up.within(box)) {
          open &= clipShape(up, up.global - start).contains(local);
        }
        if (identical(up, box)) break;
      }
      if (!open) continue;
      final place = layer.global - start + stuck(layer);
      if (_owned(root, layer, local - place) case final found?) return found;
    }
    return null;
  }

  return through(layers.where((layer) => (layer.z ?? 0) >= 0)) ??
      _flow(box, local) ??
      through(layers.where((layer) => (layer.z ?? 0) < 0)) ??
      (box.strip == null && _covers(box, local) ? box : null);
}

Box? _space(Box root, Box space, Offset at) {
  for (final plane in planesOf(space).reversed) {
    final local = unmapped(plane.matrix, at);
    if (local == null) continue;
    if (!(plane.shape(Offset.zero)?.contains(local) ?? true)) continue;
    if (_owned(root, plane.box, local) case final found?) return found;
  }
  return null;
}

bool _covers(Box box, Offset at) =>
    box.style.touchable &&
    box.style.visible &&
    box.style.shape(box.rect).contains(at);

Box? _flow(Box box, Offset at) {
  if (box.strip case final text?) return _text(text, at + box.pos, box);
  if (box.tag == 'svg') {
    if (!box.rect.contains(at)) return null;
    return hitSvg(box, at, box.contentRect);
  }
  if (box.clips && !clipShape(box, Offset.zero).contains(at)) return null;
  final inside = at + box.scroll;
  final open = [
    for (final child in box.children.reversed)
      if (!child.layered && !child.shape) child,
  ];
  for (final child in open) {
    final local = inside - child.pos;
    if (child.isText) {
      if (_text(child, local) case final found?) return found;
      continue;
    }
    if (_flow(child, local) case final found?) return found;
    if (child.alone && _covers(child, local)) return child;
  }
  for (final child in open) {
    if (child.isText || child.alone) continue;
    if (_behind(child, inside - child.pos) case final found?) return found;
  }
  return null;
}

Box? _behind(Box box, Offset at) => _covers(box, at) ? box : null;

Box? _text(Box box, Offset at, [Box? run]) {
  final pieces = box.pieces!;
  for (final part in (box.lines?.parts ?? const <Part>[]).reversed) {
    final host = part is TextPart && part.ellipsis
        ? box.parent!
        : pieces[part.piece].host;
    if (!identical(part is AtomicPart ? host.run : host.around, run)) continue;
    if (part is AtomicPart) {
      if (host.layered) continue;
      final local = at - host.pos;
      if (_flow(host, local) case final found?) return found;
      if (_covers(host, local)) return host;
    } else if (part.rect.contains(at) &&
        host.style.touchable &&
        host.style.visible) {
      return host;
    }
  }
  return null;
}
