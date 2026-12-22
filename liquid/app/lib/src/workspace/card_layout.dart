import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'follow.dart';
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
}

abstract class CardLayoutState<T extends CardLayout> extends State<T> {
  String? openRow;
  String? _added;
  Object? _adding;
  final _popover = Object();
  late List<BridgeField> cardFields = _cardFields;

  List<BridgeField> get _cardFields =>
      cardFieldsOf(widget.tab, widget.data.database.fields, widget.field?.id);

  @override
  void didUpdateWidget(T oldWidget) {
    super.didUpdateWidget(oldWidget);
    cardFields = _cardFields;
  }

  late final _followed = FollowedSources(
    widget.data.views.state.workspace,
    changed: () => unawaited(load()),
    failed: widget.data.views.state.readFailed,
  );

  Future<void> load();

  void follow(Iterable<BridgeAnswer> answers) =>
      _followed.sync([for (final answer in answers) ...answer.follows]);

  @override
  void initState() {
    super.initState();
    widget.inputs.addListener(_forget);
  }

  @override
  void dispose() {
    widget.inputs.removeListener(_forget);
    _followed.dispose();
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
      decoration: roundedBox(ws.subtle),
      child: Row(
        children: [
          Expanded(child: Text(message, style: compactStyle(ws.textMuted))),
          SecondaryButton(label: action, onPressed: onAdd),
        ],
      ),
    );
  }
}
