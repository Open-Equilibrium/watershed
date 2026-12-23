import 'package:flutter/material.dart';

import '../theme/text_figures.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/row_menu.dart';

class const StatisticsTable({
  super.key,
  required final List<String> headers,
  required final List<List<Widget>> rows,
  final ValueChanged<int>? onSelect,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    Widget cell(int column, Widget child) => column == 0
        ? SizedBox(width: 22, child: child)
        : column == 1
        ? Expanded(
            child: Align(alignment: .centerLeft, child: child),
          )
        : SizedBox(
            width: 72,
            child: Align(alignment: .centerRight, child: child),
          );
    Widget row(
      List<Widget> cells, {
      required bool header,
      VoidCallback? onTap,
    }) {
      final content = Container(
        padding: const .symmetric(vertical: 7),
        decoration: ruledBox(ws),
        child: Row(
          crossAxisAlignment: .start,
          children: [
            for (final (column, child) in cells.indexed) cell(column, child),
          ],
        ),
      );
      return header ? content : _BreakdownRow(onTap: onTap, child: content);
    }

    return Column(
      crossAxisAlignment: .stretch,
      children: [
        row([
          for (final label in headers)
            Text(label, style: smallStyle(ws.textFaint)),
        ], header: true),
        for (final (index, cells) in rows.indexed)
          row(
            cells,
            header: false,
            onTap: onSelect == null ? null : () => onSelect!(index),
          ),
      ],
    );
  }
}

class const StatisticsLegend(
  final List<(String, Color, String)> items, {
  super.key,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Wrap(
      spacing: 14,
      runSpacing: 4,
      children: [
        for (final (label, colour, value) in items)
          Row(
            mainAxisSize: .min,
            spacing: 5,
            children: [
              ColourDot(colour, size: 8, radius: 2),
              Text(label, style: smallStyle(ws.textFaint)),
              if (value.isNotEmpty)
                Text(value, style: smallStyle(ws.text).tabular),
            ],
          ),
      ],
    );
  }
}

class const ColourDot(
  final Color colour, {
  super.key,
  final double size = 8,
  final double radius = 4,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Container(
    width: size,
    height: size,
    decoration: BoxDecoration(color: colour, borderRadius: .circular(radius)),
  );
}

class const _BreakdownRow({
  required final VoidCallback? onTap,
  required final Widget child,
}) extends StatefulWidget {
  @override
  State<_BreakdownRow> createState() => _BreakdownRowState();
}

class _BreakdownRowState() extends State<_BreakdownRow> {
  bool _hovered = false;
  bool _focused = false;

  @override
  Widget build(BuildContext context) => HoverRegion(
    onHover: (hovered, _) {
      if (mounted) setState(() => _hovered = hovered);
    },
    child: InkWell(
      canRequestFocus: widget.onTap != null,
      onTap: widget.onTap,
      onFocusChange: (focused) {
        if (mounted) setState(() => _focused = focused);
      },
      mouseCursor: widget.onTap == null ? .defer : SystemMouseCursors.click,
      hoverColor: Colors.transparent,
      focusColor: Colors.transparent,
      highlightColor: Colors.transparent,
      splashColor: Colors.transparent,
      child: AnimatedContainer(
        duration: WsMetrics.motionFast,
        color: _hovered || _focused ? context.ws.hover : null,
        child: widget.child,
      ),
    ),
  );
}
