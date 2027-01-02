import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'after_build.dart';
import 'controls.dart';
import 'menu.dart';
import 'owned_subtree.dart';
import 'pasted_keys/key_pastes.dart';
import 'owns.dart';
import 'theme/icons.dart';
import 'theme/theme.dart';
import 'theme/tokens.g.dart';
import 'told.dart';

final class const Found(
  final List<MenuEntry>? rows, {
  final String? heading,
  final List<MenuEntry> first = const [],
  final List<MenuEntry> last = const [],
  final String? note,
  final Future<Found> Function()? then,
  final Future<Found> Function()? more,
}) {
  const Found.later(Future<Found> Function() then) : this(null, then: then);
}

class const SearchField({
  super.key,
  final Key? field,
  required final String hint,
  final TextEditingController? controller,
  final FocusNode? focusNode,
  final ValueChanged<String>? onChanged,
  final ValueChanged<String>? onSubmitted,
  final double height = 36,
}) extends StatefulWidget {
  @override
  State<SearchField> createState() => _SearchFieldState();
}

class _SearchFieldState() extends State<SearchField> with Owns {
  late final _text = widget.controller ?? own(TextEditingController());
  late final _focus =
      widget.focusNode ?? own(FocusNode(debugLabel: 'Search field'));

  void _clear() {
    _text.clear();
    widget.onChanged?.call('');
    _focus.requestFocus();
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return ListenableBuilder(
      listenable: _text,
      builder: (context, _) => WithoutKeys(
        builder: (keys) => TextField(
          key: widget.field,
          inputFormatters: [keys],
          contextMenuBuilder: keys.menu,
          controller: _text,
          focusNode: _focus,
          onChanged: widget.onChanged,
          onSubmitted: widget.onSubmitted,
          style: compactStyle(ws.text),
          textAlignVertical: .center,
          decoration: InputDecoration(
            isDense: true,
            contentPadding: const .symmetric(vertical: WsMetrics.space1),
            hintText: widget.hint,
            prefixIcon: SmallIcon(LucideIcons.search, ws.textFaint),
            prefixIconConstraints: BoxConstraints(
              minWidth: 28,
              minHeight: widget.height,
            ),
            suffixIcon: _text.text.isEmpty
                ? null
                : LiquidIconButton(
                    icon: LucideIcons.x,
                    tooltip: 'Clear search',
                    onPressed: _clear,
                  ),
            suffixIconConstraints: const BoxConstraints(),
            border: OutlineInputBorder(
              borderRadius: .circular(WsMetrics.radius),
            ),
          ),
        ),
      ),
    );
  }
}

class const SearchMenu({
  super.key,
  required final Key searchKey,
  required final String hint,
  required final Found Function(String typed) find,
  final VoidCallback? onClose,
  final String none = 'No results',
  final String? empty,
  final String Function(Object error)? failed,
  final Duration wait = .zero,
  final Object? again,
  final bool roomy = false,
  final FocusNode? focus,
  final TextEditingController? controller,
  final ValueChanged<bool>? onTab,
  final VoidCallback? onSubmittedRow,
  final void Function(KeyEventResult Function(KeyEvent event)? keys)? onKeys,
  final List<Widget> tools = const [],
}) extends StatefulWidget {
  @override
  State<SearchMenu> createState() => _SearchMenuState();
}

class _SearchMenuState() extends State<SearchMenu> {
  static const _ahead = 4 * WsMetrics.rowMenu;

  late final _typed = widget.controller ?? TextEditingController();
  late String _query = _typed.text;
  late final _own = FocusNode(debugLabel: 'Search');
  late final _focus = (widget.focus ?? _own)
    ..onKeyEvent = (_, event) => _key(event);
  Timer? _waiting;
  var _asked = 0;
  var _found = const Found([]);
  String? _foundFor;
  Found? _continued;
  var _reading = false;
  Object? _problem;
  var _entries = const <MenuEntry>[];
  var _open = const <int>[];
  var _at = -1;
  var _moved = false;

  @override
  void initState() {
    super.initState();
    _follow(widget.find(_query), _query);
    _typed.addListener(_changed);
    widget.onKeys?.call(_key);
    if (widget.focus == null) afterBuild(_focus.requestFocus);
  }

