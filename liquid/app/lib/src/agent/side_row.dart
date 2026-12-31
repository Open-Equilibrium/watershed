import 'package:flutter/material.dart';

import '../controls.dart';
import '../theme/glass.dart' show increaseContrast;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/open_aside.dart';
import 'narrow_window.dart';

const double sideInset = 10;

const double sideIcon = 22;

const sideRowShape = _InsetRow();

class const SideTap({
  super.key,
  required final VoidCallback onTap,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Shortcuts(
    shortcuts: activateKeys,
    child: OpensRow(
      onOpen: onTap,
      builder: (context, onTap) =>
          InkButton(onTap: onTap, customBorder: sideRowShape, child: child),
    ),
  );
}

class const SideLine({
  super.key,
  required final VoidCallback onTap,
  required final List<Widget> children,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => SideTap(
    onTap: onTap,
    child: Container(
      height: WsMetrics.rowSide,
      padding: const .symmetric(horizontal: sideInset),
      child: Row(children: children),
    ),
  );
}

class const _InsetRow() extends ShapeBorder {
  static const _inset = EdgeInsets.symmetric(vertical: 2);

  RRect _round(Rect rect) => .fromRectAndRadius(
    _inset.deflateRect(rect),
    const .circular(WsMetrics.radius),
  );

  @override
  EdgeInsetsGeometry get dimensions => .zero;

  @override
  Path getInnerPath(Rect rect, {TextDirection? textDirection}) =>
      getOuterPath(rect);

  @override
  Path getOuterPath(Rect rect, {TextDirection? textDirection}) =>
      Path()..addRRect(_round(rect));

  @override
  void paint(Canvas canvas, Rect rect, {TextDirection? textDirection}) {}

  @override
  ShapeBorder scale(double t) => this;
}

class const HeadingButton({
  super.key,
  required final String tooltip,
  required final VoidCallback? onPressed,
  final bool shown = true,
}) extends StatelessWidget {
  static const _size = 24.0;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return ChromeButton(
      label: tooltip,
      tooltip: tooltip,
      onPressed: onPressed ?? () {},
      builder: (context, hovered, focused) => Opacity(
        opacity: shown || focused ? 1 : 0,
        child: FocusRing(
          shown: focused,
          shape: const CircleBorder(),
          child: Container(
            width: _size,
            height: _size,
            alignment: .center,
            decoration: BoxDecoration(
              color: hovered ? ws.hover : null,
              shape: .circle,
            ),
            child: SmallIcon(LucideIcons.plus, ws.textMuted),
          ),
        ),
      ),
    );
  }
}

class const SoftStart({super.key, required final Widget child})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    if (context.findAncestorWidgetOfExactType<SidebarOver>() != null) {
      return DecoratedBox(
        decoration: ShapeDecoration(color: ws.card, shape: sideRowShape),
        child: child,
      );
    }
    return ListenableBuilder(
      listenable: increaseContrast,
      builder: (context, _) => CustomPaint(
        painter: SoftStartPainter(
          card: ws.card,
          edge: ws.borderStrong,
          solid: increaseContrast.value || MediaQuery.highContrastOf(context),
          rtl: Directionality.of(context) == .rtl,
        ),
        child: child,
      ),
    );
  }
}

class const SoftStartPainter({
  required final Color card,
  required final Color edge,
  required final bool solid,
  required final bool rtl,
}) extends CustomPainter {
  static const _inset = 2.0;
  static const _beyond = WsMetrics.space4;
  static const _gap = WsMetrics.space3;
  static const _fade = 21.0;
  static const _wide = 30.0;
  static const _rise = 14.0;

  static final _light = Path()
    ..moveTo(7, 21)
    ..cubicTo(11, 21.5, 11, 24, 16, 24)
    ..quadraticBezierTo(25, 24, 29.6, 10)
    ..quadraticBezierTo(27.5, 28, 16, 28)
    ..cubicTo(11, 28, 11, 23, 7, 21)
    ..close();

  static const _row = WsMetrics.rowSide - 2 * _inset;

  static final _rowWave = _shape(_row);

  static Path _wave(double band) => band == _row ? _rowWave : _shape(band);

  static Path _shape(double band) {
    final d = band - _row;
    return Path()
      ..moveTo(0, 14)
      ..cubicTo(8, 14, 8, 20, 15, 20)
      ..cubicTo(23, 20, 30, 17, 30, 0)
      ..lineTo(30, 56 + d)
      ..cubicTo(30, 39 + d, 23, 36 + d, 15, 36 + d)
      ..cubicTo(8, 36 + d, 8, 42 + d, 0, 42 + d)
      ..close();
  }

  @override
  void paint(Canvas canvas, Size size) {
    final width = size.width + _beyond;
    const top = _inset;
    final bottom = size.height - _inset;
    final body = Rect.fromLTRB(0, top, width - _fade, bottom);
    final fill = Paint()..color = card;
    canvas.save();
    if (rtl) {
      canvas
        ..translate(size.width, 0)
        ..scale(-1, 1);
    }
    if (solid) {
      const round = Radius.circular(WsMetrics.radius);
      canvas.drawRRect(
        .fromRectAndCorners(body, topLeft: round, bottomLeft: round),
        fill,
      );
    } else {
      canvas.drawRect(
        body,
        Paint()
          ..shader = LinearGradient(
            colors: [card.withValues(alpha: 0), card],
            stops: const [0, 0.55],
          ).createShader(.fromLTRB(0, top, width, bottom)),
      );
    }
    canvas
      ..translate(width + _gap - _wide, top - _rise)
      ..drawPath(_wave(bottom - top), fill)
      ..drawPath(_light, Paint()..color = edge.withValues(alpha: 0.34))
      ..restore();
  }

  @override
  bool shouldRepaint(SoftStartPainter old) =>
      old.card != card ||
      old.edge != edge ||
      old.solid != solid ||
      old.rtl != rtl;
}

class const SideReach() extends CustomClipper<Rect> {
  static const _reach = WsMetrics.space4 + WsMetrics.space3;

  @override
  Rect getClip(Size size) =>
      .fromLTRB(-_reach, 0, size.width + _reach, size.height);

  @override
  bool shouldReclip(SideReach old) => false;
}
