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

bool deviceViewportFits(int width, int height) =>
    width >= deviceViewportMin &&
    width <= deviceViewportMax &&
    height >= deviceViewportMin &&
    height <= deviceViewportMax &&
    width * height <= deviceViewportMaxArea;
