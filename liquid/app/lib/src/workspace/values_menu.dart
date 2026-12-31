import 'package:flutter/material.dart';

import '../owns.dart';
import '../rust/api/database.dart';
import 'cell_pickers.dart';
import 'cell_values.dart';
import 'table_data.dart';

class const ValuesMenu({
  super.key,
  required final TableData data,
  required final BridgeField field,
  required final BridgeRow row,
  required final TextEditingController text,
  required final VoidCallback onClose,
  required final ValueChanged<bool> onTab,
  final void Function(KeyEventResult Function(KeyEvent event)? keys)? onKeys,
}) extends StatefulWidget {
  @override
  State<ValuesMenu> createState() => _ValuesMenuState();
}

class _ValuesMenuState() extends State<ValuesMenu> with Owns {
  @override
  void initState() {
    super.initState();
    listen(widget.data.views.state.pendingValues, () => setState(() {}));
  }

  @override
  Widget build(BuildContext context) {
    final ValuesMenu(:data, :row, :field) = widget;
    final chosen = heldValues(data.shown(row, field.id));
    return SelectPicker(
      field: field,
      text: widget.text,
      chosen: chosen,
      onPick: (option) =>
          data.choose(row, field, option.id, on: !chosen.contains(option.id)),
      onCreate: (name) => data.chooseNew(row, field, name),
      onClose: widget.onClose,
      onTab: widget.onTab,
      onKeys: widget.onKeys,
    );
  }
}
