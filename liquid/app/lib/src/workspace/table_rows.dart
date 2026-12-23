import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import 'follow.dart';
import 'table_data.dart';
import 'table_groups.dart';
import 'windowed_list.dart';
import 'workspace_state.dart';

const tableShownRows = 10;

typedef RowsSetup = ({
  BridgeTab tab,
  List<BridgeSort> sorts,
  List<BridgeFilter> filters,
  String? search,
  BridgeField? grouped,
});

class TableRows extends ChangeNotifier {
  TableRows({
    required this.state,
    required this.block,
    required this.page,
    required this.setup,
    required this.report,
    this.view,
  }) {
    _window.addListener(notifyListeners);
  }

  final WorkspaceState state;
  final String block;
  final String? page;
  final String? view;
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
  bool _several = false;
  Map<String, BridgeComputed> _totals = const {};
  int? _allRows;
  bool _incomplete = false;

  GroupLines? get lines => _lines;
  Map<String, BridgeComputed> get totals => _totals;
  int? get allRows => _allRows;
  bool get incomplete => _incomplete;

  int? get count => _window.count;

  BridgeRow? at(int index) => _window.at(index);

  BridgeCell? groupAt(int index) => _lines?.groupOf(index)?.value;

  String? keyAt(int index) => switch (_window.peek(index)) {
    final row? => _lineKey(index, row),
    null => null,
  };

  String _lineKey(int index, BridgeRow row) => _several && _lines != null
      ? '${rowKey(row)}#${groupAt(index)?.text ?? ''}'
      : rowKey(row);

  int? indexOf(String key) {
    final group = key.lastIndexOf('#');
    if (group < 0) return indexWhere((row) => rowKey(row) == key);
    final id = key.substring(0, group);
    return _window.indexOf(
          (index, row) => rowKey(row) == id && _lineKey(index, row) == key,
        ) ??
        indexWhere((row) => rowKey(row) == id);
  }

  int? indexWhere(bool Function(BridgeRow row) test) =>
      _window.indexWhere(test);

  Future<BridgeRow?> load(int index) => _window.load(index);

  Future<void> reread() => _window.reread();

  Future<void> readTotals(List<BridgeFilter> filters, String? search) async {
    final totals = setup().tab.totals;
    final answer = totals.isEmpty
        ? null
        : await state.read(
            query(
              BridgeQueryKind.rows,
              block: block,
              page: page,
              view: view,
              limit: 0,
              filters: filters,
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
        page: page,
        view: view,
        start: start,
        limit: limit,
        sorts: current.sorts,
        filters: current.filters,
        search: current.search,
      ),
    );
    if (start == 0) {
      _incomplete = answer.incomplete;
      _followed.sync(answer.follows);
      await readTotals(current.filters, current.search);
      _allRows = current.filters.isEmpty && current.search == null
          ? answer.count
          : (await state.read(
              query(
                BridgeQueryKind.rows,
                block: block,
                page: page,
                view: view,
                limit: 0,
              ),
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
      _several = grouped.several;
      final groups = (await state.read(
        query(
          BridgeQueryKind.groups,
          block: block,
          page: page,
          view: view,
          limit: 0,
          field: grouped.id,
          filters: current.filters,
          search: current.search,
          groupUnit: groupUnitOf(current.tab),
          totals: setup().tab.totals,
        ),
      )).groups;
      final tab = setup().tab;
      await readTotals(current.filters, current.search);
      lines = _lines = GroupLines(
        groups,
        (value) => folds(tab, value),
        subtotals: tab.totals.isNotEmpty,
      );
      _allRows = current.filters.isEmpty && current.search == null
          ? lines.total
          : (await state.read(
              query(
                BridgeQueryKind.rows,
                block: block,
                page: page,
                view: view,
                limit: 0,
              ),
            )).count;
    }
    final rows = <BridgeRow>[];
    final follows = <BridgeResource>[];
    for (final part in lines.within(start, limit)) {
      final answer = await state.read(
        query(
          BridgeQueryKind.rows,
          block: block,
          page: page,
          view: view,
          start: part.start,
          limit: part.count,
          sorts: current.sorts,
          filters: current.filters,
          within: groupFilter(
            grouped,
            part.group.value,
            groupUnitOf(current.tab),
          ),
          search: current.search,
        ),
      );
      _incomplete = answer.incomplete;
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
