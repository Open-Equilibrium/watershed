import 'dart:io';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';

import 'theme.dart';
import 'tokens.g.dart';

enum GlassRim() {
  neutral,
  tide,
  person,
}

final reduceTransparency = ValueNotifier(false);
final increaseContrast = ValueNotifier(false);
final webPagesShown = ValueNotifier(0);

final _covers = <_Cover>{};

class const WebCover({required super.child, super.key})
    extends SingleChildRenderObjectWidget {
  static bool overlaps(Rect hole) => _covers.any(
    (cover) =>
        cover.shown &&
        cover.hasSize &&
        hole.overlaps(
          MatrixUtils.transformRect(
            cover.getTransformTo(null),
            cover.paintBounds,
          ),
        ),
  );
  @override
  RenderObject createRenderObject(BuildContext context) =>
      _Cover(Visibility.of(context));

  @override
  void updateRenderObject(BuildContext context, RenderObject renderObject) {
    (renderObject as _Cover).shown = Visibility.of(context);
  }
}

class _Cover(var bool shown) extends RenderProxyBox {
  @override
  void attach(PipelineOwner owner) {
    super.attach(owner);
    _covers.add(this);
  }

  @override
  void detach() {
    _covers.remove(this);
    super.detach();
  }
}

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

class const Glass({
  super.key,
  final GlassRim rim = .neutral,
  final bool composer = false,
  final bool dialog = false,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: .merge([reduceTransparency, increaseContrast, webPagesShown]),
    builder: (context, _) {
      final pane = _pane(
        context,
        dialog ||
            reduceTransparency.value ||
            increaseContrast.value ||
            webPagesShown.value > 0 ||
            MediaQuery.highContrastOf(context),
      );
      return Platform.isLinux && webPagesShown.value > 0
          ? WebCover(child: pane)
          : pane;
    },
  );

  Widget _pane(BuildContext context, bool opaque) {
    final ws = context.ws;
    final radius = BorderRadius.circular(WsMetrics.radius);
    final edge = switch (rim) {
      .neutral => opaque ? ws.borderStrong : ws.glassRim,
      .tide => opaque ? ws.tide : ws.rimTide,
      .person => opaque ? ws.person : ws.rimPerson,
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
              fit: .passthrough,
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
        position: .foreground,
        decoration: BoxDecoration(
          borderRadius: radius,
          border: .all(color: edge),
        ),
        child: ClipRRect(
          borderRadius: radius,
          child: opaque
              ? pane
              : BackdropFilter(
                  filter: .compose(
                    outer: saturation(
                      composer
                          ? ws.glassComposerSaturation
                          : ws.glassSaturation,
                    ),
                    inner: .blur(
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

ColorFilter saturation(double s) => .matrix([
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

class const _OuterShadow(
  final List<BoxShadow> shadows,
  final BorderRadius radius,
) extends CustomPainter {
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
        ..fillType = .evenOdd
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
