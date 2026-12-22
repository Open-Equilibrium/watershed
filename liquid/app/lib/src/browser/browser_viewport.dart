import 'dart:math' as math;
import 'dart:ui' show Offset, Size;

const deviceViewportMin = 240;
const deviceViewportMax = 3840;

class DevicePreset {
  const DevicePreset(this.label, this.width, this.height, this.id);

  final String label;
  final String id;
  final int width;
  final int height;

  String get detail => '$width × $height';
}

const devicePresets = <DevicePreset>[
  DevicePreset('iPhone SE', 375, 667, 'iphone-se'),
  DevicePreset('iPhone XR', 414, 896, 'iphone-xr'),
  DevicePreset('iPhone 12 Pro', 390, 844, 'iphone-12-pro'),
  DevicePreset('iPhone 14 Pro Max', 430, 932, 'iphone-14-pro-max'),
  DevicePreset('Pixel 7', 412, 915, 'pixel-7'),
  DevicePreset('Samsung Galaxy S8+', 360, 740, 'samsung-galaxy-s8-plus'),
  DevicePreset(
    'Samsung Galaxy S20 Ultra',
    412,
    915,
    'samsung-galaxy-s20-ultra',
  ),
  DevicePreset('iPad Mini', 768, 1024, 'ipad-mini'),
  DevicePreset('iPad Air', 820, 1180, 'ipad-air'),
  DevicePreset('iPad Pro', 1024, 1366, 'ipad-pro'),
  DevicePreset('Surface Pro 7', 912, 1368, 'surface-pro-7'),
  DevicePreset('Surface Duo', 540, 720, 'surface-duo'),
  DevicePreset('Galaxy Z Fold 5', 344, 882, 'galaxy-z-fold-5'),
  DevicePreset('Asus Zenbook Fold', 853, 1280, 'asus-zenbook-fold'),
  DevicePreset('Samsung Galaxy A51/71', 412, 914, 'samsung-galaxy-a51-71'),
  DevicePreset('Nest Hub', 1024, 600, 'nest-hub'),
  DevicePreset('Nest Hub Max', 1280, 800, 'nest-hub-max'),
];

typedef DeviceViewport = ({
  int width,
  int height,
  DevicePreset? preset,
  double? aspectRatio,
});

Map<String, Object?> viewportToJson(DeviceViewport size) => {
  'width': size.width,
  'height': size.height,
  'preset': ?size.preset?.id,
  'aspectRatio': ?size.aspectRatio,
};

DeviceViewport? viewportFromJson(Object? json) => switch (json) {
  {'width': final int width, 'height': final int height}
      when deviceViewportFits(width, height) =>
    (
      width: width,
      height: height,
      preset: devicePresets
          .where((preset) => preset.id == json['preset'])
          .firstOrNull,
      aspectRatio: switch (json['aspectRatio']) {
        final num ratio when ratio > 0 => ratio.toDouble(),
        _ => null,
      },
    ),
  _ => null,
};

const deviceViewportMaxArea = 3840 * 2160;

bool deviceDimensionFits(int value) =>
    value >= deviceViewportMin && value <= deviceViewportMax;

bool deviceViewportFits(int width, int height) =>
    deviceDimensionFits(width) &&
    deviceDimensionFits(height) &&
    width * height <= deviceViewportMaxArea;

typedef DeviceSize = ({int width, int height});

DeviceViewport withSize(DeviceViewport base, int width, int height) =>
    (width: width, height: height, preset: null, aspectRatio: base.aspectRatio);

DeviceSize sizeAtAspectRatio(
  double desired,
  double ratio, {
  required bool byWidth,
}) {
  double primaryOf(double secondary) =>
      byWidth ? secondary * ratio : secondary / ratio;
  num secondaryOf(num primary) => byWidth ? primary / ratio : primary * ratio;
  final minimum = math
      .max(
        deviceViewportMin.toDouble(),
        primaryOf(deviceViewportMin.toDouble()),
      )
      .ceil();
  final maximum = math
      .min(
        math.min(
          deviceViewportMax.toDouble(),
          primaryOf(deviceViewportMax.toDouble()),
        ),
        math.sqrt(primaryOf(deviceViewportMaxArea.toDouble())),
      )
      .floor();
  var primary = math.min(maximum, math.max(minimum, desired.round()));
  var secondary = secondaryOf(primary).round();
  while (primary * secondary > deviceViewportMaxArea && primary > minimum) {
    primary -= 1;
    secondary = secondaryOf(primary).round();
  }
  return byWidth
      ? (width: primary, height: secondary)
      : (width: secondary, height: primary);
}

