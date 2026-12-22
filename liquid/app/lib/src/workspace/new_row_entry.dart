import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../text.dart';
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

class _NewRowEntryState extends State<NewRowEntry> {
  late TextEditingController _title = _entry();
  late final _focus = FocusNode(debugLabel: 'New row', onKeyEvent: _key);
  final _list = OverlayPortalController();
  String? _table;
  int? _pointed;
  String? _refused;
  String _refusedText = '';
  final _sent = <TextEditingController>[];
  final _returned = <TextEditingController>[];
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
    if (_table != null && !widget.offered.containsKey(_table)) _table = null;
  }

  @override
  void dispose() {
    for (final entry in [_title, ..._sent, ..._returned]) {
      entry.dispose();
    }
    _focus.dispose();
    super.dispose();
  }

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
      setState(() => _table = last);
    } else {
      _open();
    }
  }

  void _open() => setState(() {
    final now = _table;
    _pointed = now == null ? null : (_tables.indexOf(now) + 1) % _tables.length;
    _list.show();
  });

  void _choose(String table) {
    setState(() {
      _table = table;
      _refused = null;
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
    if (_refused != null && _title.text != _refusedText) {
      setState(() => _refused = null);
    }
  }

  TextEditingController _entry() =>
      TextEditingController()..addListener(_typed);

  void _settle(TextEditingController sent, {required bool added}) {
    if (!mounted) return;
    _sent.remove(sent);
    added ? afterBuild(sent.dispose) : _returned.add(sent);
    if (_title.text.isNotEmpty || _returned.isEmpty) return;
    final empty = _title;
    setState(() => _title = _returned.removeAt(0));
    afterBuild(empty.dispose);
  }

  void _add() {
    final (table, title) = (_table, _title.text.trim());
    if (title.isEmpty) return;
    if (table == null) return _open();
    final data = _data;
    final named = data.titleFor(table, title);
    if (named == null) {
      return setState(() {
        _refusedText = _title.text;
        _refused = data.titleRefusal(table);
      });
    }
    final sent = _title;
    setState(() {
      _sent.add(sent);
      _title = _entry();
    });
    final cells = {...?widget.offered[table], ...named};
    _adding = _adding.then((_) async {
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
      _settle(sent, added: added);
    });
  }

  Future<void> _leave() async {
    if (_title.text.trim().isNotEmpty) {
      if (_table == null) return;
      _add();
    }
    await _adding;
    if (mounted && _title.text.trim().isEmpty) widget.onClose();
  }

  KeyEventResult _key(FocusNode _, KeyEvent event) {
    if (event is KeyUpEvent || !_title.value.composing.isCollapsed) {
      return KeyEventResult.ignored;
    }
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
      case LogicalKeyboardKey.escape when listed && _table != null:
        setState(_list.hide);
      case LogicalKeyboardKey.escape:
        widget.onClose();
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
            checked: table == _table,
            onTap: () => _choose(table),
          ),
      ],
    );
  }

  Widget _chip() {
    final ws = context.ws;
    final many = _tables.length > 1;
    final name = _table == null ? 'Choose a Table' : _data.nameOf(_table);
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
    controller: _title,
    focusNode: _focus,
    selectAllOnFocus: false,
    style: compactStyle(context.ws.text),
    decoration: InputDecoration.collapsed(
      hintText: titled(_data.database.fields.firstOrNull?.name),
      hintStyle: TextStyle(color: context.ws.textFaint),
    ),
  );

  Widget? _refusal() => _refused == null
      ? null
      : Semantics(
          liveRegion: true,
          child: Text(
            _refused!,
            maxLines: 2,
            overflow: TextOverflow.ellipsis,
            style: compactStyle(context.ws.warning),
          ),
        );

  @override
  Widget build(BuildContext context) => TapRegion(
    groupId: this,
    onTapOutside: (_) => unawaited(_leave()),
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
