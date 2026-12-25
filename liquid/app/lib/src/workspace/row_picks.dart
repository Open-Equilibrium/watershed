import 'dart:async';

import 'package:flutter/material.dart';

import '../format.dart' show grouped;
import '../theme/icons.dart';
import '../theme/theme.dart';
import 'reread.dart';

typedef PickedRow = ({String table, String row});

const mostPicked = 1000;

class RowPicks({required final Future<List<PickedRow>> Function() listed})
    extends ChangeNotifier {
  Future<List<PickedRow>> Function()? shown;

  var _rows = <PickedRow>{};
  var _before = const <PickedRow>{};
  int? _wanted;
  Object? anchor;
  Object? reach;
  var _disposed = false;

  late final recheck = Reread(_recheck);

  bool get active => _rows.isNotEmpty;
  int get count => _rows.length;
  Set<PickedRow> get rows => _rows;

  bool holds(PickedRow row) => _rows.contains(row);

  String get text => switch (_wanted) {
    final wanted? => '${grouped(count)} of ${grouped(wanted)} selected',
    null => '${grouped(count)} selected',
  };

  void _set(Iterable<PickedRow> rows) {
    if (_disposed) return;
    final wanted = rows.toSet();
    _wanted = wanted.length > mostPicked ? wanted.length : null;
    _rows = _wanted == null ? wanted : wanted.take(mostPicked).toSet();
    if (_rows.isEmpty) {
      anchor = reach = null;
      _before = const {};
    }
    notifyListeners();
  }

  void toggle(PickedRow row, Object line) {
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
    final rows = await _shownNow();
    if (_disposed) return;
    anchor = reach = null;
    _before = rows.take(mostPicked).toSet();
    _set(rows);
  }

  void clear() {
    if (active) _set(const []);
  }

  Future<List<PickedRow>> _shownNow() async =>
      {...await (shown ?? listed)()}.toList();

  Future<List<PickedRow>> inOrder() async => [
    for (final row in await _shownNow())
      if (_rows.contains(row)) row,
  ];

  Future<void> _recheck() async {
    if (!active) return;
    final Set<PickedRow> shown;
    try {
      shown = {...await _shownNow()};
    } on Object {
      return;
    }
    if (_disposed || shown.containsAll(_rows)) return;
    _before = _before.intersection(shown);
    _set(_rows.intersection(shown));
  }

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }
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