  @override
  void didUpdateWidget(SearchMenu old) {
    super.didUpdateWidget(old);
    final typed = _typed.text;
    final found = widget.find(typed);
    if (widget.again != old.again) {
      _foundFor = null;
      _follow(found, typed, now: true);
    } else if (found.rows != null &&
        (found.then == null || _reading || _problem != null)) {
      _show(found, typed);
    }
  }

  @override
  void dispose() {
    _waiting?.cancel();
    widget.onKeys?.call(null);
    _typed.removeListener(_changed);
    if (widget.controller == null) _typed.dispose();
    _own.dispose();
    super.dispose();
  }

  void _changed() {
    if (_query == _typed.text) return;
    _query = _typed.text;
    setState(() {
      _moved = false;
      _follow(widget.find(_query), _query);
    });
  }

  KeyEventResult _key(KeyEvent event) {
    if (event.logicalKey == .tab &&
        event is! KeyUpEvent &&
        _typed.value.composing.isCollapsed &&
        widget.onTab != null) {
      widget.onTab!(HardwareKeyboard.instance.isShiftPressed);
      return .handled;
    }
    return _keys.key(event);
  }

  void _follow(Found found, String typed, {bool now = false}) {
    _waiting?.cancel();
    final asked = ++_asked;
    _problem = null;
    if (found.rows != null) _show(found, typed);
    final then = found.then;
    _reading = then != null;
    if (then == null) return;
    void read() => unawaited(_read(then, asked, typed));
    if (now || typed.isEmpty || widget.wait == .zero) {
      read();
    } else {
      _waiting = Timer(widget.wait, read);
    }
  }

  Future<void> _read(
    Future<Found> Function() read,
    int asked,
    String typed,
  ) async {
    final Found found;
    try {
      found = await read();
    } on Object catch (error) {
      if (!mounted || asked != _asked) return;
      setState(() {
        _reading = false;
        _problem = error;
        if (_foundFor != typed) _show(const Found([]), typed);
      });
      return;
    }
    if (mounted && asked == _asked) setState(() => _follow(found, typed));
  }

  void _show(Found found, String typed) {
    final rows = found.rows!;
    _found = found;
    final entries = [
      ...found.first,
      if (found.heading case final heading? when rows.isNotEmpty)
        MenuHeading(heading),
      ...rows,
      ...found.last,
    ];
    _entries = entries;
    _open = [
      for (final (index, entry) in entries.indexed)
        if (entry is MenuRow && entry.onTap != null) index,
    ];
    if (typed != _foundFor || !_moved) {
      _moved = false;
      _at = _start(typed);
    } else if (!_open.contains(_at)) {
      _at = _open.lastWhere(
        (index) => index <= _at,
        orElse: () => _open.firstOrNull ?? -1,
      );
    }
    _foundFor = typed;
  }

  int _start(String typed) {
    int? first(bool Function(MenuEntry entry) test) =>
        _open.where((index) => test(_entries[index])).firstOrNull;
    final wanted = typed.trim().isEmpty
        ? first((entry) => entry is MenuRow && entry.checked)
        : first(_found.rows!.contains) ?? first(_found.last.contains);
    return wanted ?? _open.firstOrNull ?? -1;
  }

  Future<void> _continue() async {
    final (found, more) = (_found, _found.more);
    if (_foundFor != _typed.text ||
        more == null ||
        identical(found, _continued)) {
      return;
    }
    _continued = found;
    final (asked, typed) = (_asked, _typed.text);
    try {
      final next = await more();
      if (!mounted || asked != _asked) return;
      setState(() {
        _moved = true;
        _show(next, typed);
      });
    } on Object catch (error) {
      if (mounted && asked == _asked) setState(() => _problem = error);
    }
  }

  void _highlight(int index) => setState(() {
    _at = index;
    _moved = true;
  });

  Picker get _keys => Picker(
    field: _typed,
    count: _open.length,
    chosen: _at < 0 ? null : _open.indexOf(_at),
    onChoose: (index) => _highlight(_open[index]),
    onTake: (_) => _take(),
    onEscape:
        widget.onClose ??
        (widget.focus == null ? () => Navigator.of(context).pop() : null),
  );

  void _take() {
    if (_at < 0 || _foundFor != _typed.text) return;
    final row = _entries[_at] as MenuRow;
    final submitted = _found.rows?.contains(row) ?? false;
    row.onTap!();
    if (submitted) widget.onSubmittedRow?.call();
  }

