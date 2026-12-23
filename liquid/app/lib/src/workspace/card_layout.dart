import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../controls.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import '../shortcuts/keymap.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'follow.dart';
import 'joined_data.dart';
import 'row_popover.dart';
import 'table_data.dart';
import 'table_groups.dart';

abstract class const CardLayout({
  super.key,
  required final TableData data,
  required final BridgeTab tab,
  required final int revision,
  required final Listenable inputs,
  final double? height,
}) extends StatefulWidget {
  BridgeField? get field;
}

abstract class CardLayoutState<T extends CardLayout>() extends State<T> {
  String? openRow;

  JoinedData? get joined => switch (widget.data) {
    final JoinedData joined => joined,
    _ => null,
  };
  String? _added;
  Object? _adding;
  final _popover = Object();
  final _cards = <String, FocusNode>{};
  late List<BridgeField> cardFields = _cardFields;

  List<BridgeField> get _cardFields =>
      cardFieldsOf(widget.tab, widget.data.cardable, widget.field?.id);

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
    for (final card in _cards.values) {
      card.dispose();
    }
    super.dispose();
  }

  void _forget() {
    _adding = null;
    _added = null;
  }

  bool shows(String id);

  late String? _returning = widget.data.views.state.returnsTo(
    widget.data.views.page,
    widget.data.block,
  );

  void showAdded() {
    if (_returning case final row? when shows(row)) {
      _returning = null;
      afterBuild(() => _cards[row]?.requestFocus());
    }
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
            case BridgeFilter(:final field, value: final shown?, matches: .is_)
            when field != id)
          field: shown,
    };
    final adding = _adding = Object();
    try {
      final row = await widget.data.addRow(cells);
      if (row != null) await widget.data.linkHere(row, widget.tab.filters);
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

  void showRow(String row) => setState(() => openRow = row);

  void _closeRow() {
    final card = _cards[openRow];
    setState(() => openRow = null);
    afterBuild(() {
      if (mounted && card?.context != null) card!.requestFocus();
    });
  }

  KeyEventResult _cardKey(BridgeRow row, KeyEvent event) {
    if (event is! KeyDownEvent) return .ignored;
    if (Keymap.of(context).pressed(event, .openRowInNewTab)) {
      unawaited(widget.data.open(row));
      return .handled;
    }
    if (event.logicalKey == .enter &&
        !HardwareKeyboard.instance.isMetaPressed) {
      showRow(rowKey(row));
      return .handled;
    }
    return .ignored;
  }

  Widget focusable(BridgeRow row, Widget child, {bool listed = false}) {
    final ws = context.ws;
    return Focus(
      focusNode: listed
          ? null
          : _cards.putIfAbsent(
              rowKey(row),
              () => FocusNode(debugLabel: 'Card ${row.id}'),
            ),
      onKeyEvent: (_, event) => _cardKey(row, event),
      child: Builder(
        builder: (context) => Semantics(
          container: true,
          button: true,
          child: DecoratedBox(
            position: .foreground,
            decoration: BoxDecoration(
              borderRadius: .circular(WsMetrics.radius),
              border: Focus.of(context).hasPrimaryFocus
                  ? .all(color: ws.accent, width: 2)
                  : null,
            ),
            child: child,
          ),
        ),
      ),
    );
  }

  String? spokenTitle(BridgeRow row, String shown) =>
      row.page ? '$shown, has a Page' : null;

  Widget withPopover(BridgeRow open, Widget child, {Key? key}) {
    return AnchoredMenu(
      key: key ?? ValueKey('open ${rowKey(open)}'),
      beside: RowPopover.width,
      group: _popover,
      height: RowPopover.heightFor(
        widget.data.of(open).database.fields.length,
        named: joined != null,
      ),
      onTapOutside: (_) => setState(() => openRow = null),
      menu: (_) => RowPopover(
        data: widget.data,
        row: open,
        onClose: _closeRow,
        group: _popover,
      ),
      child: child,
    );
  }

  Widget missingField(String message, String action, VoidCallback onAdd) {
    final ws = context.ws;
    return Container(
      padding: const .all(WsMetrics.space4),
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
