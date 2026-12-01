import 'package:flutter/material.dart';

import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'app_view.dart';
import 'table_cells.dart';

class AppTable extends StatelessWidget {
  const AppTable({
    super.key,
    required this.columns,
    required this.rows,
    this.onRowPress,
  });

  final List<String> columns;
  final List<List<Object?>> rows;
  final void Function(int index)? onRowPress;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _line(
          context,
          columns,
          style: appType(
            WsMetrics.fsSmall,
            WsMetrics.lhSmall,
            color: ws.textFaint,
          ),
          header: true,
        ),
        for (final (index, row) in rows.indexed)
          InkWell(
            onTap: onRowPress == null ? null : () => onRowPress!(index),
            child: _line(
              context,
              row,
              style: appType(
                WsMetrics.fsCompact,
                WsMetrics.lhCompact,
                color: ws.text,
                features: const [FontFeature.tabularFigures()],
              ),
            ),
          ),
      ],
    );
  }

  Widget _line(
    BuildContext context,
    List<Object?> cells, {
    required TextStyle style,
    bool header = false,
  }) => Container(
    height: WsMetrics.rowTable,
    padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
    decoration: header
        ? BoxDecoration(
            border: Border(bottom: BorderSide(color: context.ws.border)),
          )
        : null,
    child: Row(
      children: [
        for (final cell in cells)
          Expanded(
            child: header
                ? Text(
                    '$cell',
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: style,
                  )
                : _cell(cell, style),
          ),
      ],
    ),
  );

  Widget _cell(Object? value, TextStyle style) {
    if (value is bool) {
      return Align(
        alignment: Alignment.centerLeft,
        child: CellCheckbox(checked: value),
      );
    }
    return Text(
      value == null ? '' : '$value',
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      textAlign: value is num ? TextAlign.right : TextAlign.left,
      style: style,
    );
  }
}
