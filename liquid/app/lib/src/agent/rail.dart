import 'package:flutter/material.dart';

import '../controls.dart';
import '../shortcuts/keymap.dart';
import '../theme/logo.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../theme/tumbled.dart';
import 'title_bar.dart';

const double railWidth = 68;
const _markSize = 26.0;

enum RailItem(final String label, final TumbledGlyph glyph) {
  library('Library', .library),
  messages('Messages', .messages),
  capabilities('Capabilities', .capabilities),
}

class const Rail({
  super.key,
  required final List<RailItem> items,
  required final RailItem selected,
  required final ValueChanged<RailItem> onSelect,
  required final VoidCallback onSettings,
  final Widget? trash,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => SizedBox(
    width: railWidth,
    child: Padding(
      padding: .only(
        top: (WsMetrics.rowHeader - _markSize) / 2 + windowButtonsRoom,
        bottom: 10,
      ),
      child: Column(
        spacing: 2,
        children: [
          const Padding(
            padding: .only(bottom: 14),
            child: LiquidMark(size: _markSize),
          ),
          for (final item in items)
            if (item != .capabilities)
              _RailButton(
                glyph: item.glyph,
                label: item.label,
                selected: item == selected,
                onPressed: () => onSelect(item),
              ),
          const Spacer(),
          ?trash,
          if (trash != null && !items.contains(RailItem.capabilities))
            Tooltip(
              message: 'Capabilities belong to a Workspace',
              child: Semantics(
                label: 'Capabilities',
                enabled: false,
                child: SizedBox(
                  height: 38,
                  child: Center(
                    child: Tumbled(
                      .capabilities,
                      size: 20,
                      color: context.ws.textDisabled,
                    ),
                  ),
                ),
              ),
            ),
          if (items.contains(RailItem.capabilities))
            _RailButton(
              glyph: .capabilities,
              label: RailItem.capabilities.label,
              shown: false,
              selected: selected == .capabilities,
              onPressed: () => onSelect(.capabilities),
            ),
          _RailButton(
            glyph: .settings,
            label: 'Settings',
            shown: false,
            hint: Keymap.of(context).label(.settings),
            onPressed: onSettings,
          ),
        ],
      ),
    ),
  );
}

class const _RailButton({
  required final TumbledGlyph glyph,
  required final String label,
  required final VoidCallback onPressed,
  final bool selected = false,
  final bool shown = true,
  final String? hint,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final ink = selected ? ws.text : ws.textMuted;
    return ChromeButton(
      label: label,
      tooltip: shown ? null : label,
      selected: shown || selected ? selected : null,
      onPressed: onPressed,
      builder: (context, hovered, focused) => CustomPaint(
        painter: selected ? _PoolPainter(ws.pool) : null,
        child: SizedBox(
          width: 58,
          child: Padding(
            padding: const .symmetric(vertical: WsMetrics.space1),
            child: Column(
              mainAxisSize: .min,
              spacing: 2,
              children: [
                Stack(
                  clipBehavior: .none,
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
      shape: const StadiumBorder(),
      child: Container(
        width: 42,
        height: 30,
        alignment: .center,
        decoration: BoxDecoration(
          color: hovered ? ws.hover : null,
          borderRadius: .circular(15),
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

class const _PoolPainter(final Color color) extends CustomPainter {
  static const _width = 84.0;
  static const _height = 66.0;

  @override
  void paint(Canvas canvas, Size size) {
    const radius = _height / 2;
    final circle = Rect.fromCircle(center: .zero, radius: radius);
    canvas
      ..save()
      ..translate(size.width / 2, size.height / 2)
      ..scale(_width / _height, 1)
      ..drawCircle(
        .zero,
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

class const SidebarToggle({
  super.key,
  required final bool shown,
  required final VoidCallback onToggle,
}) extends StatelessWidget {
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
        shape: const CircleBorder(),
        child: Container(
          width: _size,
          height: _size,
          alignment: .center,
          decoration: BoxDecoration(
            color: hovered ? ws.hover : null,
            shape: .circle,
          ),
          child: Tumbled(.sidebar, color: ws.textMuted),
        ),
      ),
    );
  }
}
