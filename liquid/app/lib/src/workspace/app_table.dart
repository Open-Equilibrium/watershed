import 'package:flutter/material.dart';

import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'app_view.dart';
import 'table_cells.dart';

class const AppTable({
  super.key,
  required final List<String> columns,
  required final List<List<Object?>> rows,
  final void Function(int index)? onRowPress,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Column(
      crossAxisAlignment: .stretch,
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
                features: const [.tabularFigures()],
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
    padding: const .symmetric(horizontal: WsMetrics.space2),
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
                ? Text('$cell', maxLines: 1, overflow: .ellipsis, style: style)
                : _cell(cell, style),
          ),
      ],
    ),
  );

  Widget _cell(Object? value, TextStyle style) {
    if (value is bool) {
      return Align(
        alignment: .centerLeft,
        child: CellCheckbox(checked: value),
      );
    }
    return Text(
      value == null ? '' : '$value',
      maxLines: 1,
      overflow: .ellipsis,
      textAlign: value is num ? .right : .left,
      style: style,
    );
  }
}
