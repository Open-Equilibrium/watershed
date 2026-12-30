import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../format.dart' show grouped;
import '../rust/api/several_rows.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import 'reread.dart';

typedef PickedRow = ({String table, String row});

const mostPicked = 1000;

class const PickSource({
  required final Future<List<PickedRow>> Function() rows,
  required final NowShown shown,
});

typedef NowShown = BridgeRowsShown Function();

typedef PickedRows = ({List<PickedRow> rows, NowShown shown});

class PicksOnPage() {
  RowPicks? _now;
}

class RowPicks({
  required final PickSource table,
  required final PicksOnPage page,
}) extends ChangeNotifier {
  PickSource? layout;

  PickSource get _from => layout ?? table;

  var _rows = <PickedRow>{};
  var _before = const <PickedRow>{};
  Set<PickedRow>? _shown;
  int? _wanted;
  Object? anchor;
  Object? reach;
  int _turn = 0;
  Future<void> _acting = Future.value();
  final _once = <Object>{};
  final tools = FocusNode(debugLabel: 'Selection tools', skipTraversal: true);
  FocusNode? _left;
  var _disposed = false;

  late final recheck = Reread(_recheck);

  bool get active => _rows.isNotEmpty;
  int get count => _rows.length;
  Set<PickedRow> get rows => _rows;

  bool get full =>
      count >= mostPicked ||
      switch (_shown) {
        final shown? => shown.length <= count && _rows.containsAll(shown),
        null => false,
      };

  bool holds(PickedRow row) => _rows.contains(row);

  String get text => switch (_wanted) {
    final wanted? => '${grouped(count)} of ${grouped(wanted)} selected',
    null => '${grouped(count)} selected',
  };

  void _set(Iterable<PickedRow> rows) {
    final began = !active;
    final wanted = rows.toSet();
    _wanted = wanted.length > mostPicked ? wanted.length : null;
    _rows = _wanted == null ? wanted : wanted.take(mostPicked).toSet();
    if (_rows.isEmpty) {
      anchor = reach = _shown = null;
      _before = const {};
    } else if (began) {
      recheck().ignore();
    }
    notifyListeners();
  }

  int begin() {
    final before = page._now;
    page._now = this;
    if (before != this) before?.clear();
    return ++_turn;
  }

  bool goesOn(int turn) => turn == _turn;

  void toggle(PickedRow row, Object line) {
    begin();
    final now = {..._rows};
    if (!now.remove(row)) now.add(row);
    anchor = reach = line;
    _before = now;
    _set(now);
  }

  void extend(Iterable<PickedRow> range, Object line) {
    reach = line;
    _set(_before.followedBy(range));
  }

  Future<void> all() async {
    final turn = begin();
    final rows = {...await _from.rows()};
    if (!goesOn(turn)) return;
    anchor = reach = null;
    _before = rows.take(mostPicked).toSet();
    _shown = rows;
    _set(rows);
  }

  void clear() {
    _turn++;
    if (active) _set(const []);
  }

  Future<void> act(
    Future<void> Function(PickedRows picked) run, {
    Object? once,
  }) {
    if (!active || once != null && !_once.add(once)) return Future.value();
    final (rows, shown, listed) = (
      _rows,
      _from.shown(),
      _from.rows()..ignore(),
    );
    final done = _acting
        .then((_) async {
          final picked = [
            for (final row in {...await listed})
              if (rows.contains(row)) row,
          ];
          if (picked.isNotEmpty) {
            await run((
              rows: picked,
              shown: () => _disposed ? shown : _from.shown(),
            ));
          }
        })
        .whenComplete(() => _once.remove(once));
    _acting = done.then((_) {}, onError: (_) {});
    return done;
  }

  Future<void> _recheck() async {
    final rows = _rows;
    if (rows.isEmpty) return;
    final Set<PickedRow> shown;
    try {
      shown = {...await _from.rows()};
    } on Object {
      return;
    }
    if (!active) return;
    if (!identical(rows, _rows)) return recheck().ignore();
    _shown = shown;
    if (shown.containsAll(rows)) return notifyListeners();
    _before = _before.intersection(shown);
    _set(rows.intersection(shown));
  }

  bool toTools() {
    final first = tools.traversalDescendants.firstOrNull;
    if (first == null) return false;
    _left = FocusManager.instance.primaryFocus;
    first.requestFocus();
    return true;
  }

  KeyEventResult inTools(FocusNode _, KeyEvent event) {
    if (event is! KeyDownEvent || event.logicalKey != .escape) return .ignored;
    if (_left case final left? when left.context != null) left.requestFocus();
    clear();
    return .handled;
  }

  @override
  void dispose() {
    _disposed = true;
    tools.dispose();
    _turn++;
    _rows = const {};
    if (page._now == this) page._now = null;
    super.dispose();
  }
}

