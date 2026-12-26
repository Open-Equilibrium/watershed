import 'package:flutter/material.dart';

import '../format.dart';
import '../rust/api/workspace.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/field_panel.dart' show ShownKind;
import '../workspace/lookup.dart' show titled;
import '../workspace/value_change.dart';

class const ValueLoss(final BridgeLoss loss, {super.key})
    extends StatelessWidget {
  static String _says(BridgeFieldLoss field) {
    final rows = field.rows.toInt();
    final counted = grouped(rows);
    final one = rows == 1;
    return switch (field.kind) {
      final kind? =>
        '“${titled(field.name)}” becomes ${ShownKind.of(kind).label}. '
            '$counted ${one ? 'value changes' : 'values change'}:',
      null when field.links =>
        '“${titled(field.name)}” no longer links to its Table. '
            '$counted ${one ? 'row loses its links' : 'rows lose their links'}:',
      null when field.formula =>
        '“${titled(field.name)}” gets another formula:',
      null =>
        '“${titled(field.name)}” keeps one value. '
            '$counted ${one ? 'row loses its' : 'rows lose their'} others:',
    };
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Column(
      crossAxisAlignment: .start,
      spacing: WsMetrics.space1,
      children: [
        for (final field in loss.fields) ...[
          Text(_says(field), style: uiStyle(ws.text)),
          for (final lost in field.shown)
            Row(
              crossAxisAlignment: .start,
              spacing: WsMetrics.space4,
              children: [
                if (!field.formula)
                  Expanded(
                    flex: 2,
                    child: Text(
                      titled(lost.title),
                      style: compactStyle(ws.textMuted),
                    ),
                  ),
                Expanded(
                  flex: 3,
                  child: ValueChange(
                    before: lost.from,
                    after: lost.to.isEmpty ? 'empty' : lost.to,
                    style: compactStyle(ws.text),
                  ),
                ),
              ],
            ),
          if (field.rows.toInt() - field.shown.length case final more
              when more > 0)
            Text(
              'and ${grouped(more)} more',
              style: compactStyle(ws.textFaint),
            ),
        ],
      ],
    );
  }
}
