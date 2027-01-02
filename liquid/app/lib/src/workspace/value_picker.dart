import 'package:flutter/material.dart';

import '../rust/api/database.dart';
import 'cell_pickers.dart';
import 'cell_values.dart';
import 'link_menu.dart';
import 'table_data.dart';
import 'values_menu.dart';

class const ValuePicker({
  super.key,
  required final TableData data,
  required final BridgeRow row,
  required final int version,
  required final BridgeField field,
  required final BridgeAiMark? mark,
  required final TextEditingController text,
  required final void Function(String? date, String typed) onEnter,
  required final VoidCallback onClose,
  required final ValueChanged<bool> onTab,
  final void Function(KeyEventResult Function(KeyEvent event)? keys)? onKeys,
}) extends StatelessWidget {
  static double? heightFor(BridgeField field, BridgeAiMark? mark) =>
      switch (field.kind) {
        .date => DatePicker.height,
        .select => SelectPicker.heightFor(
          field.options.length,
          mark: field.several ? null : mark,
          several: field.several,
        ),
        _ => null,
      };

  void _take(BridgeCell value) {
    data
        .setCell(
          row.id,
          field.id,
          value,
          from: version,
          typed: value.kind == .select
              ? heldName(field, value, value.text!)
              : null,
        )
        .ignore();
    onClose();
  }

  void _create(String name) {
    onClose();
    data.chooseNew(row, field, name, version);
  }

  @override
  Widget build(BuildContext context) => switch (field.kind) {
    .date => DatePicker(
      allowTime: true,
      held: data.shown(row, field.id)?.text,
      text: text,
      locale: data.days,
      onPick: (date) => _take(dateValue(date)),
      onEnter: onEnter,
      onClose: onClose,
      onTab: onTab,
      onKeys: onKeys,
    ),
    .select when field.several => ValuesMenu(
      key: ValueKey('values menu ${field.id}'),
      data: data,
      field: field,
      row: row,
      text: text,
      onClose: onClose,
      onTab: onTab,
      onKeys: onKeys,
    ),
    .select => SelectPicker(
      current: data.shown(row, field.id)?.text,
      field: field,
      mark: mark,
      text: text,
      onPick: (option) => _take(textValue(.select, option.id)),
      onClear: () => _take(emptyValue),
      onCreate: _create,
      onClose: onClose,
      onTab: onTab,
      onKeys: onKeys,
    ),
    _ => LinkMenu(
      key: ValueKey('link menu ${field.id}'),
      version: version,
      data: data,
      field: field,
      row: row,
      done: onClose,
      text: text,
      onTab: onTab,
      onKeys: onKeys,
    ),
  };
}
