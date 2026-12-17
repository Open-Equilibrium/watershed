import 'package:flutter/material.dart';

import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../theme/tumbled.dart';

const double railWidth = 68;

class ChromeButton extends StatefulWidget {
  const ChromeButton({
    super.key,
    required this.label,
    required this.onPressed,
    required this.builder,
    this.tooltip,
    this.selected,
    this.expanded,
    this.cursor = SystemMouseCursors.click,
  });

  final String label;
  final String? tooltip;
  final VoidCallback onPressed;
  final bool? selected;
  final bool? expanded;
  final MouseCursor cursor;
  final Widget Function(BuildContext context, bool hovered, bool focused)
  builder;

  @override
  State<ChromeButton> createState() => _ChromeButtonState();
}

class _ChromeButtonState extends State<ChromeButton> {
  var _hovered = false;
  var _focused = false;

  @override
  Widget build(BuildContext context) {
    final button = Semantics(
      button: true,
      selected: widget.selected,
      expanded: widget.expanded,
      label: widget.label,
      child: ExcludeSemantics(
        child: FocusableActionDetector(
          mouseCursor: widget.cursor,
          onShowHoverHighlight: (hovered) =>
              setState(() => _hovered = hovered),
          onShowFocusHighlight: (focused) =>
              setState(() => _focused = focused),
          actions: {
            ActivateIntent: CallbackAction<ActivateIntent>(
              onInvoke: (_) => widget.onPressed(),
            ),
          },
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: widget.onPressed,
            child: widget.builder(context, _hovered, _focused),
          ),
        ),
      ),
    );
    return switch (widget.tooltip) {
      final tip? => Tooltip(message: tip, child: button),
      null => button,
    };
  }
}

class FocusRing extends StatelessWidget {
  const FocusRing({
    super.key,
    required this.shown,
    required this.radius,
    required this.child,
  });

  final bool shown;
  final double radius;
  final Widget child;

  @override
  Widget build(BuildContext context) => CustomPaint(
    foregroundPainter: shown
        ? _RingPainter(color: context.ws.focus, radius: radius)
        : null,
    child: child,
  );
}

class _RingPainter extends CustomPainter {
  const _RingPainter({required this.color, required this.radius});

  final Color color;
  final double radius;

  static const _gap = WsMetrics.focusWidth;

  @override
  void paint(Canvas canvas, Size size) {
    const inset = _gap + WsMetrics.focusWidth / 2;
    final rect = (Offset.zero & size).inflate(inset);
    final round = (radius + inset).clamp(0, rect.shortestSide / 2).toDouble();
    canvas.drawRRect(
      RRect.fromRectAndRadius(rect, Radius.circular(round)),
      Paint()
        ..color = color
        ..style = PaintingStyle.stroke
        ..strokeWidth = WsMetrics.focusWidth,
    );
  }

  @override
  bool shouldRepaint(_RingPainter old) =>
      old.color != color || old.radius != radius;
}

class SidebarToggle extends StatelessWidget {
  const SidebarToggle({super.key, required this.shown, required this.onToggle});

  final bool shown;
  final VoidCallback onToggle;

  static const _size = 28.0;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final label = shown ? 'Hide sidebar' : 'Show sidebar';
    return ChromeButton(
      label: label,
      tooltip: label,
      expanded: shown,
      onPressed: onToggle,
      builder: (context, hovered, focused) => FocusRing(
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
          child: Tumbled(TumbledGlyph.sidebar, color: ws.textMuted),
        ),
      ),
    );
  }
}
