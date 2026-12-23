import 'package:flutter/material.dart';

import '../rust/api/database.dart';
import 'cell_pickers.dart';
import 'cell_values.dart';
import 'pending_setup.dart';
import 'table_data.dart';
import 'workspace_state.dart';

class const ValuesMenu({
  super.key,
  required final TableData data,
  required final BridgeField field,
  required final BridgeRow row,
  required final TextEditingController text,
  required final VoidCallback onClose,
  required final ValueChanged<bool> onTab,
  final VoidCallback? onChanged,
  final void Function(KeyEventResult Function(KeyEvent event)? keys)? onKeys,
}) extends StatefulWidget {
  @override
  State<ValuesMenu> createState() => _ValuesMenuState();
}

class _ValuesMenuState() extends State<ValuesMenu> {
  PendingSetup<BridgeCell?> get _cell =>
      widget.data.cell(widget.row, widget.field.id);

  void _set(TableData data, BridgeRow row, String option, {required bool on}) {
    final field = widget.field;
    final change = data.change(
      .changeValues,
      row: row.id,
      field: field.id,
      cell: on ? optionsValue([option]) : emptyValue,
      from: on ? emptyValue : optionsValue([option]),
    );
    data
        .cell(row, field.id)
        .edit((now) {
          final held = {...heldValues(now)};
          on ? held.add(option) : held.remove(option);
          return held.isEmpty ? null : optionsValue(_ordered(field, held));
        }, (_) => data.views.write(change, const [], shouldReport: unreported))
        .onError((Object _, _) {})
        .whenComplete(_changed);
    _changed();
  }

  static List<String> _ordered(BridgeField field, Set<String> held) => [
    for (final option in field.options)
      if (held.remove(option.id)) option.id,
    ...held,
  ];

  Future<void> _create(String name) async {
    final (data, row, field) = (widget.data, widget.row, widget.field);
    try {
      final added = await data.write(
        data.change(
          .addOption,
          field: field.id,
          text: name,
          color: nextColor(field),
        ),
      );
      if (mounted) {
        _set(data, row, added.option!, on: true);
      } else {
        await data.changeValues(row.id, field.id, add: [added.option!]);
      }
    } on Object {
      return;
    }
  }

  void _changed() {
    if (!mounted) return;
    setState(() {});
    widget.onChanged?.call();
  }

  @override
  Widget build(BuildContext context) => SelectPicker(
    field: widget.field,
    text: widget.text,
    chosen: heldValues(_cell.value),
    onPick: (option) => _set(
      widget.data,
      widget.row,
      option.id,
      on: !heldValues(_cell.value).contains(option.id),
    ),
    onCreate: _create,
    onClose: widget.onClose,
    onTab: widget.onTab,
    onKeys: widget.onKeys,
  );
}