  bool _scrolled(ScrollMetrics metrics) {
    if (metrics.axis == .vertical && metrics.extentAfter < _ahead) {
      unawaited(_continue());
    }
    return false;
  }

  Widget _field(WsPalette ws) => widget.roomy
      ? Container(
          constraints: const BoxConstraints(minHeight: 48),
          padding: const .symmetric(horizontal: WsMetrics.space3),
          decoration: ruledBox(ws),
          child: Row(
            spacing: WsMetrics.space3,
            children: [
              Icon(
                LucideIcons.search,
                size: WsMetrics.iconMd,
                color: ws.textFaint,
              ),
              Expanded(
                child: WithoutKeys(
                  builder: (keys) => TextField(
                    key: widget.searchKey,
                    inputFormatters: [keys],
                    contextMenuBuilder: keys.menu,
                    controller: _typed,
                    focusNode: _focus,
                    onSubmitted: (_) => _take(),
                    style: TextStyle(
                      fontSize: WsMetrics.fsProse,
                      color: ws.text,
                    ),
                    decoration: .collapsed(hintText: widget.hint),
                  ),
                ),
              ),
              ...widget.tools,
            ],
          ),
        )
      : Padding(
          padding: const .fromLTRB(
            WsMetrics.space2,
            WsMetrics.space2,
            WsMetrics.space2,
            0,
          ),
          child: SearchField(
            field: widget.searchKey,
            hint: widget.hint,
            controller: _typed,
            focusNode: _focus,
            onSubmitted: (_) => _take(),
          ),
        );

  Widget _said(String text, Color color) => Padding(
    padding: const .symmetric(
      horizontal: WsMetrics.space3,
      vertical: WsMetrics.space2,
    ),
    child: Told(text, child: Text(text, style: smallStyle(color))),
  );

  Widget? _status(WsPalette ws) {
    if (_problem case final problem?) {
      return _said(
        widget.failed?.call(problem) ?? 'Could not search. $problem',
        ws.danger,
      );
    }
    if (_found.rows!.isNotEmpty) return null;
    if (_reading) return const LoadingRow();
    final typed = _typed.text.trim().isNotEmpty;
    if (!typed && _open.isNotEmpty && widget.empty == null) return null;
    return _said(
      typed ? widget.none : widget.empty ?? widget.none,
      ws.textMuted,
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return TextFieldTapRegion(
      child: Material(
        type: .transparency,
        child: Column(
          mainAxisSize: .min,
          crossAxisAlignment: .stretch,
          children: [
            _field(ws),
            if (_entries.isNotEmpty)
              Flexible(
                child: NotificationListener<ScrollMetricsNotification>(
                  onNotification: (moved) => _scrolled(moved.metrics),
                  child: NotificationListener<ScrollUpdateNotification>(
                    onNotification: (moved) => _scrolled(moved.metrics),
                    child: IgnorePointer(
                      ignoring: _foundFor != _typed.text,
                      child: Menu(
                        entries: _entries,
                        framed: false,
                        highlight: _at,
                        onHighlight: _highlight,
                        resetOn: _foundFor,
                      ),
                    ),
                  ),
                ),
              ),
            ?_status(ws),
            if (_found.note case final note?) _said(note, ws.textMuted),
          ],
        ),
      ),
    );
  }
}

Future<T?> searchDialog<T>(
  BuildContext context,
  Widget Function(ValueChanged<T> choose) menu,
) => showOwnedDialog<T>(
  context: context,
  barrierColor: context.ws.scrim,
  builder: (context) => Dialog(
    backgroundColor: context.ws.surface,
    shape: RoundedRectangleBorder(borderRadius: .circular(WsMetrics.radius)),
    child: ConstrainedBox(
      constraints: const BoxConstraints(maxWidth: 360, maxHeight: 420),
      child: menu(Navigator.of(context).pop),
    ),
  ),
);

class const SearchPalette({
  super.key,
  required final double width,
  required final SearchMenu menu,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => LargeDialog(
    onClose: menu.onClose!,
    alignment: .topCenter,
    child: Padding(
      padding: const .only(top: 96),
      child: FloatingPanel(
        dialog: true,
        width: width,
        constraints: const BoxConstraints(maxHeight: 520),
        child: menu,
      ),
    ),
  );
}
