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
import 'lookup.dart';
import 'row_popover.dart';
import 'table_data.dart';
import 'table_groups.dart';

String? spokenTitle(BridgeRow row, String shown) =>
    row.page ? '$shown, has a Page' : null;

abstract class const CardLayout({
  super.key,
  required final TableData data,
  required final BridgeTab tab,
  required final int revision,
  required final Listenable inputs,
  final double? height,
}) extends StatefulWidget {
  BridgeField? get field;
  Set<String> get split => {?field?.id};
}

abstract class CardLayoutState<T extends CardLayout>() extends State<T> {
  String? openRow;

  JoinedData? get joined => switch (widget.data) {
    final JoinedData joined => joined,
    _ => null,
  };
  String? _added;
  NewCard? _adding;
  final _popover = Object();
  final _cards = <String, FocusNode>{};
  late List<BridgeField> cardFields = _cardFields;

  List<BridgeField> get _cardFields =>
      cardFieldsOf(widget.tab, widget.data.cardable, widget.split);

  @override
  void didUpdateWidget(T oldWidget) {
    super.didUpdateWidget(oldWidget);
    cardFields = _cardFields;
  }

  late final _followed = FollowedSources(
    widget.data.views.state,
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
    _adding?.interrupted = true;
  }

  bool shows(String id);

  late String? _returning = widget.data.views.state.returnsTo(
    widget.data.views.page,
    widget.data.block,
  );

  String? cardOf(String row) => row;

  String placeOf(String card) => card;

  FocusNode focusOf(String card) =>
      _cards.putIfAbsent(card, () => FocusNode(debugLabel: 'Card $card'));

  void showAdded() {
    if (_returning case final row? when shows(row)) {
      _returning = null;
      final card = cardOf(row);
      afterBuild(() => card == null ? null : focusCard(card));
    }
    final added = _added;
    if (added == null || !shows(added)) return;
    _added = null;
    final adding = _adding!;
    if (adding.interrupted && !adding.used) {
      _adding = null;
    } else {
      openRow = cardOf(added);
    }
  }

  Future<void> addRow(String place, Map<String, BridgeCell?> values) async {
    final filled = widget.data.views.state.newRowValues([
      for (final filter in widget.tab.filters)
        if (filter.matches != .contains) filter,
    ]);
    final cells = {
      for (final MapEntry(:key, :value) in values.entries) key: ?value,
      for (final MapEntry(key: field, value: offered) in filled.entries)
        if (!values.containsKey(field) &&
            widget.data.database.fields.byId(field)?.kind != .id)
          field: offered.first,
    };
    final data = widget.data;
    final filters = widget.tab.filters;
    final adding = NewCard(
      place,
      cells[data.database.fields.title?.id],
      () => data.addRow(
        data.change(.addRow, last: true),
        cells: cells,
        filters: filters,
      ),
    );
    setState(() {
      _clear();
      _adding = adding;
    });
    try {
      final row = await adding.row;
      if (mounted && _adding == adding) {
        setState(() {
          _added = row;
          showAdded();
        });
      }
    } on Object {
      if (mounted && _adding == adding) setState(_clear);
    }
  }

  void _clear() {
    _adding = null;
    _added = null;
    openRow = null;
  }

  void showRow(String row) => setState(() {
    _clear();
    openRow = row;
  });

  void _closeRow() {
    final card = openRow;
    setState(_clear);
    afterBuild(() {
      if (mounted && card != null) focusCard(card);
    });
  }

  KeyEventResult? pickKey(String card, KeyEvent event) => null;

  void focusCard(String card) {
    final at = _cards[placeOf(card)];
    if (at?.context != null) at!.requestFocus();
  }

  KeyEventResult _cardKey(BridgeRow row, String card, KeyEvent event) {
    if (event is KeyUpEvent) return .ignored;
    if (pickKey(card, event) case final done?) return done;
    if (event is! KeyDownEvent) return .ignored;
    if (Keymap.of(context).pressed(event, .openRowInNewTab)) {
      unawaited(widget.data.open(row));
      return .handled;
    }
    if (event.logicalKey == .enter &&
        !HardwareKeyboard.instance.isLeadPressed) {
      showRow(card);
      return .handled;
    }
    return .ignored;
  }

  Widget focusable(
    BridgeRow row,
    Widget child, {
    bool listed = false,
    String? card,
    String? note,
    bool echoed = false,
    bool? picked,
    ValueChanged<bool>? onFocus,
  }) {
    final ws = context.ws;
    final key = card ?? rowKey(row);
    return Focus(
      focusNode: listed ? null : focusOf(key),
      onKeyEvent: (_, event) => _cardKey(row, key, event),
      onFocusChange: onFocus,
      child: Builder(
        builder: (context) => Semantics(
          container: true,
          button: true,
          selected: picked,
          child: DecoratedBox(
            position: .foreground,
            decoration: BoxDecoration(
              borderRadius: .circular(WsMetrics.radius),
              border: Focus.of(context).hasPrimaryFocus
                  ? .all(color: ws.accent, width: picked == null ? 2 : 3)
                  : picked ?? false
                  ? .all(color: ws.accent, width: 2)
                  : echoed
                  ? .all(color: ws.borderStrong, width: 2)
                  : null,
            ),
            child: note == null
                ? child
                : _Noted(
                    note: note,
                    shown: Focus.of(context).hasPrimaryFocus,
                    child: child,
                  ),
          ),
        ),
      ),
    );
  }

  Widget withNewCard(String place, Widget child) =>
      openRow == null &&
          _adding?.place == place &&
          widget.data.database.fields.title?.kind == .text
      ? withPopover(null, child)
      : child;

  Widget withPopover(BridgeRow? open, Widget child, {Key? key}) {
    return AnchoredMenu(
      key: key ?? (open == null ? null : ValueKey('open ${rowKey(open)}')),
      beside: RowPopover.width,
      group: _popover,
      height: RowPopover.heightFor(
        (open == null ? widget.data : widget.data.of(open))
            .database
            .fields
            .length,
        named: joined != null,
      ),
      onClose: () => setState(_clear),
      menu: (_) => RowPopover(
        key: _adding?.key,
        adding: _adding,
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

class const _Noted({
  required final String note,
  required final bool shown,
  required final Widget child,
}) extends StatefulWidget {
  @override
  State<_Noted> createState() => _NotedState();
}

class _NotedState() extends State<_Noted> {
  final _tip = GlobalKey<TooltipState>();

  @override
  void didUpdateWidget(_Noted old) {
    super.didUpdateWidget(old);
    if (old.shown == widget.shown) return;
    if (widget.shown) {
      afterBuild(() => _tip.currentState?.ensureTooltipVisible());
    } else {
      afterBuild(Tooltip.dismissAllToolTips);
    }
  }

  @override
  Widget build(BuildContext context) =>
      Tooltip(key: _tip, message: widget.note, child: widget.child);
}
