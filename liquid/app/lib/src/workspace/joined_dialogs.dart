import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:intl/intl.dart';

import '../after_build.dart';
import '../controls.dart';
import '../entry_switch.dart';
import '../rust/api/database.dart';
import '../rust/api/joined.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'automations.dart' show DialogHeader;
import 'choice_anchor.dart';
import 'field_panel.dart';
import 'joined_data.dart';
import 'joined_menus.dart' show addable;
import 'lookup.dart';
import 'page_icon.dart';
import '../menu.dart';
import 'table_cells.dart';
import 'workspace_state.dart';

part 'joined_fields.dart';
part 'joined_values.dart';

const _fieldsWidth = 760.0;
const _tablesWidth = 440.0;
const _dialogHeight = 640.0;

Widget _framed({
  required Key key,
  required double width,
  required VoidCallback onClose,
  required Widget child,
}) => CallbackShortcuts(
  bindings: {const SingleActivator(LogicalKeyboardKey.escape): onClose},
  child: Dialog(
    key: key,
    backgroundColor: Colors.transparent,
    elevation: 0,
    child: FloatingPanel(
      width: width,
      constraints: const BoxConstraints(maxHeight: _dialogHeight),
      child: Material(type: MaterialType.transparency, child: child),
    ),
  ),
);

Future<List<String>?> chooseTables(
  BuildContext context,
  WorkspaceState state, {
  required String page,
  required String view,
  required List<String> now,
}) => showDialog<List<String>>(
  context: context,
  barrierColor: context.ws.scrim,
  builder: (_) => _TablesDialog(state: state, page: page, view: view, now: now),
);

class _TablesDialog extends StatefulWidget {
  const _TablesDialog({
    required this.state,
    required this.page,
    required this.view,
    required this.now,
  });

  final WorkspaceState state;
  final String page;
  final String view;
  final List<String> now;

  @override
  State<_TablesDialog> createState() => _TablesDialogState();
}

typedef _Offer = ({BridgeTable table, String? area});

class _TablesDialogState extends State<_TablesDialog> {
  final _search = TextEditingController();
  late final _focus = FocusNode(debugLabel: 'Search Tables', onKeyEvent: _key);
  late final _chosen = [
    for (final table in widget.now)
      if (_state.tables.value.byId(table) != null) table,
  ];
  final _counts = <String, int?>{};
  BridgeJoinedTables? _told;
  int _asked = 0;
  int? _pointed;

  WorkspaceState get _state => widget.state;

  @override
  void initState() {
    super.initState();
    afterBuild(_focus.requestFocus);
    for (final table in _chosen) {
      unawaited(_count(table));
    }
    unawaited(_tell());
  }

  @override
  void dispose() {
    _search.dispose();
    _focus.dispose();
    super.dispose();
  }

  Future<void> _count(String table) async {
    if (_counts.containsKey(table)) return;
    _counts[table] = null;
    try {
      final answer = await _state.read(
        query(BridgeQueryKind.rows, block: table, limit: 0),
      );
      if (mounted) setState(() => _counts[table] = answer.count);
    } on Object {
      return;
    }
  }

  Future<void> _tell() async {
    final asked = ++_asked;
    if (_chosen.length < 2) {
      setState(() => _told = null);
      return;
    }
    try {
      final answer = await _state.read(
        query(
          BridgeQueryKind.joinedTables,
          page: widget.page,
          view: widget.view,
          tables: _chosen,
        ),
      );
      if (mounted && asked == _asked) setState(() => _told = answer.joined);
    } on Object catch (error) {
      _state.readFailed(error);
    }
  }

  List<_Offer> _offers() {
    final typed = _search.text.trim().toLowerCase();
    final areas = _state.areas.value;
    final found = [
      for (final table in _state.tables.value)
        if (titled(table.name).toLowerCase().contains(typed)) table,
    ];
    final offers = <_Offer>[];
    for (final area in areas) {
      final held = found.where((table) => table.area == area.id);
      offers.addAll([
        for (final (at, table) in held.indexed)
          (table: table, area: at == 0 ? area.name : null),
      ]);
    }
    return offers;
  }

  void _toggle(String table) {
    setState(() {
      _chosen.contains(table) ? _chosen.remove(table) : _chosen.add(table);
      if (_search.text.isNotEmpty) {
        _search.clear();
        _pointed = null;
      }
    });
    unawaited(_count(table));
    unawaited(_tell());
    _focus.requestFocus();
  }

  VoidCallback? get _confirm => _chosen.isEmpty
      ? null
      : () =>
            Navigator.of(context)
                .pop(listEquals(_chosen, widget.now) ? null : _chosen);

