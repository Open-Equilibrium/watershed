import 'package:flutter/painting.dart';
import 'package:flutter/rendering.dart' show PointerEvent;
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_border.dart';
import 'css_box.dart';
import 'css_clip.dart';
import 'css_geometry.dart';
import 'css_svg_hit.dart';

Box? hitBox(Box root, Offset at) {
  if (!root.rect.contains(at)) return null;
  return _owned(root, root, at) ?? root;
}

Box? _owned(Box root, Box box, Offset at) {
  var local = at;
  if (!identical(box, root)) {
    if (turnedAway(box)) return null;
    if (boxMatrix(box) case final matrix?) {
      final inverse = Matrix4.tryInvert(
        PointerEvent.removePerspectiveTransform(matrix),
      );
      if (inverse == null) return null;
      local = MatrixUtils.transformPoint(inverse, at);
    }
    final path = clipPath(box.style, box.rect);
    if (path != null && !path.contains(local)) return null;
  }
  final start = box.global;
  Box? through(Iterable<Box> layers) {
    for (final layer in layers) {
      var open = true;
      for (var up = layer.anchor; up != null; up = up.anchor) {
        if (up.clips && up.within(box)) {
          open &= innerShape(up, up.global - start).contains(local);
        }
        if (identical(up, box)) break;
      }
      if (!open) continue;
      final place = layer.global - start + stuck(layer);
      if (_owned(root, layer, local - place) case final found?) return found;
    }
    return null;
  }

  return through(
        box.layers.reversed.where((layer) => (layer.style.z ?? 0) >= 0),
      ) ??
      _flow(box, local) ??
      through(box.layers.reversed.where((layer) => (layer.style.z ?? 0) < 0)) ??
      (_covers(box, local) ? box : null);
}

bool _covers(Box box, Offset at) =>
    box.style.touchable &&
    box.style.visible &&
    box.style.shape(box.rect).contains(at);

Box? _flow(Box box, Offset at) {
  if (box.tag == 'svg') {
    if (!box.rect.contains(at)) return null;
    return hitSvg(box, at, box.contentRect);
  }
  if (box.clips && !innerShape(box, Offset.zero).contains(at)) return null;
  final inside = at + box.scroll;
  for (final child in box.children.reversed) {
    if (child.layered || child.shape) continue;
    final local = inside - child.pos;
    if (_flow(child, local) case final found?) return found;
    if (child.isText) {
      if (_text(child, local) case final found?) return found;
    } else if (_covers(child, local)) {
      return child;
    }
  }
  return null;
}

Box? _text(Box box, Offset at) {
  if (box.inlines.isEmpty || !box.rect.contains(at)) return null;
  final place = box.painter!.getPositionForOffset(at).offset;
  var end = 0;
  for (final piece in box.pieces!) {
    end += piece.text.length;
    if (place < end) return piece.atomic ? null : piece.box;
  }
  return null;
}
