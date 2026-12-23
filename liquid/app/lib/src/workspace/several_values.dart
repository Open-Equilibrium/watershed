import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'cell_values.dart';
import 'link_cells.dart';
import 'table_cells.dart';
import 'table_data.dart';
import 'workspace_state.dart';

typedef KeptValues = ({String? field});

const _shownAtFirst = 2;

class HoldsChoice extends StatelessWidget {
  const HoldsChoice({super.key, required this.field, required this.onSeveral});

  final BridgeField field;
  final ValueChanged<bool> onSeveral;

  @override
  Widget build(BuildContext context) {
    final link = field.kind == BridgeFieldKind.link;
    return Padding(
      padding: const EdgeInsets.fromLTRB(
        WsMetrics.space3,
        WsMetrics.space1,
        WsMetrics.space3,
        WsMetrics.space2,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: WsMetrics.space1,
        children: [
          Text('Holds', style: smallStyle(context.ws.textFaint)),
          Segments(
            key: const Key('field holds'),
            dense: true,
            wrap: true,
            options: [
              (false, link ? 'One row' : 'One value'),
              (true, link ? 'Several rows' : 'Several values'),
            ],
            selected: field.several,
            onSelect: onSeveral,
          ),
        ],
      ),
    );
  }
}

Future<KeptValues?> askOneValue(
  BuildContext context,
  TableData data,
  BridgeField field,
) => showDialog<KeptValues>(
  context: context,
  builder: (_) => LoadedDialog<BridgeAnswer, KeptValues>(
    title: _title(field),
    onError: data.views.state.readFailed,
    load: _surplus(data, field, _shownAtFirst),
    settle: (told) => switch (told.conversion) {
      final counted? when counted.fitting == counted.values => (field: null),
      _ => null,
    },
    builder: (_, told) => OneValueDialog(data: data, field: field, told: told),
  ),
);

String _title(BridgeField field) => field.kind == BridgeFieldKind.link
    ? 'One row in “${field.name}”'
    : 'One value in “${field.name}”';

Future<BridgeAnswer> _surplus(
  TableData data,
  BridgeField field,
  int limit, [
  int start = 0,
]) => data.read(
  query(
    BridgeQueryKind.surplus,
    block: data.block,
    field: field.id,
    start: start,
    limit: limit,
  ),
);

class OneValueDialog extends StatefulWidget {
  const OneValueDialog({
    super.key,
    required this.data,
    required this.field,
    required this.told,
  });

  final TableData data;
  final BridgeField field;
  final BridgeAnswer told;

  @override
  State<OneValueDialog> createState() => _OneValueDialogState();
}

class _OneValueDialogState extends State<OneValueDialog> {
  late List<BridgeRow> _rows = widget.told.rows;
  late final _name = TextEditingController(
    text: 'More ${widget.field.name.toLowerCase()}',
  );
  bool _keeps = true;
  bool _reading = false;

  bool get _link => widget.field.kind == BridgeFieldKind.link;

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  Future<void> _showMore() async {
    setState(() => _reading = true);
    try {
      final told = await _surplus(
        widget.data,
        widget.field,
        window,
        _rows.length,
      );
      if (mounted) setState(() => _rows = [..._rows, ...told.rows]);
    } on Object catch (error) {
      widget.data.views.state.readFailed(error);
    } finally {
      if (mounted) setState(() => _reading = false);
    }
  }

  void _keep() {
    final name = _name.text.trim();
    if (_keeps && name.isEmpty) return;
    Navigator.of(context).pop<KeptValues>((field: _keeps ? name : null));
  }

  Widget _values(BridgeCell cell, {bool first = false}) {
    if (_link) {
      return LinkChips(links: first ? [cell.links.first] : cell.links);
    }
    final options = [
      for (final option in widget.field.options)
        if (cell.options.contains(option.id)) option,
    ];
    return OptionTags(first ? options.take(1).toList() : options, wrap: true);
  }

  Widget _row(BridgeRow row) {
    final ws = context.ws;
    final cell = cellOf(row, widget.field.id) ?? emptyValue;
    return Padding(
      key: ValueKey('surplus ${row.id}'),
      padding: const EdgeInsets.symmetric(vertical: WsMetrics.space1),
      child: Row(
        spacing: WsMetrics.space3,
        children: [
          Expanded(
            flex: 5,
            child: cellText(
              rowTitle(row, widget.data.database),
              style: compactStyle(ws.text),
            ),
          ),
          Expanded(flex: 5, child: _values(cell)),
          Icon(LucideIcons.arrowRight, size: 14, color: ws.textFaint),
          Expanded(flex: 3, child: _values(cell, first: true)),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final numbers = widget.data.numbers;
    final counted = widget.told.conversion!;
    final many = counted.values - counted.fitting;
    final held = widget.field.name.toLowerCase();
    final kept = _link
        ? 'the first one that was linked'
        : 'the first one in the order of the list';
    return ActionDialog(
      title: _title(widget.field),
      cancelled: null,
      dismiss: 'Cancel',
      actions: [
        PrimaryButton(
          label: _link ? 'Keep one row' : 'Keep one value',
          onPressed: _keep,
        ),
      ],
      children: [
        Text.rich(
          TextSpan(
            children: [
              TextSpan(
                text:
                    '${numbers.format(counted.fitting)} of '
                    '${numbers.format(counted.values)} rows stay as they '
                    'are. ',
              ),
              TextSpan(
                text:
                    '${numbers.format(many)} '
                    '${many == 1 ? 'row has' : 'rows have'} several $held',
                style: const TextStyle(fontWeight: WsMetrics.fwSemibold),
              ),
              TextSpan(text: ' and ${many == 1 ? 'keeps' : 'keep'} $kept.'),
            ],
          ),
          style: compactStyle(ws.text),
        ),
        ConstrainedBox(
          constraints: const BoxConstraints(maxHeight: 280),
          child: ListView(
            shrinkWrap: true,
            children: [for (final row in _rows) _row(row)],
          ),
        ),
        if (_rows.length < many)
          Align(
            alignment: Alignment.centerLeft,
            child: TextButton(
              onPressed: _reading ? null : () => unawaited(_showMore()),
              child: Text(
                many - _rows.length <= window
                    ? 'Show all ${numbers.format(many)}'
                    : 'Show ${numbers.format(window)} more',
              ),
            ),
          ),
        Row(
          spacing: WsMetrics.space3,
          children: [
            Expanded(
              child: MergeSemantics(
                child: InkWell(
                  key: const Key('keep others'),
                  onTap: () => setState(() => _keeps = !_keeps),
                  child: Row(
                    spacing: WsMetrics.space2,
                    children: [
                      CellCheckbox(checked: _keeps),
                      Flexible(
                        child: Text(
                          'Keep the other $held in a text field',
                          style: compactStyle(ws.text),
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ),
            if (_keeps)
              Container(
                width: 160,
                height: 28,
                alignment: Alignment.centerLeft,
                padding: const EdgeInsets.symmetric(
                  horizontal: WsMetrics.space2,
                ),
                decoration: roundedBox(ws.card, border: ws.borderStrong),
                child: TextField(
                  key: const Key('others field'),
                  controller: _name,
                  style: compactStyle(ws.text),
                  decoration: const InputDecoration.collapsed(hintText: null),
                ),
              ),
          ],
        ),
        Text('Undo brings all $held back.', style: smallStyle(ws.textMuted)),
      ],
    );
  }
}