enum DeviceResizeEdge {
  west(-1, 0),
  east(1, 0),
  south(0, 1),
  southWest(-1, 1),
  southEast(1, 1);

  const DeviceResizeEdge(this.sx, this.sy);

  final double sx;
  final double sy;
}

int clampDeviceDimension(double value) =>
    math.min(deviceViewportMax, math.max(deviceViewportMin, value.round()));

DeviceSize resizeFreeform(
  DeviceSize start,
  Offset delta,
  DeviceResizeEdge edge, {
  double? aspectRatio,
}) {
  final horizontal = edge.sx * delta.dx;
  final vertical = edge.sy * delta.dy;
  final desiredWidth = start.width.toDouble() + horizontal;
  final desiredHeight = start.height.toDouble() + vertical;
  if (aspectRatio != null) {
    final controlsWidth = horizontal != 0 || (edge.sx != 0 && edge.sy == 0);
    final controlsHeight = vertical != 0 || (edge.sy != 0 && edge.sx == 0);
    final byWidth = controlsWidth != controlsHeight
        ? controlsWidth
        : (desiredWidth - start.width).abs() / start.width >=
              (desiredHeight - start.height).abs() / start.height;
    return sizeAtAspectRatio(
      byWidth ? desiredWidth : desiredHeight,
      aspectRatio,
      byWidth: byWidth,
    );
  }
  var width = clampDeviceDimension(desiredWidth);
  var height = clampDeviceDimension(desiredHeight);
  if (width * height <= deviceViewportMaxArea) {
    return (width: width, height: height);
  }
  if (horizontal.abs() >= vertical.abs()) {
    width = math.max(deviceViewportMin, deviceViewportMaxArea ~/ height);
  } else {
    height = math.max(deviceViewportMin, deviceViewportMaxArea ~/ width);
  }
  return (width: width, height: height);
}

double trailingFollow(double trailing, double grown) =>
    math.max(0.0, trailing - grown);

({double slack, double scroll}) westFollow({
  required double slack,
  required double scroll,
  required double inward,
}) => inward >= 0
    ? (slack: slack + inward, scroll: scroll)
    : (slack: slack, scroll: scroll - inward);

double _fromEnd(double start, double pointer, double available) {
  final startEdge = start < available ? (available + start) / 2 : start;
  final targetEdge = startEdge + pointer;
  return targetEdge <= available ? targetEdge * 2 - available : targetEdge;
}

double _fromStart(double start, double pointer, double available) {
  if (start > available) {
    final distanceToFit = start - available;
    return pointer <= distanceToFit
        ? start - pointer
        : available - (pointer - distanceToFit) * 2;
  }
  final targetEdge = (available - start) / 2 + pointer;
  return targetEdge >= 0 ? available - targetEdge * 2 : available - targetEdge;
}

DeviceSize resizeFromRail(
  DeviceSize start,
  Offset pointer,
  Size available,
  DeviceResizeEdge edge, {
  double? aspectRatio,
}) {
  final startWidth = start.width.toDouble();
  final startHeight = start.height.toDouble();
  final desiredWidth = edge.sx > 0
      ? _fromEnd(startWidth, pointer.dx, available.width)
      : edge.sx < 0
      ? _fromStart(startWidth, pointer.dx, available.width)
      : startWidth;
  final desiredHeight = edge.sy > 0
      ? _fromEnd(startHeight, pointer.dy, available.height)
      : startHeight;
  return resizeFreeform(
    start,
    Offset(
      edge.sx * (desiredWidth - startWidth),
      edge.sy * (desiredHeight - startHeight),
    ),
    edge,
    aspectRatio: aspectRatio,
  );
}
