import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'joined_data.dart';
import 'lookup.dart';

const noTableOffered =
    'No Table of this View has all the values of its filters';

class TableChip extends StatelessWidget {
  const TableChip(this.name, {super.key});

  final String name;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        Icon(LucideIcons.table, size: 12, color: ws.textMuted),
        const SizedBox(width: WsMetrics.space1),
        Flexible(
          child: Text(
            name,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: smallStyle(ws.textMuted),
          ),
        ),
      ],
    );
  }
}

class NewRowButton extends StatelessWidget {
  const NewRowButton({super.key, required this.data, required this.offered});

  final JoinedData data;
  final Iterable<String> offered;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final shown = Row(
      children: [
        Icon(LucideIcons.plus, size: 14, color: ws.textFaint),
        const SizedBox(width: WsMetrics.space2),
        Flexible(
          child: Text(
            offered.length == 1
                ? 'New in ${data.nameOf(offered.single)}'
                : 'New',
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: compactStyle(ws.textFaint),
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

class NewRowEntry extends StatefulWidget {
  const NewRowEntry({
    super.key,
    required this.data,
    required this.offered,
    required this.filters,
    required this.onClose,
    this.onAdded,
    this.widths,
  });

  final JoinedData data;
  final Map<String, Map<String, BridgeCell>> offered;
  final List<BridgeFilter> filters;
  final VoidCallback onClose;
  final VoidCallback? onAdded;
  final (double, double)? widths;

  @override
  State<NewRowEntry> createState() => _NewRowEntryState();
}

enum _Stage { typing, sending, refused }

class _Entry {
  _Entry(this.table, void Function(_Entry) changed) {
    text.addListener(() {
      if (text.text == _known) return;
      _known = text.text;
      changed(this);
    });
  }

  final text = TextEditingController();
  String? table;
  _Stage stage = _Stage.typing;
  String? refusal;
  String _known = '';

  String get title => text.text.trim();
}

class _NewRowEntryState extends State<NewRowEntry> {
  late _Entry _shown = _entry();
  late final _focus = FocusNode(debugLabel: 'New row', onKeyEvent: _key);
  final _list = OverlayPortalController();
  String? _table;
  int? _pointed;
  final _entries = <_Entry>[];
  bool _leaving = false;
  Future<void> _adding = Future.value();

  JoinedData get _data => widget.data;
  List<String> get _tables => widget.offered.keys.toList();
  String get _remembered => 'new/${_data.view}';

  @override
  void initState() {
    super.initState();
    afterBuild(_focus.requestFocus);
    unawaited(_recall());
  }

  @override
  void didUpdateWidget(NewRowEntry old) {
    super.didUpdateWidget(old);
    _table = _offered(_table);
    for (final entry in _entries) {
      if (entry.stage != _Stage.sending) entry.table = _offered(entry.table);
    }
  }

  @override
  void dispose() {
    for (final entry in _entries) {
      entry.text.dispose();
    }
    _focus.dispose();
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
        ..stage = _Stage.typing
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

  void _typed(_Entry entry) {
    _leaving = false;
    if (entry.stage != _Stage.refused) return;
    setState(() {
      entry
        ..stage = _Stage.typing
        ..refusal = null;
    });
  }

  _Entry _entry() {
    final entry = _Entry(_table, _typed);
    _entries.add(entry);
    return entry;
  }

  void _drop(_Entry entry) {
    _entries.remove(entry);
    afterBuild(entry.text.dispose);
  }

  void _showNext() {
    final sending = _shown.stage == _Stage.sending;
    if (!sending && _shown.title.isNotEmpty) return;
    final waiting = _entries.where(
      (entry) => entry != _shown && entry.stage == _Stage.refused,
    );
    final next = waiting.firstOrNull ?? (sending ? _entry() : _shown);
    if (!sending && next != _shown) _drop(_shown);
    _shown = next;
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
          ..stage = _Stage.refused
          ..refusal = _data.titleRefusal(table);
      });
    }
    setState(() {
      entry
        ..stage = _Stage.sending
        ..refusal = null;
      _showNext();
    });
    final cells = {...?widget.offered[table], ...named};
    _adding = _adding.then((_) => _send(entry, _data, table, cells));
  }

  Future<void> _send(
    _Entry entry,
    JoinedData data,
    String table,
    Map<String, BridgeCell> cells,
  ) async {
    var added = true;
    try {
      await data.addTo(table, cells, widget.filters, last: true);
      data.views.state.workspace
          .remember(key: _remembered, value: table)
          .ignore();
      widget.onAdded?.call();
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
          ..stage = _Stage.refused
          ..table = _offered(entry.table);
      }
      _showNext();
    });
    _closeWhenDone();
  }

  void _leave() {
    if (_shown.title.isNotEmpty && _shown.table == null) return;
    _add();
    _leaving = true;
    _closeWhenDone();
  }

  void _discard() {
    _shown.text.clear();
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
    if (event is KeyUpEvent || !_shown.text.value.composing.isCollapsed) {
      return KeyEventResult.ignored;
    }
    _leaving = false;
    final listed = _list.isShowing;
    switch (event.logicalKey) {
      case LogicalKeyboardKey.enter || LogicalKeyboardKey.numpadEnter:
        if (event is KeyRepeatEvent) break;
        if (!listed) {
          _add();
        } else if (_pointed case final at?) {
          _choose(_tables[at]);
        }
      case LogicalKeyboardKey.tab:
        if (_tables.length < 2) break;
        listed
            ? _point(HardwareKeyboard.instance.isShiftPressed ? -1 : 1)
            : _open();
      case LogicalKeyboardKey.arrowDown when listed:
        _point(1);
      case LogicalKeyboardKey.arrowUp when listed:
        _point(-1);
      case LogicalKeyboardKey.escape when listed && _shown.table != null:
        setState(_list.hide);
      case LogicalKeyboardKey.escape:
        _discard();
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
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
          behavior: HitTestBehavior.opaque,
          onTap: many
              ? () => _list.isShowing ? setState(_list.hide) : _open()
              : null,
          child: ExcludeSemantics(
            child: Container(
              height: 22,
              padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
              decoration: roundedBox(ws.accentSubtle),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                spacing: WsMetrics.space1,
                children: [
                  Icon(LucideIcons.table, size: 12, color: ws.accent),
                  Flexible(
                    child: Text(
                      name,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: smallStyle(ws.accent),
                    ),
                  ),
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

  Widget _field() => TextField(
    key: const Key('new row title'),
    controller: _shown.text,
    focusNode: _focus,
    selectAllOnFocus: false,
    style: compactStyle(context.ws.text),
    decoration: InputDecoration.collapsed(
      hintText: titled(_data.database.fields.firstOrNull?.name),
      hintStyle: TextStyle(color: context.ws.textFaint),
    ),
  );

  Widget? _refusal() => _shown.refusal == null
      ? null
      : Semantics(
          liveRegion: true,
          child: Text(
            _shown.refusal!,
            maxLines: 2,
            overflow: TextOverflow.ellipsis,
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
      border: Border.all(color: ws.focus, width: WsMetrics.focusWidth),
      borderRadius: widths == null
          ? BorderRadius.circular(WsMetrics.radius)
          : null,
    );
    if (widths == null) {
      return Container(
        key: const Key('new row'),
        padding: const EdgeInsets.all(WsMetrics.space2),
        decoration: BoxDecoration(
          color: ws.surface,
          borderRadius: BorderRadius.circular(WsMetrics.radius),
        ),
        foregroundDecoration: ring,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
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
            padding: const EdgeInsets.symmetric(horizontal: 10),
            alignment: Alignment.centerLeft,
            child: _field(),
          ),
          Container(
            width: second,
            padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
            alignment: Alignment.centerLeft,
            child: _chip(),
          ),
          Expanded(
            child:
                _refusal() ??
                Text(
                  _tables.length > 1
                      ? '⏎ adds it, Tab changes the Table'
                      : '⏎ adds it',
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: compactStyle(ws.textFaint),
                ),
          ),
        ],
      ),
    );
  }
}