  KeyEventResult _key(FocusNode _, KeyEvent event) {
    if (event is KeyUpEvent || !_search.value.composing.isCollapsed) {
      return KeyEventResult.ignored;
    }
    final offers = _offers();
    final pointed =
        _pointed ?? (_search.text.trim().isEmpty || offers.isEmpty ? null : 0);
    void point(int by) => setState(
      () => _pointed = offers.isEmpty
          ? null
          : pointed == null
          ? (by > 0 ? 0 : offers.length - 1)
          : (pointed + by) % offers.length,
    );
    switch (event.logicalKey) {
      case LogicalKeyboardKey.arrowDown:
        point(1);
      case LogicalKeyboardKey.arrowUp:
        point(-1);
      case LogicalKeyboardKey.enter || LogicalKeyboardKey.numpadEnter:
        if (event is KeyRepeatEvent) break;
        if (pointed != null &&
            pointed < offers.length &&
            !HardwareKeyboard.instance.isMetaPressed) {
          _toggle(offers[pointed].table.id);
        } else {
          _confirm?.call();
        }
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  String _confirmLabel(NumberFormat numbers) {
    final counts = [for (final table in _chosen) _counts[table]];
    if (counts.isEmpty || counts.contains(null)) return 'Show rows';
    final rows = counts.fold(0, (sum, count) => sum + count!);
    return 'Show ${numbers.format(rows)} ${rows == 1 ? 'row' : 'rows'}';
  }

  Widget _row(_Offer offer, bool pointed, NumberFormat numbers) {
    final ws = context.ws;
    final table = offer.table;
    final on = _chosen.contains(table.id);
    final name = titled(table.name);
    unawaited(_count(table.id));
    final count = _counts[table.id];
    return Column(
      key: ValueKey(table.id),
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        if (offer.area case final area?)
          Padding(
            padding: const EdgeInsets.fromLTRB(
              WsMetrics.space3,
              WsMetrics.space3,
              WsMetrics.space3,
              WsMetrics.space1,
            ),
            child: Text(titled(area), style: smallStyle(ws.textFaint)),
          ),
        Semantics(
          container: true,
          checked: on,
          label: name,
          onTap: () => _toggle(table.id),
          child: ExcludeSemantics(
            child: InkWell(
              key: Key('choose ${table.id}'),
              canRequestFocus: false,
              borderRadius: BorderRadius.circular(WsMetrics.radius),
              hoverColor: ws.glassHighlight,
              onTap: () => _toggle(table.id),
              child: Container(
                height: WsMetrics.rowMenu,
                padding: const EdgeInsets.symmetric(
                  horizontal: WsMetrics.space3,
                ),
                decoration: roundedBox(pointed ? ws.glassHighlight : null),
                child: Row(
                  spacing: WsMetrics.space3,
                  children: [
                    CellCheckbox(checked: on),
                    PageIcon(
                      table.icon,
                      fallback: LucideIcons.table,
                      size: WsMetrics.iconSm,
                      color: ws.textFaint,
                    ),
                    Expanded(child: cellText(name, style: uiStyle(ws.text))),
                    if (count != null)
                      Text(
                        '${numbers.format(count)} '
                        '${count == 1 ? 'row' : 'rows'}',
                        style: smallStyle(ws.textFaint),
                      ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final numbers = NumberFormat.decimalPattern();
    final offers = _offers();
    final typed = _search.text.trim().isNotEmpty;
    final pointed = _pointed ?? (typed ? 0 : null);
    final columns = _told?.columns ?? const <BridgeJoinedColumn>[];
    final joined = columns.where((column) => column.members.length > 1).length;
    final checks = columns.where((column) => column.check).length;
    return _framed(
      key: const Key('view tables'),
      width: _tablesWidth,
      onClose: () => Navigator.of(context).pop(),
      child: Padding(
        padding: const EdgeInsets.all(WsMetrics.space4),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: WsMetrics.space2,
          children: [
            Text(
              'Tables in this View',
              style: uiStyle(ws.text, WsMetrics.fwSemibold),
            ),
            Container(
              height: 30,
              padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
              decoration: roundedBox(null, border: ws.borderStrong),
              child: Row(
                spacing: WsMetrics.space2,
                children: [
                  Icon(LucideIcons.search, size: 14, color: ws.textFaint),
                  Expanded(
                    child: TextField(
                      key: const Key('search view tables'),
                      controller: _search,
                      focusNode: _focus,
                      onChanged: (_) => setState(() => _pointed = null),
                      style: compactStyle(ws.text),
                      decoration: InputDecoration.collapsed(
                        hintText: 'Search Tables',
                        hintStyle: TextStyle(color: ws.textFaint),
                      ),
                    ),
                  ),
                ],
              ),
            ),
            Flexible(
              child: offers.isEmpty
                  ? Padding(
                      padding: const EdgeInsets.all(WsMetrics.space3),
                      child: Text(
                        typed ? 'No results' : 'No Tables yet',
                        style: compactStyle(ws.textFaint),
                      ),
                    )
                  : ListView.builder(
                      shrinkWrap: true,
                      itemCount: offers.length,
                      itemBuilder: (context, index) =>
                          _row(offers[index], index == pointed, numbers),
                    ),
            ),
            Divider(height: WsMetrics.space2, color: ws.border),
            Row(
              spacing: WsMetrics.space3,
              children: [
                Expanded(
                  child: _told == null
                      ? const SizedBox.shrink()
                      : Text.rich(
                          TextSpan(
                            text:
                                '$joined ${joined == 1 ? 'field' : 'fields'} '
                                'joined.',
                            children: [
                              if (checks > 0)
                                TextSpan(
                                  text: ' $checks to check',
                                  style: TextStyle(color: ws.warning),
                                ),
                            ],
                          ),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: compactStyle(ws.textMuted),
                        ),
                ),
                SecondaryButton(
                  label: 'Cancel',
                  shortcut: 'esc',
                  onPressed: () => Navigator.of(context).pop(),
                ),
                PrimaryButton(
                  label: _confirmLabel(numbers),
                  onPressed: _confirm,
                  disabledReason: 'Choose at least one Table',
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
