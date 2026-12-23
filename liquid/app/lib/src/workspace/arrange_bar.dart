import 'package:flutter/material.dart';

import '../controls.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'lookup.dart';
import 'page_views.dart';

class const ArrangeBar({
  super.key,
  required final PageViews views,
  required final String title,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    Widget segment(String label, bool narrow) => ValueListenableBuilder(
      valueListenable: views.narrowPreview,
      builder: (context, shown, _) {
        final on = shown == narrow;
        return Semantics(
          button: true,
          selected: on,
          child: GestureDetector(
            key: Key('preview $label'),
            behavior: .opaque,
            onTap: () => views.narrowPreview.value = narrow,
            child: Container(
              height: 26,
              padding: const .symmetric(horizontal: WsMetrics.space3),
              alignment: .center,
              decoration: roundedBox(on ? ws.surface : null),
              child: Text(
                label,
                style: compactStyle(on ? ws.text : ws.textMuted),
              ),
            ),
          ),
        );
      },
    );
    return Container(
      key: const Key('arrange bar'),
      height: WsMetrics.rowHeader,
      color: ws.accentSubtle,
      padding: const .symmetric(horizontal: WsMetrics.space4),
      child: Row(
        children: [
          Icon(LucideIcons.layoutGrid, size: 16, color: ws.accent),
          const SizedBox(width: WsMetrics.space3),
          Flexible(
            child: Text(
              'Arranging ${titled(title)}',
              maxLines: 1,
              overflow: .ellipsis,
              style: TextStyle(
                color: ws.accent,
                fontWeight: WsMetrics.fwSemibold,
              ),
            ),
          ),
          const SizedBox(width: WsMetrics.space3),
          const Flexible(flex: 2, child: _Hint()),
          const SizedBox(width: WsMetrics.space3),
          Container(
            padding: const .all(2),
            decoration: roundedBox(ws.subtle),
            child: Row(
              mainAxisSize: .min,
              children: [segment('Desktop', false), segment('Narrow', true)],
            ),
          ),
          const SizedBox(width: WsMetrics.space3),
          PrimaryButton(
            key: const Key('arrange done'),
            label: 'Done',
            shortcut: 'esc',
            onPressed: () => views.arranging.value = false,
          ),
        ],
      ),
    );
  }
}

class const _Hint() extends StatelessWidget {
  static const _text = 'Drag the top handle to move, the right edge to resize';

  @override
  Widget build(BuildContext context) {
    final style = DefaultTextStyle.of(context).style
        .merge(compactStyle(context.ws.accent));
    return LayoutBuilder(
      builder: (context, room) {
        final whole = TextPainter(
          text: TextSpan(text: _text, style: style),
          textDirection: Directionality.of(context),
          textScaler: MediaQuery.textScalerOf(context),
        )..layout();
        final fits = whole.width <= room.maxWidth;
        whole.dispose();
        return fits
            ? Text(_text, maxLines: 1, style: style)
            : const SizedBox.shrink();
      },
    );
  }
}
