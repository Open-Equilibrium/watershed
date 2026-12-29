import 'package:flutter/material.dart';

import '../controls.dart';
import '../theme/icons.dart';
import '../theme/text_figures.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

String zoomPercent(double zoom) => '${(zoom * 100).round()}%';

class const ZoomRow({
  super.key,
  required final double zoom,
  required final ValueChanged<int> onZoom,
  required final bool enabled,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    const reason = 'Open a page first.';
    return Container(
      height: WsMetrics.rowMenu,
      padding: const .symmetric(horizontal: WsMetrics.space3),
      child: Row(
        spacing: WsMetrics.space1,
        children: [
          Expanded(child: Text('Zoom', style: uiStyle(ws.text))),
          LiquidIconButton(
            icon: LucideIcons.minus,
            tooltip: 'Zoom out',
            disabledReason: reason,
            onPressed: enabled ? () => onZoom(-1) : null,
          ),
          SizedBox(
            width: 48,
            child: Text(
              zoomPercent(zoom),
              key: const Key('zoom percent'),
              textAlign: .center,
              style: smallStyle(ws.textMuted).tabular,
            ),
          ),
          LiquidIconButton(
            icon: LucideIcons.plus,
            tooltip: 'Zoom in',
            disabledReason: reason,
            onPressed: enabled ? () => onZoom(1) : null,
          ),
          LiquidIconButton(
            icon: LucideIcons.rotateCcw,
            tooltip: 'Reset zoom',
            disabledReason: reason,
            onPressed: enabled ? () => onZoom(0) : null,
          ),
        ],
      ),
    );
  }
}
