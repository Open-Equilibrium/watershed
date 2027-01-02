import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/replica.dart';
import '../rust/api/workspace.dart';
import 'follow.dart';
import 'reread.dart';
import 'workspace_state.dart';

typedef RowOf = ({String table, String row});

class RowPages(
  final WorkspaceState _state, {
  required final void Function(BridgeRowPage place, RowOf? asked) found,
}) extends ChangeNotifier {
  this {
    _state.tables.addListener(_tablesChanged);
    _changes = follow(_workspace, const BridgeResource(kind: .table)).listen((
      change,
    ) {
      if (change.resource.block case final table?) {
        watch(table);
        tableChanges.value++;
      }
    }, onError: _state.readFailed);
  }

  final _known = <String, BridgeRowPage>{};
  final _gone = <String, String>{};
  late final StreamSubscription<BridgeChange> _changes;
  final tableChanges = ValueNotifier(0);
  final _shown = <Object, Iterable<String>>{};
  var _disposed = false;
  var _learned = 0;
  final _dirty = <String>{};
  late final _read = Reread(_reread);

  void show(Object by, Iterable<String> pages) => _shown[by] = pages;
  void hide(Object by) => _shown.remove(by);

  Listenable titles(Iterable<String> pages) => _Titles(this, pages);

  Set<String> get _needed => {
    ?_state.open.value?.page,
    ..._state.recent.value,
    for (final favorite in _state.favorites.value) favorite.open.page,
    for (final pages in _shown.values) ...pages,
  };

  LiquidWorkspace get _workspace => _state.workspace;

  BridgeRowPage? operator [](String page) => _known[page];

  bool gone(String page) => _gone.containsKey(page);

  Future<BridgeRowPage?> find(String page) async =>
      _known[page] ?? refresh(page);

  Future<BridgeRowPage?> refresh(String page) async =>
      _learn(page, await _workspace.query(query: query(.rowPage, page: page)));

  BridgeRowPage? known(String table, String row) {
    for (final place in _known.values) {
      if (place.table == table && place.row == row && place.movedTo == null) {
        return place;
      }
    }
    return null;
  }

  Future<BridgeRowPage?> of(String table, String row, {String? page}) async =>
      known(table, row) ?? await read(table, row, page: page);

  Future<BridgeRowPage?> read(String table, String row, {String? page}) async {
    final answer = await _workspace.query(
      query: query(.rowPage, block: table, row: row),
    );
    final own = answer.rowPage?.page ?? known(table, row)?.page ?? page;
    if (answer.rowPage == null && own != null) _gone[own] = table;
    return _learn(own, answer, asked: (table: table, row: row));
  }

  Future<BridgeRowPage?> ofApp(String page, String app, String href) async {
    final answer = await _workspace.query(
      query: query(.app, page: page, block: app, search: href),
    );
    return _learn(answer.rowPage?.page, answer);
  }

  BridgeRowPage? _learn(String? page, BridgeAnswer answer, {RowOf? asked}) {
    final place = answer.rowPage;
    if (_disposed || page == null) return place;
    if (place == null) {
      if (_known.remove(page) case final old?) _gone[page] = old.table;
    } else if (!_keep(place)) {
      found(place, asked);
      return place;
    }
    notifyListeners();
    if (place != null) found(place, asked);
    return place;
  }

  void learn(BridgeRowPage place) {
    if (_keep(place)) notifyListeners();
  }

  bool _keep(BridgeRowPage place) {
    if (_known[place.page] == place) return false;
    if (!_known.containsKey(place.page) && ++_learned >= 32) {
      _learned = 0;
      final needed = _needed;
      _known.removeWhere((page, _) => !needed.contains(page));
      _gone.removeWhere((page, _) => !needed.contains(page));
    }
    _known[place.page] = place;
    _gone.remove(place.page);
    return true;
  }

  void watch(String table) {
    _dirty.add(table);
    unawaited(_read());
  }

  void _tablesChanged() {
    final live = {for (final table in _state.tables.value) table.id};
    _dirty.addAll(_gone.values.where(live.contains));
    for (final known in _known.values) {
      if (!live.contains(known.table)) _dirty.add(known.table);
    }
    if (_dirty.isNotEmpty) unawaited(_read());
  }

  final _failed = <String, Reread>{};

  Future<void> _reread() async {
    if (_disposed) return;
    final tables = {..._dirty};
    _dirty.clear();
    final needed = _needed;
    _known.removeWhere(
      (page, place) => tables.contains(place.table) && !needed.contains(page),
    );
    _gone.removeWhere(
      (page, table) => tables.contains(table) && !needed.contains(page),
    );
    final pages = {
      for (final favorite in _state.favorites.value)
        if (favorite.open case OpenPage(:final rowOf?, :final page)
            when tables.contains(rowOf) && !_known.containsKey(page))
          page,
      for (final known in _known.values)
        if (tables.contains(known.table)) known.page,
      for (final entry in _gone.entries)
        if (tables.contains(entry.value)) entry.key,
    };
    for (final page in _failed.keys.toSet().difference(needed)) {
      _state.readSucceeded(_failed.remove(page));
    }
    for (final page in pages) {
      if (_disposed) return;
      try {
        await refresh(page);
        if (_failed.remove(page) case final read?) _state.readSucceeded(read);
      } on Object catch (error) {
        if (!_disposed && _needed.contains(page)) {
          final retry = _failed[page] ??= Reread(() async {
            if (_needed.contains(page)) await refresh(page);
            _failed.remove(page);
          });
          _state.readFailedFor(retry, error);
        }
      }
    }
  }

  @override
  void dispose() {
    _disposed = true;
    _state.tables.removeListener(_tablesChanged);
    unawaited(_changes.cancel());
    tableChanges.dispose();
    super.dispose();
  }
}

class _Titles(final RowPages rows, final Iterable<String> pages)
    implements Listenable {
  @override
  void addListener(VoidCallback listener) {
    rows.show(listener, pages);
    rows.addListener(listener);
  }

  @override
  void removeListener(VoidCallback listener) {
    rows.hide(listener);
    rows.removeListener(listener);
  }
}
