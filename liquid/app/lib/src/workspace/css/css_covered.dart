import 'dart:ui';

import 'css_box.dart';
import 'css_control.dart';
import 'css_value.dart';

const _depth = 4;

const _near = 1 / 64;

bool covered(Box box) {
  final style = box.style;
  if (style.clipsX && style.str('overflow-x') != 'hidden') return false;
  if (style.clipsY && style.str('overflow-y') != 'hidden') return false;
  if (style.list('box-shadow').isNotEmpty) return false;
  return _filled(box, Offset.zero & box.size, _depth);
}

bool _filled(Box box, Rect area, int depth) {
  if (depth == 0) return false;
  for (final child in box.children) {
    if (child.isText || child.size.isEmpty || !_plain(child)) continue;
    final part = (area.shift(-child.pos)).deflate(_near);
    final whole = Offset.zero & child.size;
    if (whole.expandToInclude(part) != whole) continue;
    if (_opaque(child) || _filled(child, area.shift(-child.pos), depth - 1)) {
      return true;
    }
  }
  return false;
}

bool _plain(Box box) {
  final style = box.style;
  return style.visible &&
      !style.positioned &&
      !box.stacks &&
      !style.rounded &&
      !style.clipsX &&
      !style.clipsY &&
      !(controlOf(box) != null && isNative(style));
}

bool _opaque(Box box) {
  final style = box.style;
  if (style.clipsText) return false;
  final edged = box.border.collapsedSize != Size.zero;
  final padded = box.padding.collapsedSize != Size.zero;
  final layers = style.list('background-image');
  for (var at = 0; at < 1 || at < layers.length; at++) {
    final clip = style.cycled('background-clip', at);
    if (edged && clip == 'padding-box') return false;
    if ((edged || padded) && clip == 'content-box') return false;
  }
  if (style.background?.a == 1) return true;
  for (final (at, layer) in layers.indexed) {
    final size = style.cycled('background-size', at);
    final repeat = style.cycled('background-repeat', at);
    final tiled = repeat == null || '$repeat' == '[repeat, repeat]';
    if (const {null, 'auto', 'cover'}.contains(size) &&
        tiled &&
        _solid(layer)) {
      return true;
    }
  }
  return false;
}

bool _solid(Object? layer) =>
    layer is Json &&
    layer['s'] is List &&
    (layer['s']! as List).every(
      (stop) => stop is List && (colourOf(stop.first)?.a ?? 1) == 1,
    );
