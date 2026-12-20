import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'theme.dart';
import 'tokens.g.dart';

enum GlassRim { neutral, tide, person }

final reduceTransparency = ValueNotifier(false);
final increaseContrast = ValueNotifier(false);

const _accessibility = MethodChannel('liquid/accessibility');

Future<void> watchAccessibility() async {
  _accessibility.setMethodCallHandler((call) async {
    switch (call.method) {
      case 'reduceTransparency':
        reduceTransparency.value = call.arguments == true;
      case 'increaseContrast':
        increaseContrast.value = call.arguments == true;
    }
  });
  try {
    reduceTransparency.value =
        await _accessibility.invokeMethod<bool>('reduceTransparency') ?? false;
    increaseContrast.value =
        await _accessibility.invokeMethod<bool>('increaseContrast') ?? false;
  } on MissingPluginException {
    reduceTransparency.value = false;
    increaseContrast.value = false;
  }
}

class Glass extends StatelessWidget {
  const Glass({
    super.key,
    this.rim = GlassRim.neutral,
    this.composer = false,
    required this.child,
  });

  final GlassRim rim;

  final bool composer;
  final Widget child;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([reduceTransparency, increaseContrast]),
    builder: (context, _) => _pane(
      context,
      reduceTransparency.value ||
          increaseContrast.value ||
          MediaQuery.highContrastOf(context),
    ),
  );

  Widget _pane(BuildContext context, bool opaque) {
    final ws = context.ws;
    final radius = BorderRadius.circular(WsMetrics.radius);
    final edge = switch (rim) {
      GlassRim.neutral => opaque ? ws.borderStrong : ws.glassRim,
      GlassRim.tide => opaque ? ws.tide : ws.rimTide,
      GlassRim.person => opaque ? ws.person : ws.rimPerson,
    };
    final pane = ColoredBox(
      color: opaque
          ? ws.glassOpaque
          : composer
          ? ws.glassComposer
          : ws.glass,
      child: opaque
          ? child
          : Stack(
              fit: StackFit.passthrough,
              children: [
                child,
                Positioned(
                  top: 0,
                  left: 0,
                  right: 0,
                  height: 1,
                  child: ColoredBox(color: ws.glassSpec),
                ),
              ],
            ),
    );
    return CustomPaint(
      painter: opaque ? null : _OuterShadow(ws.shadow, radius),
      child: DecoratedBox(
        position: DecorationPosition.foreground,
        decoration: BoxDecoration(
          borderRadius: radius,
          border: Border.all(color: edge),
        ),
        child: ClipRRect(
          borderRadius: radius,
          child: opaque
              ? pane
              : BackdropFilter(
                  filter: ui.ImageFilter.compose(
                    outer: _saturate(
                      composer
                          ? ws.glassComposerSaturation
                          : ws.glassSaturation,
                    ),
                    inner: ui.ImageFilter.blur(
                      sigmaX: composer
                          ? ws.glassComposerBlur
                          : WsMetrics.glassBlur,
                      sigmaY: composer
                          ? ws.glassComposerBlur
                          : WsMetrics.glassBlur,
                    ),
                  ),
                  child: pane,
                ),
        ),
      ),
    );
  }
}

ColorFilter _saturate(double s) => ColorFilter.matrix([
  0.213 + 0.787 * s,
  0.715 - 0.715 * s,
  0.072 - 0.072 * s,
  0,
  0,
  0.213 - 0.213 * s,
  0.715 + 0.285 * s,
  0.072 - 0.072 * s,
  0,
  0,
  0.213 - 0.213 * s,
  0.715 - 0.715 * s,
  0.072 + 0.928 * s,
  0,
  0,
  0,
  0,
  0,
  1,
  0,
]);

class _OuterShadow extends CustomPainter {
  const _OuterShadow(this.shadows, this.radius);

  final List<BoxShadow> shadows;
  final BorderRadius radius;

  @override
  void paint(Canvas canvas, Size size) {
    final box = radius.toRRect(Offset.zero & size);
    final reach = shadows.fold(
      0.0,
      (most, shadow) => math.max(
        most,
        shadow.offset.distance + shadow.spreadRadius + 2 * shadow.blurRadius,
      ),
    );
    canvas.clipPath(
      Path()
        ..fillType = PathFillType.evenOdd
        ..addRect(box.outerRect.inflate(reach))
        ..addRRect(box),
    );
    for (final shadow in shadows) {
      canvas.drawRRect(
        box.shift(shadow.offset).inflate(shadow.spreadRadius),
        shadow.toPaint(),
      );
    }
  }

  @override
  bool shouldRepaint(_OuterShadow old) =>
      old.shadows != shadows || old.radius != radius;
}
