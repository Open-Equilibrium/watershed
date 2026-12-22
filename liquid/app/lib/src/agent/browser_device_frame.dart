import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../browser/browser_viewport.dart';
import 'browser_device_handles.dart';

const browserToolbarHeight = 38.0;
const _frameInset = deviceHandleRail;

DeviceViewport responsiveDeviceViewport(Size panel, {double zoom = 1}) => (
  width: clampDeviceDimension((panel.width - 2 * _frameInset) / zoom),
  height: clampDeviceDimension(
    (panel.height - browserToolbarHeight - _frameInset) / zoom,
  ),
  preset: null,
  aspectRatio: null,
);

class DeviceViewportFrame extends StatelessWidget {
  const DeviceViewportFrame({
    super.key,
    required this.viewport,
    required this.zoom,
    required this.onChanged,
    required this.child,
  });

  final DeviceViewport viewport;
  final double zoom;
  final ValueChanged<DeviceViewport> onChanged;
  final Widget child;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) {
      final area = Size(
        math.max(1, box.maxWidth - 2 * _frameInset),
        math.max(1, box.maxHeight - _frameInset),
      );
      final page = Size(viewport.width * zoom, viewport.height * zoom);
      final fit = math.min(
        1.0,
        math.min(area.width / page.width, area.height / page.height),
      );
      final size = page * fit;
      final drawn =
          Offset(
            _frameInset + (area.width - size.width) / 2,
            (area.height - size.height) / 2,
          ) &
          size;
      return Stack(
        children: [
          Positioned.fromRect(rect: drawn, child: child),
          Positioned.fill(
            child: DeviceResizeHandles(
              viewport: viewport,
              drawn: drawn,
              scale: zoom * fit,
              area: area,
              onChanged: onChanged,
            ),
          ),
        ],
      );
    },
  );
}
