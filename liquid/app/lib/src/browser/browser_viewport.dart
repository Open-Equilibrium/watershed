import 'dart:math' as math;

const deviceViewportMin = 240;
const deviceViewportMax = 3840;

class DevicePreset {
  const DevicePreset(this.label, this.width, this.height);

  final String label;
  final int width;
  final int height;

  String get detail => '$width × $height';
}

const devicePresets = <DevicePreset>[
  DevicePreset('iPhone SE', 375, 667),
  DevicePreset('iPhone XR', 414, 896),
  DevicePreset('iPhone 12 Pro', 390, 844),
  DevicePreset('iPhone 14 Pro Max', 430, 932),
  DevicePreset('Pixel 7', 412, 915),
  DevicePreset('Samsung Galaxy S8+', 360, 740),
  DevicePreset('Samsung Galaxy S20 Ultra', 412, 915),
  DevicePreset('iPad Mini', 768, 1024),
  DevicePreset('iPad Air', 820, 1180),
  DevicePreset('iPad Pro', 1024, 1366),
  DevicePreset('Surface Pro 7', 912, 1368),
  DevicePreset('Surface Duo', 540, 720),
  DevicePreset('Galaxy Z Fold 5', 344, 882),
  DevicePreset('Asus Zenbook Fold', 853, 1280),
  DevicePreset('Samsung Galaxy A51/71', 412, 914),
  DevicePreset('Nest Hub', 1024, 600),
  DevicePreset('Nest Hub Max', 1280, 800),
];

typedef DeviceViewport = ({int width, int height, DevicePreset? preset});

const deviceViewportMaxArea = 3840 * 2160;

bool deviceDimensionFits(int value) =>
    value >= deviceViewportMin && value <= deviceViewportMax;

bool deviceViewportFits(int width, int height) =>
    deviceDimensionFits(width) &&
    deviceDimensionFits(height) &&
    width * height <= deviceViewportMaxArea;

typedef DeviceSize = ({int width, int height});

DeviceSize sizeAtAspectRatio(
  double desired,
  double ratio, {
  required bool byWidth,
}) {
  if (byWidth) {
    final minimum = math
        .max(deviceViewportMin * ratio, deviceViewportMin.toDouble())
        .ceil();
    final maximum = math
        .min(
          math.min(deviceViewportMax * ratio, deviceViewportMax.toDouble()),
          math.sqrt(deviceViewportMaxArea * ratio),
        )
        .floor();
    var width = math.min(maximum, math.max(minimum, desired.round()));
    var height = (width / ratio).round();
    while (width * height > deviceViewportMaxArea && width > minimum) {
      width -= 1;
      height = (width / ratio).round();
    }
    return (width: width, height: height);
  }
  final minimum = math
      .max(deviceViewportMin / ratio, deviceViewportMin.toDouble())
      .ceil();
  final maximum = math
      .min(
        math.min(deviceViewportMax / ratio, deviceViewportMax.toDouble()),
        math.sqrt(deviceViewportMaxArea / ratio),
      )
      .floor();
  var height = math.min(maximum, math.max(minimum, desired.round()));
  var width = (height * ratio).round();
  while (width * height > deviceViewportMaxArea && height > minimum) {
    height -= 1;
    width = (height * ratio).round();
  }
  return (width: width, height: height);
}
