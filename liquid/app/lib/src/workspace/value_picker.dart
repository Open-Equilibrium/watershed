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
  required final BridgeField field,
  required final BridgeAiMark? mark,
  required final TextEditingController text,
  required final ValueChanged<BridgeCell> onWrite,
  required final void Function(String? date, String typed) onEnter,
  required final VoidCallback onClose,
  required final ValueChanged<bool> onTab,
  final VoidCallback? onChanged,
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
    onWrite(value);
    onClose();
  }

  void _create(String name) {
    onClose();
    data
        .addOption(field, name)
        .then((option) => onWrite(textValue(.select, option)))
        .ignore();
  }

  @override
  Widget build(BuildContext context) => switch (field.kind) {
    .date => DatePicker(
      allowTime: true,
      held: data.cell(row, field.id).value?.text,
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
      onChanged: onChanged,
      onClose: onClose,
      onTab: onTab,
      onKeys: onKeys,
    ),
    .select => SelectPicker(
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
      data: data,
      field: field,
      row: row,
      done: onClose,
    ),
  };
}
