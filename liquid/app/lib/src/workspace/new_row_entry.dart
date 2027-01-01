import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../controls.dart';
import '../owns.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../told.dart';
import 'joined_data.dart';
import 'table_data.dart';
import 'lookup.dart';

const noTableOffered =
    'No Table of this View has all the values of its filters';

class const TableChip(final String name, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Row(
      mainAxisSize: .min,
      children: [
        Icon(LucideIcons.table, size: 12, color: ws.textMuted),
        const SizedBox(width: WsMetrics.space1),
        Flexible(child: OneLine(name, smallStyle(ws.textMuted))),
      ],
    );
  }
}

class const NewRowButton({
  super.key,
  required final JoinedData data,
  required final Iterable<String> offered,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final shown = Row(
      children: [
        Icon(LucideIcons.plus, size: 14, color: ws.textFaint),
        const SizedBox(width: WsMetrics.space2),
        Flexible(
          child: OneLine(
            offered.length == 1
                ? 'New in ${data.nameOf(offered.single)}'
                : 'New',
            compactStyle(ws.textFaint),
          ),
        ),
      ],
    );
    return offered.isEmpty
        ? Tooltip(
            message: noTableOffered,
            child: Opacity(opacity: 0.5, child: shown),
          )
        : shown;
  }
}

class const NewRowEntry({
  super.key,
  required final TableData data,
  required final Map<String, Map<String, BridgeCell>> offered,
  required final List<BridgeFilter> filters,
  required final VoidCallback onClose,
  final VoidCallback? onAdded,
  final (double, double)? widths,
}) extends StatefulWidget {
  @override
  State<NewRowEntry> createState() => _NewRowEntryState();
}

enum _Stage() {
  typing,
  sending,
  refused,
}

class _Entry(var String? table) {
  final text = TextEditingController();
  TextEditingValue value = .empty;
  _Stage stage = .typing;
  String? refusal;

  String get title => value.text.trim();
}

class _NewRowEntryState() extends State<NewRowEntry> with Owns {
  late _Entry _shown = _entry();
  TextEditingController? _attached;
  late final _focus = own(FocusNode(debugLabel: 'New row', onKeyEvent: _key));
  final _list = OverlayPortalController();
  String? _table;
  int? _pointed;
  final _entries = <_Entry>[];
  bool _leaving = false;
  Future<void> _adding = Future.value();
  late final VoidCallback _finished;

  TableData get _data => widget.data;
  List<String> get _tables => widget.offered.keys.toList();
  String get _remembered => 'new/${_data.view}';

  @override
  void initState() {
    super.initState();
    _finished = _data.views.state.finishing.add(_finish);
    afterBuild(_focus.requestFocus);
    unawaited(_recall());
  }

  @override
  void didUpdateWidget(NewRowEntry old) {
    super.didUpdateWidget(old);
    _table = _offered(_table);
    for (final entry in _entries) {
      if (entry.stage != .sending) entry.table = _offered(entry.table);
    }
  }

  @override
  void dispose() {
    _finished();
    for (final entry in _entries) {
      entry.text.dispose();
    }
    super.dispose();
  }

  String? _offered(String? table) =>
      widget.offered.containsKey(table) ? table : null;

  Future<void> _recall() async {
    var last = _tables.length == 1 ? _tables.single : null;
    if (last == null) {
      try {
        last = await _data.views.state.workspace.remembered(key: _remembered);
      } on Object {
        last = null;
      }
    }
    if (!mounted || _table != null) return;
    if (widget.offered.containsKey(last)) {
      setState(() => _shown.table ??= _table = last);
    } else {
      _open();
    }
  }

  void _open() => setState(() {
    final now = _shown.table;
    _pointed = now == null ? null : (_tables.indexOf(now) + 1) % _tables.length;
    _list.show();
  });

  void _choose(String table) {
    setState(() {
      _shown
        ..table = _table = table
        ..stage = .typing
        ..refusal = null;
      _list.hide();
    });
    _focus.requestFocus();
  }

  void _point(int by) => setState(() {
    final now = _pointed;
    _pointed = now == null
        ? (by > 0 ? 0 : _tables.length - 1)
        : (now + by) % _tables.length;
  });

