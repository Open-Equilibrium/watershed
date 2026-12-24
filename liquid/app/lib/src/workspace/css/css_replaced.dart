import 'dart:math' as math;
import 'dart:ui';

import 'css_box.dart';
import 'css_ink.dart';
import 'css_svg_shape.dart';
import 'css_value.dart';

typedef Natural = ({double? width, double? height, double? ratio});

Json replacedStyle(Box box, Natural? natural) => {
  ...box.style.layout,
  if (natural == null)
    'shrinks': true
  else
    'natural': [natural.width, natural.height, natural.ratio, box.style.zoom],
};

Natural? naturalOf(Box box, ImageSource images) {
  final zoom = box.style.zoom;
  switch (box.tag) {
    case 'canvas':
      return _sized(
        number(box.props['width'], 300) * zoom,
        number(box.props['height'], 150) * zoom,
      );
    case 'svg':
      final view = viewBoxOf(box);
      final (width, height) = (_length(box, 'width'), _length(box, 'height'));
      if (width != null && height != null) return _sized(width, height);
      final ratio = view == null || view.isEmpty
          ? null
          : view.width / view.height;
      return (width: width, height: height, ratio: ratio);
    case 'img':
      final inside = box.children.firstOrNull;
      if (inside != null) return _larger(naturalOf(inside, images), zoom);
      final image = images('${box.props['src']}');
      return image == null
          ? _sized(0, 0)
          : _sized(image.width * zoom, image.height * zoom);
    default:
      return null;
  }
}

Natural? _larger(Natural? natural, double by) => natural == null
    ? null
    : (
        width: natural.width == null ? null : natural.width! * by,
        height: natural.height == null ? null : natural.height! * by,
        ratio: natural.ratio,
      );

double? _length(Box box, String name) {
  final given = box.props[name];
  return given == null || '$given'.endsWith('%')
      ? null
      : number(given) * box.style.zoom;
}

Natural _sized(double width, double height) => (
  width: width,
  height: height,
  ratio: width > 0 && height > 0 ? width / height : null,
);

Size concrete(Natural natural, Size room) {
  final (:width, :height, :ratio) = natural;
  if (width != null && height != null) return Size(width, height);
  if (ratio == null) {
    return Size(width ?? room.width, height ?? room.height);
  }
  if (width != null) return Size(width, width / ratio);
  if (height != null) return Size(height * ratio, height);
  final wide = math.min(room.width, room.height * ratio);
  return Size(wide, wide / ratio);
}

double widgetRoom(Box box, double knownWidth, double width) => knownWidth >= 0
    ? knownWidth
    : width >= 0
    ? width
    : 280.0 * box.style.zoom;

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
