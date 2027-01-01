import 'dart:async';

import 'package:flutter/material.dart';

import '../rust/api/database.dart';
import '../theme/tokens.g.dart';
import 'agent_cell.dart';
import 'agent_review.dart';
import 'ai_value.dart';
import 'cell_values.dart';
import 'lookup.dart';
import 'formula_text.dart';
import 'media_block.dart';
import 'moved_rows.dart' show movedLinks;
import 'same_content.dart';
import 'table_cells.dart';
import 'table_data.dart';

Widget cellFace(
  BuildContext context, {
  required TableData data,
  required BridgeRow row,
  required BridgeField field,
  required BridgeCell? value,
  List<PendingUpload> uploading = const [],
  Widget? blank,
  bool onCard = false,
  bool selected = true,
  VoidCallback? onUnassign,
}) {
  final state = data.views.state;
  final gap = onCard
      ? const EdgeInsets.only(top: WsMetrics.space1)
      : EdgeInsets.zero;
  if (field.kind == .button) {
    return RowButton(
      state: state,
      table: data.block,
      row: row,
      field: field,
      gap: gap,
    );
  }
  Widget reviewed(Widget child) => onCard
      ? child
      : reviewedCell(
          context,
          data.block,
          row.id,
          field.id,
          child,
          kind: field.kind,
          value: value,
        );
  if (field.kind == .agent) {
    return reviewed(
      AgentCell(
        state: state,
        table: data.block,
        row: row.id,
        title: rowTitle(row, data.database),
        worker: workerOn(row),
        fields: data.database.fields,
        gap: gap,
        onRemove:
            onUnassign ??
            () => unawaited(data.setCell(row.id, field.id, emptyValue)),
        empty: blank ?? const SizedBox.shrink(),
      ),
    );
  }
  final empty = switch (field.kind) {
    _ when field.kind.fromHistory => false,
    .checkbox || .formula => false,
    .link => value?.links.isEmpty ?? true,
    _ => value == null,
  };
  final face = reviewed(
    AiValue(
      state: state,
      mark: switch (markOn(row, field.id)) {
        final mark? when sameContent(value, cellOf(row, field.id)) => mark,
        _ => null,
      },
      named: blank != null,
      child: empty && blank != null
          ? blank
          : CellView(
              row: row,
              cell: value,
              kind: field.kind,
              options: data.options,
              numbers: data.numbers,
              days: data.dayFormat,
              uploading: uploading,
              format: field.format,
              address: onCard ? null : field.address,
              onLink: switch (field.link) {
                final table? when !onCard => (row) => unawaited(
                  state.openRow(table, row),
                ),
                _ => null,
              },
              moved: movedLinks(state, field),
              wrap: onCard,
            ),
    ),
  );
  if (field.kind == .formula &&
      value?.text == '#NAME?' &&
      row.computed.any((c) => c.field == field.id && c.kind == .error)) {
    final names = fieldNames(data.database.fields, field.id);
    if (resolveNames(field.formula, names).$2 case final message?) {
      return FormulaIssue(message, face, selected: selected);
    }
  }
  return gap == .zero ? face : Padding(padding: gap, child: face);
}
