import 'package:flutter/material.dart';

import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'rail.dart';

const double sideInset = 10;

const sideRowShape = _InsetRow();

class _InsetRow extends ShapeBorder {
  const _InsetRow();

  static const _inset = EdgeInsets.symmetric(vertical: 2);

  RRect _round(Rect rect) => RRect.fromRectAndRadius(
    _inset.deflateRect(rect),
    const Radius.circular(WsMetrics.radius),
  );

  @override
  EdgeInsetsGeometry get dimensions => EdgeInsets.zero;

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

class HeadingButton extends StatelessWidget {
  const HeadingButton({
    super.key,
    required this.tooltip,
    required this.onPressed,
    this.shown = true,
  });

  final String tooltip;
  final VoidCallback? onPressed;
  final bool shown;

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
          radius: _size / 2,
          child: Container(
            width: _size,
            height: _size,
            alignment: Alignment.center,
            decoration: BoxDecoration(
              color: hovered ? ws.hover : null,
              shape: BoxShape.circle,
            ),
            child: Icon(
              LucideIcons.plus,
              size: WsMetrics.iconSm,
              color: ws.textMuted,
            ),
          ),
        ),
      ),
    );
  }
}
