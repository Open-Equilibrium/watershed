import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../browser/browser_viewport.dart';
import '../controls.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

const _frameInset = WsMetrics.space3;
const _toolbarHeight = 38.0;

DeviceViewport responsiveDeviceViewport(Size panel) => (
  width: _fitDimension(panel.width - 2 * _frameInset),
  height: _fitDimension(panel.height - _toolbarHeight - _frameInset),
);

int _fitDimension(double value) =>
    math.min(deviceViewportMax, math.max(deviceViewportMin, value.round()));

class DeviceViewportFrame extends StatelessWidget {
  const DeviceViewportFrame({
    super.key,
    required this.viewport,
    required this.child,
  });

  final DeviceViewport viewport;
  final Widget child;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(
      _frameInset,
      0,
      _frameInset,
      _frameInset,
    ),
    child: Center(
      child: FittedBox(
        fit: BoxFit.scaleDown,
        child: SizedBox(
          width: viewport.width.toDouble(),
          height: viewport.height.toDouble(),
          child: child,
        ),
      ),
    ),
  );
}

class BrowserDeviceToolbar extends StatelessWidget {
  const BrowserDeviceToolbar({super.key, required this.onClose});

  final VoidCallback onClose;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      key: const Key('browser device toolbar'),
      height: _toolbarHeight,
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
      decoration: BoxDecoration(
        border: Border(bottom: BorderSide(color: ws.border)),
      ),
      child: Row(
        children: [
          const Spacer(),
          LiquidIconButton(
            icon: LucideIcons.x,
            tooltip: 'Close device toolbar',
            onPressed: onClose,
          ),
        ],
      ),
    );
  }
}
