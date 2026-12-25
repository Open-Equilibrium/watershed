import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import '../controls.dart';
import '../diff/change_look.dart';
import '../format.dart';
import '../rust/api/database.dart';
import '../rust/api/versions.dart';
import '../theme/icons.dart';
import '../theme/text_figures.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'lookup.dart';
import 'table_cells.dart';
import 'value_change.dart';
import 'version_text.dart';

const _rowNameWidth = 170.0;
const _fieldNameWidth = 120.0;
const _stacked = 520.0;

typedef CellTexts = String Function(
  BridgeField field,
  BridgeVersionValue value,
);

CellTexts cellTexts(BuildContext context) {
  final locale = Localizations.localeOf(context);
  final numbers = NumberFormat.decimalPattern(
    intlLocale(locale, NumberFormat.localeExists),
  );
  final days = DateFormat.yMMMd(intlLocale(locale, DateFormat.localeExists));
  return (field, value) => switch (value) {
    BridgeVersionValue(:final names) when names.isNotEmpty => names.join(', '),
    BridgeVersionValue(:final cell) => switch (cell.kind) {
      .files => cell.files.map((file) => file.name).join(', '),
      .agent => cell.worker?.agent?.name ?? 'Thread',
      _ => cellPlainText(field, cell, numbers, days),
    },
  };
}

class const VersionRowsView({
  super.key,
  required final List<BridgeVersionRow> rows,
  required final int more,
  required final VoidCallback onMore,
}) extends StatelessWidget {
  Widget _row(BuildContext context, CellTexts texts, BridgeVersionRow row) {
    final ws = context.ws;
    final look = changeLook(ws, row.change.kind);
    final style = uiStyle(ws.text).tabular;
    final Widget values = row.change == .changed
        ? Column(
            crossAxisAlignment: .stretch,
            children: [
              for (final cell in row.cells)
                ValueChange(
                  name: cell.field.name,
                  before: texts(cell.field, cell.before),
                  after: texts(cell.field, cell.after),
                ),
            ],
          )
        : Text(
            [
              for (final cell in row.cells)
                '${cell.field.name} ${texts(cell.field, row.change == .removed ? cell.before : cell.after)}',
            ].join(' · '),
            style: style,
          );
    final name = Text(titled(row.name), style: uiStyle(ws.text));
    return Container(
      color: look.fill,
      padding: const .symmetric(horizontal: 10, vertical: WsMetrics.space2),
      child: Row(
        crossAxisAlignment: .start,
        spacing: WsMetrics.space3,
        children: [
          SizedBox(
            width: 14,
            child: Text(
              look.sign,
              semanticsLabel:
                  '${look.name.isEmpty ? 'Changed' : look.name} row',
              style: uiStyle(ws.text),
            ),
          ),
          Expanded(
            child: LayoutBuilder(
              builder: (context, box) => box.maxWidth < _stacked
                  ? Column(crossAxisAlignment: .start, children: [name, values])
                  : Row(
                      crossAxisAlignment: .start,
                      spacing: WsMetrics.space3,
                      children: [
                        SizedBox(width: _rowNameWidth, child: name),
                        Expanded(child: values),
                      ],
                    ),
            ),
          ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final texts = cellTexts(context);
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        if (rows.isNotEmpty)
          Container(
            margin: const .only(top: WsMetrics.space1),
            clipBehavior: .antiAlias,
            decoration: roundedBox(ws.card, border: ws.border),
            child: Column(
              crossAxisAlignment: .stretch,
              children: [
                for (final (at, row) in rows.indexed) ...[
                  if (at > 0) Divider(height: 1, color: ws.border),
                  _row(context, texts, row),
                ],
              ],
            ),
          ),
        if (more > 0)
          Align(
            alignment: .centerStart,
            child: GhostButton(
              icon: LucideIcons.chevronsUpDown,
              label: 'Show ${counted(more, 'more row')}',
              focusable: true,
              onPressed: onMore,
            ),
          ),
      ],
    );
  }
}

class const VersionFieldsView(final List<BridgeVersionCell> fields, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final texts = cellTexts(context);
    return Column(
      crossAxisAlignment: .stretch,
      spacing: WsMetrics.space2,
      children: [
        for (final cell in fields)
          Row(
            crossAxisAlignment: .start,
            spacing: WsMetrics.space4,
            children: [
              SizedBox(
                width: _fieldNameWidth,
                child: Text(cell.field.name, style: uiStyle(ws.textMuted)),
              ),
              Expanded(
                child: ValueChange(
                  before: texts(cell.field, cell.before),
                  after: texts(cell.field, cell.after),
                ),
              ),
            ],
          ),
      ],
    );
  }
}
