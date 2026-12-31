import 'package:flutter/material.dart';

import '../rust/api/database.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'ai_value.dart';
import 'card_layout.dart' show spokenTitle;
import 'cell_face.dart';
import 'comments.dart' show CommentCount;
import 'new_row_entry.dart';
import 'row_page_mark.dart';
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
  Widget _value(BuildContext context, BridgeField field) =>
      DefaultTextStyle.merge(
        style: const TextStyle(fontSize: WsMetrics.fsSmall),
        child: cellFace(
          context,
          data: data.of(row),
          row: row,
          field: field,
          value: cellOf(row, field.id),
          onCard: true,
        ),
      );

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
            if (field.kind != .button) _value(context, field),
          for (final field in shown)
            if (field.kind == .button)
              Align(alignment: .centerLeft, child: _value(context, field)),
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
