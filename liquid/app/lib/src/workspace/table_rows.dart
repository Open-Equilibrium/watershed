import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import 'follow.dart';
import 'table_groups.dart';
import 'windowed_list.dart';
import 'workspace_state.dart';

typedef RowsSetup = ({
  BridgeTab tab,
  BridgeSort? sort,
  BridgeFilter? filter,
  String? search,
  BridgeField? grouped,
});

class TableRows extends ChangeNotifier {
  TableRows({
    required this.state,
    required this.block,
    required this.setup,
    required this.report,
  }) {
    _window.addListener(notifyListeners);
  }

  final WorkspaceState state;
  final String block;
  final RowsSetup Function() setup;
  final void Function(Object error) report;

  late final WindowedList<BridgeRow, void> _window =
      WindowedList<BridgeRow, void>(_read, report, kept: 5);

  late final FollowedSources _followed = FollowedSources(
    state.workspace,
    changed: () => unawaited(reread()),
    failed: report,
  );

  GroupLines? _lines;
  Map<String, BridgeComputed> _totals = const {};
  int? _allRows;

  GroupLines? get lines => _lines;
  Map<String, BridgeComputed> get totals => _totals;
  int? get allRows => _allRows;

  int? get count => _window.count;

  BridgeRow? at(int index) => _window.at(index);

  int? indexWhere(bool Function(BridgeRow row) test) =>
      _window.indexWhere(test);

  Future<BridgeRow?> load(int index) => _window.load(index);

  Future<void> reread() => _window.reread();

  Future<void> readTotals(BridgeFilter? filter, String? search) async {
    final totals = setup().tab.totals;
    final answer = totals.isEmpty
        ? null
        : await state.read(
            query(
              BridgeQueryKind.rows,
              block: block,
              limit: 0,
              filter: filter,
              search: search,
              totals: totals,
            ),
          );
    _totals = {
      for (final total in answer?.totals ?? const []) total.field: total,
    };
  }

  Future<(int, void, List<BridgeRow>)> _read(int start, int limit) async {
    final current = setup();
    if (current.grouped case final grouped?) {
      return _grouped(grouped, start, limit, current);
    }
    _lines = null;
    final answer = await state.read(
      query(
        BridgeQueryKind.rows,
        block: block,
        start: start,
        limit: limit,
        sort: current.sort,
        filter: current.filter,
        search: current.search,
      ),
    );
    if (start == 0) {
      _followed.sync(answer.follows);
      await readTotals(current.filter, current.search);
      _allRows = current.filter == null && current.search == null
          ? answer.count
          : (await state.read(
              query(BridgeQueryKind.rows, block: block, limit: 0),
            )).count;
    }
    return (answer.count, null, answer.rows);
  }

  Future<(int, void, List<BridgeRow>)> _grouped(
    BridgeField grouped,
    int start,
    int limit,
    RowsSetup current,
  ) async {
    var lines = _lines;
    if (start == 0 || lines == null) {
      final groups = (await state.read(
        query(
          BridgeQueryKind.groups,
          block: block,
          limit: 0,
          field: grouped.id,
          filter: current.filter,
          search: current.search,
        ),
      )).groups;
      final tab = setup().tab;
      await readTotals(current.filter, current.search);
      lines = _lines = GroupLines(groups, (value) => folds(tab, value));
      _allRows = current.filter == null && current.search == null
          ? lines.total
          : (await state.read(
              query(BridgeQueryKind.rows, block: block, limit: 0),
            )).count;
    }
    final rows = <BridgeRow>[];
    final follows = <BridgeResource>[];
    for (final part in lines.within(start, limit)) {
      final answer = await state.read(
        query(
          BridgeQueryKind.rows,
          block: block,
          start: part.start,
          limit: part.count,
          sort: current.sort,
          filter: current.filter,
          within: groupFilter(grouped, part.group.value),
          search: current.search,
        ),
      );
      rows.addAll(answer.rows);
      follows.addAll(answer.follows);
    }
    if (start == 0) _followed.sync(follows);
    return (lines.rowCount, null, rows);
  }

  @override
  void dispose() {
    _followed.dispose();
    _window.dispose();
    super.dispose();
  }
}