  void _typed() {
    final entry = _shown;
    final before = entry.value;
    entry.value = _attached!.value;
    if (before.text == entry.value.text) return;
    _leaving = false;
    if (entry.stage != .refused) return;
    setState(() {
      entry
        ..stage = .typing
        ..refusal = null;
    });
  }

  _Entry _entry() {
    final entry = _Entry(_table);
    _entries.add(entry);
    return entry;
  }

  void _drop(_Entry entry) {
    _entries.remove(entry);
    afterBuild(entry.text.dispose);
  }

  void _showNext() {
    final sending = _shown.stage == .sending;
    if (!sending && _shown.title.isNotEmpty) return;
    final waiting = _entries.where(
      (entry) => entry != _shown && entry.stage == .refused,
    );
    final next = waiting.firstOrNull ?? (sending ? _entry() : _shown);
    if (!sending && next != _shown) _drop(_shown);
    _shown = next;
    _attached?.value = next.value;
  }

  void _add() {
    final entry = _shown;
    if (entry.title.isEmpty) return setState(_showNext);
    final table = entry.table;
    if (table == null) return _open();
    final named = _data.titleFor(table, entry.title);
    if (named == null) {
      return setState(() {
        entry
          ..stage = .refused
          ..refusal = _data.titleRefusal(table);
      });
    }
    setState(() {
      entry
        ..stage = .sending
        ..refusal = null;
      _showNext();
    });
    final cells = {...?widget.offered[table], ...named};
    final (data, filters) = (_data, widget.filters);
    _adding = data.views.state.track(
      _adding.then((_) => _send(entry, data, table, cells, filters)),
    );
  }

  Future<void> _send(
    _Entry entry,
    TableData data,
    String table,
    Map<String, BridgeCell> cells,
    List<BridgeFilter> filters,
  ) async {
    var added = true;
    try {
      await data.addTo(table, cells, filters, last: true);
      if (data is JoinedData) {
        data.views.state.workspace
            .remember(key: _remembered, value: table)
            .ignore();
      }
      if (mounted) widget.onAdded?.call();
    } on Object {
      added = false;
    }
    if (mounted) _settle(entry, added: added);
  }

  void _settle(_Entry entry, {required bool added}) {
    setState(() {
      if (added) {
        _drop(entry);
      } else {
        entry
          ..stage = .refused
          ..table = _offered(entry.table);
      }
      _showNext();
    });
    _closeWhenDone();
  }

  void _finish() {
    if (_shown.stage == .typing &&
        _shown.title.isNotEmpty &&
        _shown.table != null) {
      _add();
    }
  }

  void _leave() {
    if (_shown.title.isNotEmpty && _shown.table == null) return;
    _add();
    _leaving = true;
    _closeWhenDone();
  }

  void _discard() {
    _attached?.clear();
    setState(_showNext);
    _leaving = true;
    _closeWhenDone();
  }

  void _closeWhenDone() {
    if (_leaving && _entries.length == 1 && _shown.title.isEmpty) {
      widget.onClose();
    }
  }

  KeyEventResult _key(FocusNode _, KeyEvent event) {
    if (event is KeyUpEvent || !_shown.value.composing.isCollapsed) {
      return .ignored;
    }
    _leaving = false;
    final listed = _list.isShowing;
    switch (event.logicalKey) {
      case .enter || .numpadEnter:
        if (event is KeyRepeatEvent) break;
        if (!listed) {
          _add();
        } else if (_pointed case final at?) {
          _choose(_tables[at]);
        }
      case .tab:
        if (_tables.length < 2) break;
        listed
            ? _point(HardwareKeyboard.instance.isShiftPressed ? -1 : 1)
            : _open();
      case .arrowDown when listed:
        _point(1);
      case .arrowUp when listed:
        _point(-1);
      case .escape when listed && _shown.table != null:
        setState(_list.hide);
      case .escape:
        _discard();
      default:
        return .ignored;
    }
    return .handled;
  }