bool deletesPicked(BuildContext context, KeyEvent event) {
  final keys = HardwareKeyboard.instance;
  final alone =
      !keys.isMetaPressed && !keys.isControlPressed && !keys.isAltPressed;
  return switch (event.logicalKey) {
    .backspace || .delete when alone => true,
    _ => Keymap.of(context).pressed(event, .deleteRow),
  };
}

KeyEventResult? keyWhilePicked(
  BuildContext context,
  KeyEvent event,
  RowPicks picks, {
  required bool inCells,
  required void Function(int by, {required bool far}) reach,
  required void Function(Object error) onError,
  required VoidCallback delete,
}) {
  final keys = HardwareKeyboard.instance;
  final (shift, meta) = (keys.isShiftPressed, keys.isLeadPressed);
  if (keys.isAltPressed || keys.isOtherLeadPressed) {
    return _stopped(event, inCells: inCells);
  }
  final repeated = event is KeyRepeatEvent;
  switch (event.logicalKey) {
    case .escape when !shift && !meta:
      picks.clear();
    case .tab when !shift && !meta && picks.toTools():
      break;
    case .arrowUp when shift:
      reach(-1, far: meta);
    case .arrowDown when shift:
      reach(1, far: meta);
    case .keyA when meta && !shift:
      if (!repeated) {
        unawaited(picks.all().then<void>((_) {}, onError: onError));
      }
    default:
      if (!deletesPicked(context, event)) {
        return _stopped(event, inCells: inCells);
      }
      if (!repeated) delete();
  }
  return .handled;
}

KeyEventResult? _stopped(KeyEvent event, {required bool inCells}) {
  final keys = HardwareKeyboard.instance;
  final chord =
      keys.isMetaPressed || keys.isControlPressed || keys.isAltPressed;
  final stops = switch (event.logicalKey) {
    .keyC || .keyX || .keyV when chord => true,
    _ when chord => false,
    .tab => false,
    .space => true,
    .enter ||
    .numpadEnter ||
    .arrowUp ||
    .arrowDown ||
    .arrowLeft ||
    .arrowRight => inCells,
    _ => (event.character ?? '').trim().isNotEmpty,
  };
  return stops
      ? .handled
      : inCells
      ? .ignored
      : null;
}

class const PickBox({
  super.key,
  required final bool? ticked,
  required final VoidCallback onTap,
  required final String label,
}) extends StatelessWidget {
  static const size = 20.0;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final on = ticked != false;
    return Semantics(
      container: true,
      checked: ticked ?? false,
      mixed: ticked == null,
      label: label,
      onTap: onTap,
      child: GestureDetector(
        behavior: .opaque,
        excludeFromSemantics: true,
        onTap: onTap,
        child: SizedBox(
          width: size,
          height: 24,
          child: Center(
            child: Container(
              width: 16,
              height: 16,
              decoration: roundedBox(
                on ? ws.accent : ws.card,
                border: on ? null : ws.borderStrong,
                width: 1.5,
              ),
              child: on
                  ? Icon(
                      ticked == null ? LucideIcons.minus : LucideIcons.check,
                      size: 12,
                      color: ws.onAccent,
                    )
                  : null,
            ),
          ),
        ),
      ),
    );
  }
}
