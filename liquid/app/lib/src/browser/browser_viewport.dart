import 'dart:math' as math;

const deviceViewportMin = 240;
const deviceViewportMax = 3840;

class const DevicePreset(
  final String label,
  final int width,
  final int height,
  final String id,
) {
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

int clampDeviceDimension(double value) =>
    math.min(deviceViewportMax, math.max(deviceViewportMin, value.round()));
