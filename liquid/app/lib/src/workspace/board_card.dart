import 'dart:async';

import 'package:flutter/material.dart';

import '../rust/api/database.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agent_cell.dart';
import 'ai_value.dart';
import 'card_layout.dart' show spokenTitle;
import 'cell_values.dart';
import 'comments.dart' show CommentCount;
import 'moved_rows.dart' show movedLinks;
import 'new_row_entry.dart';
import 'row_page_mark.dart';
import 'table_cells.dart';
import 'table_data.dart';

const boardColumnWidth = 224.0;

class const BoardCard({
  super.key,
  required final TableData data,
  required final BridgeRow row,
  required final List<BridgeField> fields,
  required final String? table,
  final bool lifted = false,
  final Widget? corner,
}) extends StatelessWidget {
  Widget _value(BridgeField field, String title) {
    final own = data.of(row);
    const gap = EdgeInsets.only(top: WsMetrics.space1);
    if (field.kind == .agent) {
      return DefaultTextStyle.merge(
        style: const TextStyle(fontSize: WsMetrics.fsSmall),
        child: AgentCell(
          gap: gap,
          state: data.views.state,
          table: own.block,
          row: row.id,
          title: title,
          worker: workerOn(row),
          fields: data.database.fields,
          onRemove: () => unawaited(own.setCell(row.id, field.id, emptyValue)),
        ),
      );
    }
    return Padding(
      padding: gap,
      child: DefaultTextStyle.merge(
        style: const TextStyle(fontSize: WsMetrics.fsSmall),
        child: AiValue(
          state: data.views.state,
          mark: markOn(row, field.id),
          child: CellView(
            cell: cellOf(row, field.id),
            kind: field.kind,
            options: own.options,
            numbers: data.numbers,
            days: data.dayFormat,
            moved: movedLinks(data.views.state, field),
            wrap: true,
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final own = data.of(row);
    final title = rowTitle(row, own.database);
    final shown = [
      for (final column in fields)
        if (data.fieldIn(row, column) case final field?)
          if (field.kind == .button ||
              field.kind == .agent ||
              cellOf(row, field.id) != null ||
              isOpen(row, field.id))
            field,
    ];
    final card = Container(
      width: boardColumnWidth - 2 * WsMetrics.space2,
      padding: const .all(WsMetrics.space2),
      decoration: BoxDecoration(
        color: ws.surface,
        border: .all(color: ws.border),
        borderRadius: .circular(WsMetrics.radius),
        boxShadow: lifted ? ws.shadow : null,
      ),
      child: Column(
        crossAxisAlignment: .start,
        mainAxisSize: .min,
        children: [
          Row(
            crossAxisAlignment: .start,
            children: [
              Flexible(
                child: Text(
                  title,
                  semanticsLabel: spokenTitle(row, title),
                  maxLines: 2,
                  overflow: .ellipsis,
                  style: compactStyle(ws.text, WsMetrics.fwMedium),
                ),
              ),
              if (row.page)
                const Padding(
                  padding: .only(left: WsMetrics.space1, top: 2),
                  child: ExcludeSemantics(child: RowPageMark(size: 12)),
                ),
              if (row.comments > 0)
                Padding(
                  padding: const .only(left: WsMetrics.space1, top: 2),
                  child: CommentCount(row.comments.toInt()),
                ),
              if (corner != null) const SizedBox(width: 20),
            ],
          ),
          for (final field in shown)
            if (field.kind != .button) _value(field, title),
          for (final field in shown)
            if (field.kind == .button)
              Align(
                alignment: .centerLeft,
                child: RowButton(
                  gap: const .only(top: WsMetrics.space1),
                  state: data.views.state,
                  table: own.block,
                  row: row,
                  field: field,
                ),
              ),
          if (table case final table?)
            Padding(
              padding: const .only(top: WsMetrics.space1),
              child: TableChip(table),
            ),
        ],
      ),
    );
    return switch (corner) {
      final corner? => Stack(
        children: [
          card,
          Positioned(top: WsMetrics.space1, right: 5, child: corner),
        ],
      ),
      null => card,
    };
  }
}
