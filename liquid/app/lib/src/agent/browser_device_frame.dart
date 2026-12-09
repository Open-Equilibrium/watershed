import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../browser/browser_viewport.dart';
import 'browser_device_handles.dart';

const browserToolbarHeight = 38.0;
const _frameInset = deviceHandleRail;

DeviceViewport responsiveDeviceViewport(Size panel) => (
  width: clampDeviceDimension(panel.width - 2 * _frameInset),
  height: clampDeviceDimension(
    panel.height - browserToolbarHeight - _frameInset,
  ),
  preset: null,
  aspectRatio: null,
);

Size _frameArea(Size panel) => Size(
  math.max(0.0, panel.width - 2 * _frameInset),
  math.max(0.0, panel.height - _frameInset),
);

Offset deviceFrameOrigin(DeviceViewport viewport, Size panel, double slack) {
  final area = _frameArea(panel);
  return Offset(
    _frameInset +
        (viewport.width > area.width
            ? slack
            : math.max(0.0, (area.width - viewport.width) / 2)),
    math.max(0.0, (area.height - viewport.height) / 2),
  );
}

class DeviceViewportFrame extends StatelessWidget {
  const DeviceViewportFrame({
    super.key,
    required this.viewport,
    required this.onChanged,
    required this.scroll,
    required this.child,
  });

  final DeviceViewport viewport;
  final ValueChanged<DeviceViewport> onChanged;
  final DeviceScroll scroll;
  final Widget child;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: scroll,
    builder: (context, _) => LayoutBuilder(
      builder: (context, box) {
        final panel = box.biggest;
        final room = scroll.roomFor(viewport);
        final area = _frameArea(panel);
        final origin = deviceFrameOrigin(viewport, panel, room.left);
        final width = viewport.width.toDouble();
        final height = viewport.height.toDouble();
        final contentWidth = math.max(
          panel.width,
          origin.dx +
              width +
              deviceHandleRail +
              (width > area.width ? room.right : 0.0),
        );
        final contentHeight = math.max(
          panel.height,
          origin.dy +
              height +
              deviceHandleRail +
              (height > area.height ? room.bottom : 0.0),
        );
        return Stack(
          children: [
            SingleChildScrollView(
              controller: scroll.vertical,
              child: SizedBox(
                height: contentHeight,
                child: SingleChildScrollView(
                  controller: scroll.horizontal,
                  scrollDirection: Axis.horizontal,
                  child: SizedBox(
                    width: contentWidth,
                    height: contentHeight,
                    child: Stack(
                      children: [
                        Positioned(
                          left: origin.dx,
                          top: origin.dy,
                          child: SizedBox(
                            width: width,
                            height: height,
                            child: child,
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
            Positioned.fill(
              child: DeviceResizeHandles(
                viewport: viewport,
                drawn: Rect.fromLTWH(
                  origin.dx - scroll.offset.dx,
                  origin.dy - scroll.offset.dy,
                  width,
                  height,
                ),
                scroll: scroll,
                area: area,
                onChanged: onChanged,
              ),
            ),
          ],
        );
      },
    ),
  );
}
