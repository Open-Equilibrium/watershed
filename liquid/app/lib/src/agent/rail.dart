import 'package:flutter/material.dart';

import '../controls.dart';
import '../shortcuts/keymap.dart';
import '../theme/logo.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../theme/tumbled.dart';

const double railWidth = 68;

enum RailItem {
  library('Library', TumbledGlyph.library),
  messages('Messages', TumbledGlyph.messages);

  const RailItem(this.label, this.glyph);

  final String label;
  final TumbledGlyph glyph;
}

class Rail extends StatelessWidget {
  const Rail({
    super.key,
    required this.items,
    required this.selected,
    required this.onSelect,
    required this.onSettings,
  });

  final List<RailItem> items;
  final RailItem selected;
  final ValueChanged<RailItem> onSelect;
  final VoidCallback onSettings;

  @override
  Widget build(BuildContext context) => SizedBox(
    width: railWidth,
    child: Padding(
      padding: const EdgeInsets.only(top: 50, bottom: 10),
      child: Column(
        spacing: 2,
        children: [
          const Padding(
            padding: EdgeInsets.only(bottom: 14),
            child: LiquidMark(size: 26),
          ),
          for (final item in items)
            _RailButton(
              glyph: item.glyph,
              label: item.label,
              selected: item == selected,
              onPressed: () => onSelect(item),
            ),
          const Spacer(),
          _RailButton(
            glyph: TumbledGlyph.settings,
            label: 'Settings',
            shown: false,
            hint: Keymap.of(context).label(Command.settings),
            onPressed: onSettings,
          ),
        ],
      ),
    ),
  );
}

class _RailButton extends StatelessWidget {
  const _RailButton({
    required this.glyph,
    required this.label,
    required this.onPressed,
    this.selected = false,
    this.shown = true,
    this.hint,
  });

  final TumbledGlyph glyph;
  final String label;
  final bool selected;
  final bool shown;
  final String? hint;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final ink = selected ? ws.text : ws.textMuted;
    return ChromeButton(
      label: label,
      tooltip: shown ? null : label,
      selected: shown ? selected : null,
      onPressed: onPressed,
      builder: (context, hovered, focused) => CustomPaint(
        painter: selected ? _PoolPainter(ws.pool) : null,
        child: SizedBox(
          width: 58,
          child: Padding(
            padding: const EdgeInsets.symmetric(vertical: WsMetrics.space1),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              spacing: 2,
              children: [
                Stack(
                  clipBehavior: Clip.none,
                  children: [
                    _icon(context, hovered, focused),
                    if (hint case final hint?)
                      Positioned(
                        right: 0,
                        top: 0,
                        bottom: 0,
                        child: Hint(hint),
                      ),
                  ],
                ),
                if (shown)
                  SizedBox(
                    height: WsMetrics.lhSmallDense,
                    child: OverflowBox(
                      maxWidth: railWidth,
                      child: Text(
                        label,
                        maxLines: 1,
                        softWrap: false,
                        style: TextStyle(
                          color: ink,
                          fontSize: WsMetrics.fsSmall,
                          height: WsMetrics.lhSmallDense / WsMetrics.fsSmall,
                          fontWeight: selected
                              ? WsMetrics.fwSemibold
                              : WsMetrics.fwRegular,
                        ),
                      ),
                    ),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Widget _icon(BuildContext context, bool hovered, bool focused) {
    final ws = context.ws;
    return FocusRing(
      shown: focused,
      radius: 15,
      child: Container(
        width: 42,
        height: 30,
        alignment: Alignment.center,
        decoration: BoxDecoration(
          color: hovered ? ws.hover : null,
          borderRadius: BorderRadius.circular(15),
        ),
        child: Tumbled(
          glyph,
          size: 20,
          color: selected ? ws.text : ws.textMuted,
          solid: selected,
          knock: hovered ? ws.hover : ws.iconKnock,
        ),
      ),
    );
  }
}

class _PoolPainter extends CustomPainter {
  const _PoolPainter(this.color);

  final Color color;

  static const _width = 84.0;
  static const _height = 66.0;

  @override
  void paint(Canvas canvas, Size size) {
    const radius = _height / 2;
    final circle = Rect.fromCircle(center: Offset.zero, radius: radius);
    canvas
      ..save()
      ..translate(size.width / 2, size.height / 2)
      ..scale(_width / _height, 1)
      ..drawCircle(
        Offset.zero,
        radius,
        Paint()
          ..shader = RadialGradient(colors: [color, color.withValues(alpha: 0)])
              .createShader(circle),
      )
      ..restore();
  }

  @override
  bool shouldRepaint(_PoolPainter old) => old.color != color;
}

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
          onShowHoverHighlight: (hovered) => setState(() => _hovered = hovered),
          onShowFocusHighlight: (focused) => setState(() => _focused = focused),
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
