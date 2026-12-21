import 'dart:math' as math;
import 'dart:ui';

import 'css_box.dart';
import 'css_ink.dart';
import 'css_svg_shape.dart';
import 'css_value.dart';

Json replacedStyle(Box box, Size? natural) {
  final made = {...box.style.layout, 'replaced': true};
  if (widgets.contains(box.tag)) return made;
  final (width, height) = (box.props['width'], box.props['height']);
  if (width != null) made['width'] ??= number(width);
  if (height != null) made['height'] ??= number(height);
  if (natural != null && natural.height > 0 && natural.width > 0) {
    made['aspect-ratio'] ??= natural.width / natural.height;
  }
  return made;
}

Size? naturalSize(Box box, ImageSource images) {
  switch (box.tag) {
    case 'canvas':
      return Size(
        number(box.props['width'], 300),
        number(box.props['height'], 150),
      );
    case 'svg':
      final view = viewBoxOf(box);
      final width = box.props['width'];
      final height = box.props['height'];
      if (view == null) return Size(number(width, 300), number(height, 150));
      return view.size;
    case 'img':
      final inside = box.children.firstOrNull;
      if (inside != null) return naturalSize(inside, images);
      final image = images('${box.props['src']}');
      return image == null
          ? null
          : Size(image.width.toDouble(), image.height.toDouble());
    default:
      return null;
  }
}

double widgetRoom(Box box, double knownWidth, double width) => knownWidth >= 0
    ? knownWidth
    : width >= 0
    ? width
    : box.tag == 'select'
    ? 120.0
    : 280.0;

(double, double) replacedSize(
  Box box,
  Size own,
  double knownWidth,
  double knownHeight,
  double width,
) {
  final ratio = own.height > 0 ? own.width / own.height : 0.0;
  if (knownWidth >= 0) {
    final tall = ratio > 0 ? knownWidth / ratio : 0.0;
    return (knownWidth, knownHeight >= 0 ? knownHeight : tall);
  }
  if (knownHeight >= 0) return (knownHeight * ratio, knownHeight);
  if (box.tag == 'svg' && width >= 0 && box.props['width'] == null) {
    return (width, ratio > 0 ? width / ratio : 150);
  }
  return (own.width, own.height);
}

Rect fitted(Rect space, Size own, String fit, Box box) {
  if (fit == 'fill' || own.isEmpty) return space;
  final (x, y) = (space.width / own.width, space.height / own.height);
  final scale = switch (fit) {
    'cover' => math.max(x, y),
    'contain' => math.min(x, y),
    'scale-down' => math.min(1.0, math.min(x, y)),
    _ => 1.0,
  };
  final size = own * scale;
  final place = box.style.map['object-position'] == null
      ? Offset((space.width - size.width) / 2, (space.height - size.height) / 2)
      : positionOf(box.style.map['object-position'], space.size, size);
  return (space.topLeft + place) & size;
}
