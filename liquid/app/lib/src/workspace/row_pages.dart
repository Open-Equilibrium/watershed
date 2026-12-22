import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/replica.dart';
import '../rust/api/workspace.dart';
import 'follow.dart';
import 'workspace_state.dart';

typedef RowOf = ({String table, String row});

class RowPages extends ChangeNotifier {
  RowPages(this._state, {required this.found}) {
    _state.tables.addListener(_tablesChanged);
  }

  final WorkspaceState _state;
  final ValueChanged<BridgeRowPage> found;
  final _known = <String, BridgeRowPage>{};
  final _gone = <String>{};
  final _followed = <String, StreamSubscription<BridgeChange>>{};
  var _disposed = false;

  LiquidWorkspace get _workspace => _state.workspace;

  BridgeRowPage? operator [](String page) => _known[page];

  bool gone(String page) => _gone.contains(page);

  Future<BridgeRowPage?> find(String page) async =>
      _known[page] ??
      _learn(
        page,
        await _workspace.query(
          query: query(BridgeQueryKind.rowPage, page: page),
        ),
      );

  BridgeRowPage? known(String table, String row) {
    for (final place in _known.values) {
      if (place.table == table && place.row == row) return place;
    }
    return null;
  }

  Future<BridgeRowPage?> of(String table, String row) async =>
      known(table, row) ?? await read(table, row);

  Future<BridgeRowPage?> read(String table, String row) async {
    final answer = await _workspace.query(
      query: query(BridgeQueryKind.rowPage, block: table, row: row),
    );
    return _learn(answer.rowPage?.page, answer);
  }

  BridgeRowPage? _learn(String? page, BridgeAnswer answer) {
    final place = answer.rowPage;
    if (_disposed || page == null) return place;
    if (place == null) {
      if (_known.remove(page) != null) _gone.add(page);
    } else {
      if (_known[page] == place) return place;
      _known[page] = place;
      _gone.remove(page);
      _followed[place.table] ??=
          follow(
                _workspace,
                BridgeResource(
                  kind: BridgeResourceKind.table,
                  block: place.table,
                ),
              )
              .skip(1)
              .listen(
                (_) => unawaited(_reread(place.table)),
                onError: _state.readFailed,
              );
    }
    notifyListeners();
    if (place != null) found(place);
    return place;
  }

  void learn(BridgeRowPage place) {
    _known[place.page] = place;
    _gone.remove(place.page);
  }

  void _tablesChanged() {
    final live = {for (final table in _state.tables.value) table.id};
    for (final table in {for (final known in _known.values) known.table}) {
      if (!live.contains(table)) unawaited(_reread(table));
    }
  }

  Future<void> _reread(String table) async {
    final pages = [
      for (final known in _known.values)
        if (known.table == table) known.page,
    ];
    try {
      for (final page in pages) {
        final answer = await _workspace.query(
          query: query(BridgeQueryKind.rowPage, page: page),
        );
        if (_disposed) return;
        _learn(page, answer);
      }
    } on Object catch (error) {
      if (!_disposed) _state.readFailed(error);
    }
  }

  @override
  void dispose() {
    _disposed = true;
    _state.tables.removeListener(_tablesChanged);
    for (final followed in _followed.values) {
      unawaited(followed.cancel());
    }
    super.dispose();
  }
}
