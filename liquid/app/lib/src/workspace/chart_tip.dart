import 'package:flutter/material.dart';

import '../rust/api/chart.dart';
import '../rust/api/database.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'lookup.dart';
import 'moved_cell.dart';
import 'table_cells.dart';
import 'time_chart.dart';

const chartTipWidth = 252.0;

typedef ChartMovesOf = Future<BridgeChartMoves?> Function(String step);

class const ChartTip({
  super.key,
  required final TimeScale scale,
  required final int step,
  required final BridgeChartMoves? moves,
  required final List<BridgeField> fields,
}) extends StatelessWidget {
  String? _by(BridgeMovedRow moved) {
    if (scale.chart.setup.value == .average) return null;
    final by = (moved.after ?? 0) - (moved.before ?? 0);
    return '${by < 0 ? '−' : '+'}${scale.numbers.format(by.abs())}';
  }

  String _how(BridgeMovedRow moved) => switch (moved.turn) {
    .added => 'Added',
    .restored => 'Restored',
    .deleted => 'Deleted',
    .changed => [
      for (final change in moved.changes)
        if (fields.byId(change.field) case final field?)
          movedText(field, change, scale.numbers, scale.locale),
    ].join(', '),
  };

  List<Widget> _told(BridgeChartMoves moves, TextStyle plain, TextStyle faint) {
    if (moves.rows.isEmpty) {
      return [Text(step == scale.first ? 'Start' : 'No change', style: faint)];
    }
    return [
      for (final moved in moves.rows) ...[
        const SizedBox(height: WsMetrics.space2),
        Row(
          spacing: WsMetrics.space3,
          children: [
            Expanded(child: cellText(linkedTitle(moved.row), style: plain)),
            if (_by(moved) case final by?) Text(by, style: plain),
          ],
        ),
        if (_how(moved) case final how when how.isNotEmpty)
          Text(how, maxLines: 2, overflow: .ellipsis, style: faint),
      ],
      if (moves.more > 0) ...[
        const SizedBox(height: WsMetrics.space2),
        Text('and ${moves.more} more', style: faint),
      ],
    ];
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final even = scale.even(step);
    final (plain, faint) = (smallStyle(ws.text), smallStyle(ws.textMuted));
    return Container(
      width: chartTipWidth,
      padding: const .all(WsMetrics.space3),
      decoration: roundedBox(ws.surface, border: ws.border),
      child: Column(
        mainAxisSize: .min,
        crossAxisAlignment: .stretch,
        children: [
          Text('${scale.long(step)}: ${scale.said(step)}', style: plain),
          if (even != null)
            Text('$evenPace: ${scale.numbers.format(even)}', style: faint),
          if (moves case final moves?) ..._told(moves, plain, faint),
        ],
      ),
    );
  }
}
