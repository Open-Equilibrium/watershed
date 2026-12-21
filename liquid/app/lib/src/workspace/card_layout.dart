import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'row_popover.dart';
import 'table_data.dart';
import 'table_groups.dart';

abstract class CardLayout extends StatefulWidget {
  const CardLayout({
    super.key,
    required this.data,
    required this.tab,
    required this.revision,
    required this.inputs,
    this.height,
  });

  final TableData data;
  final BridgeTab tab;
  final int revision;
  final Listenable inputs;
  final double? height;
  BridgeField? get field;
  List<BridgeField> get cardFields =>
      cardFieldsOf(tab, data.database.fields, field?.id);
}

abstract class CardLayoutState<T extends CardLayout> extends State<T> {
  String? openRow;
  String? _added;
  Object? _adding;
  final _popover = Object();

  @override
  void initState() {
    super.initState();
    widget.inputs.addListener(_forget);
  }

  @override
  void dispose() {
    widget.inputs.removeListener(_forget);
    super.dispose();
  }

  void _forget() {
    _adding = null;
    _added = null;
  }

  bool shows(String id);

  void showAdded() {
    final added = _added;
    if (added == null || !shows(added)) return;
    _added = null;
    openRow = added;
  }

  Future<void> addRow(BridgeCell? value) async {
    final id = widget.field!.id;
    final cells = {
      id: ?value,
      for (final filter in widget.tab.filters)
        if (filter
            case BridgeFilter(
              :final field,
              value: final shown?,
              matches: BridgeMatch.is_,
            )
            when field != id)
          field: shown,
    };
    final adding = _adding = Object();
    try {
      final row = await widget.data.addRow(cells);
      if (mounted && row != null) {
        setState(() {
          if (_adding == adding) _added = row;
          showAdded();
        });
      }
    } on Object {
      return;
    }
  }

  Widget withPopover(BridgeRow open, Widget child, {Key? key}) {
    return AnchoredMenu(
      key: key ?? ValueKey('open ${open.id}'),
      beside: RowPopover.width,
      group: _popover,
      height: 60 + 30.0 * widget.data.database.fields.length,
      onTapOutside: (_) => setState(() => openRow = null),
      menu: (_) => RowPopover(
        data: widget.data,
        row: open,
        onClose: () => setState(() => openRow = null),
        group: _popover,
      ),
      child: child,
    );
  }

  Widget missingField(String message, String action, VoidCallback onAdd) {
    final ws = context.ws;
    return Container(
      padding: const EdgeInsets.all(WsMetrics.space4),
      decoration: BoxDecoration(
        color: ws.subtle,
        borderRadius: BorderRadius.circular(WsMetrics.radius),
      ),
      child: Row(
        children: [
          Expanded(
            child: Text(
              message,
              style: TextStyle(
                fontSize: WsMetrics.fsCompact,
                color: ws.textMuted,
              ),
            ),
          ),
          SecondaryButton(label: action, onPressed: onAdd),
        ],
      ),
    );
  }
}