  Widget _menu(BuildContext context) {
    final state = _data.views.state;
    String areaOf(String table) => titled(
      state.areas.value.byId(state.tables.value.byId(table)?.area)?.name,
    );
    return Menu(
      key: const Key('new row tables'),
      width: 270,
      keys: false,
      highlight: _pointed == null ? null : _pointed! + 1,
      entries: [
        const MenuHeading('Add to'),
        for (final table in _tables)
          MenuRow(
            key: Key('new in $table'),
            icon: LucideIcons.table,
            label: _data.nameOf(table),
            detail: areaOf(table),
            checked: table == _shown.table,
            onTap: () => _choose(table),
          ),
      ],
    );
  }

  Widget _chip() {
    final ws = context.ws;
    final many = _tables.length > 1;
    final table = _shown.table;
    final name = table == null ? 'Choose a Table' : _data.nameOf(table);
    return AnchoredMenu(
      controller: _list,
      within: this,
      width: 270,
      menu: _menu,
      child: Semantics(
        button: many,
        label: 'Table: $name',
        child: GestureDetector(
          key: const Key('new row table'),
          behavior: .opaque,
          onTap: many
              ? () => _list.isShowing ? setState(_list.hide) : _open()
              : null,
          child: ExcludeSemantics(
            child: Container(
              height: 22,
              padding: const .symmetric(horizontal: WsMetrics.space2),
              decoration: roundedBox(ws.accentSubtle),
              child: Row(
                mainAxisSize: .min,
                spacing: WsMetrics.space1,
                children: [
                  Icon(LucideIcons.table, size: 12, color: ws.accent),
                  Flexible(child: OneLine(name, smallStyle(ws.accent))),
                  if (many)
                    Icon(LucideIcons.chevronDown, size: 12, color: ws.accent),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  TextEditingController _attach() {
    final text = _shown.text;
    if (_attached != text) {
      _attached?.removeListener(_typed);
      _attached = text;
      text
        ..value = _shown.value
        ..addListener(_typed);
    }
    return text;
  }

  Widget _field() => TextField(
    key: const Key('new row title'),
    controller: _attach(),
    focusNode: _focus,
    selectAllOnFocus: false,
    style: compactStyle(context.ws.text),
    decoration: .collapsed(hintText: titled(_data.database.fields.title?.name)),
  );

  Widget? _refusal() => _shown.refusal == null
      ? null
      : Told(
          _shown.refusal!,
          child: Text(
            _shown.refusal!,
            maxLines: 2,
            overflow: .ellipsis,
            style: compactStyle(context.ws.warning),
          ),
        );

  @override
  Widget build(BuildContext context) => TapRegion(
    groupId: this,
    onTapInside: (_) => _leaving = false,
    onTapOutside: (_) => _leave(),
    child: _line(context.ws),
  );

  Widget _line(WsPalette ws) {
    final widths = widget.widths;
    final ring = BoxDecoration(
      border: .all(color: ws.focus, width: WsMetrics.focusWidth),
      borderRadius: widths == null ? .circular(WsMetrics.radius) : null,
    );
    if (widths == null) {
      return Container(
        key: const Key('new row'),
        padding: const .all(WsMetrics.space2),
        decoration: BoxDecoration(
          color: ws.surface,
          borderRadius: .circular(WsMetrics.radius),
        ),
        foregroundDecoration: ring,
        child: Column(
          crossAxisAlignment: .start,
          mainAxisSize: .min,
          spacing: WsMetrics.space1,
          children: [_chip(), _field(), ?_refusal()],
        ),
      );
    }
    final (first, second) = widths;
    return Container(
      key: const Key('new row'),
      height: WsMetrics.rowTable,
      color: ws.card,
      foregroundDecoration: ring,
      child: Row(
        children: [
          Container(
            width: first,
            padding: const .symmetric(horizontal: 10),
            alignment: .centerLeft,
            child: _field(),
          ),
          if (second > 0)
            Container(
              width: second,
              padding: const .symmetric(horizontal: WsMetrics.space2),
              alignment: .centerLeft,
              child: _chip(),
            ),
          Expanded(
            child:
                _refusal() ??
                OneLine(
                  shownKeys(
                    _tables.length > 1
                        ? '⏎ adds it, Tab changes the Table'
                        : '⏎ adds it',
                  ),
                  compactStyle(ws.textFaint),
                ),
          ),
        ],
      ),
    );
  }
}
