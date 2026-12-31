import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/cells.dart';
import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import 'cell_values.dart';
import 'follow.dart';
import 'table_data.dart';
import 'table_groups.dart';
import 'windowed_list.dart';
import 'workspace_state.dart';

const tableShownRows = 10;

const _everySubGroup = 1 << 20;

typedef RowsSetup = ({
  BridgeTab tab,
  List<BridgeSort> sorts,
  List<BridgeFilter> filters,
  String? search,
  BridgeField? grouped,
  BridgeField? split,
});

class TableRows({
  required final WorkspaceState state,
  required final String block,
  required final String? page,
  required final RowsSetup Function() setup,
  required final void Function(Object error) report,
  final String? view,
}) extends ChangeNotifier {
  this {
    _window.addListener(notifyListeners);
  }

  late final WindowedList<BridgeRow, void> _window =
      WindowedList<BridgeRow, void>(_read, report, kept: 5);

  late final FollowedSources _followed = FollowedSources(
    state,
    changed: () => unawaited(reread()),
    failed: report,
  );

  GroupLines? _lines;
  bool _several = false;
  Map<String, BridgeComputed> _totals = const {};
  int? _allRows;
  bool _incomplete = false;
  int _reads = 0;

  GroupLines? get lines => _lines;
  Map<String, BridgeComputed> get totals => _totals;
  int? get allRows => _allRows;
  bool get incomplete => _incomplete;

  int get reads => _reads;

  int? get count => _window.count;

  BridgeRow? at(int index) => _window.at(index);

  RowGroup? groupAt(int index) => switch (_lines?.groupOf(index)) {
    final place? => (group: place.group.value, sub: place.sub?.group.value),
    null => null,
  };

  String? keyAt(int index) => switch (_window.peek(index)) {
    final row? => _lineKey(index, row),
    null => null,
  };

  String _lineKey(int index, BridgeRow row) {
    final group = _several ? groupAt(index) : null;
    return group == null
        ? rowKey(row)
        : [
            rowKey(row),
            ...heldValues(group.group),
            if (group.sub case final sub?) groupKey(sub),
          ].join('#');
  }

  int? indexOf(String key) {
    final group = key.indexOf('#');
    if (group < 0) return indexWhere((row) => rowKey(row) == key);
    final id = key.substring(0, group);
    return _window.indexOf(
          (index, row) => rowKey(row) == id && _lineKey(index, row) == key,
        ) ??
        indexWhere((row) => rowKey(row) == id);
  }

  int? indexWhere(bool Function(BridgeRow row) test) =>
      _window.indexWhere(test);

  Future<int?> find(bool Function(BridgeRow row) test) => _window.find(test);

  Future<BridgeRow?> load(int index) => _window.load(index);

  Future<void> reread() => _window.reread();

  void opening(BridgeAnswer answer) {
    if (answer.rows.isNotEmpty) _window.showFirst(answer.count, answer.rows);
  }

  Future<List<BridgeResource>> readTotals(
    List<BridgeFilter> filters,
    String? search,
  ) async {
    final totals = setup().tab.totals;
    final answer = totals.isEmpty
        ? null
        : await state.read(
            query(
              .rows,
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
    return answer?.follows ?? const [];
  }

  BridgeQuery _asked(
    RowsSetup current,
    int start,
    int limit, [
    GroupPlace? place,
  ]) => query(
    .rows,
    block: block,
    page: page,
    view: view,
    start: start,
    limit: limit,
    sorts: current.sorts,
    filters: current.filters,
    within: [
      if ((current.grouped, place) case (final grouped?, final place?)) ...[
        groupFilter(grouped, place.group.value, groupUnitOf(current.tab)),
        if ((current.split, place.sub) case (final split?, final sub?))
          groupFilter(split, sub.group.value, groupUnitOf(current.tab)),
      ],
    ],
    search: current.search,
  );

  Future<List<BridgeRowId>> ids(int start, int count) async {
    final current = setup();
    final workspace = state.workspace;
    final lines = current.grouped == null ? null : _lines;
    if (lines == null) {
      return workspace.rowIds(query: _asked(current, start, count));
    }
    return [
      for (final part in lines.within(start, count))
        ...await workspace.rowIds(
          query: _asked(current, part.start, part.count, part.place),
        ),
    ];
  }

  final timed = <String>{};

  List<BridgeRow> _rememberTimes(List<BridgeRow> rows) {
    for (final row in rows) {
      for (final cell in row.cells) {
        if (cell.value.kind == .date && (cell.value.text?.length ?? 0) > 10) {
          timed.add(cell.field);
        }
      }
    }
    return rows;
  }

  Future<(int, void, List<BridgeRow>)> _read(int start, int limit) async {
    final current = setup();
    if (current.grouped case final grouped?) {
      return _grouped(grouped, start, limit, current);
    }
    _lines = null;
    final answer = await state.read(_asked(current, start, limit));
    if (start == 0) {
      _reads++;
      _incomplete = answer.incomplete;
      final totals = await readTotals(current.filters, current.search);
      _followed.sync([...answer.follows, ...totals]);
      _allRows = current.filters.isEmpty && current.search == null
          ? answer.count
          : (await state.read(
              query(.rows, block: block, page: page, view: view, limit: 0),
            )).count;
    }
    return (answer.count, null, _rememberTimes(answer.rows));
  }

  Future<(int, void, List<BridgeRow>)> _grouped(
    BridgeField grouped,
    int start,
    int limit,
    RowsSetup current,
  ) async {
    var lines = _lines;
    final follows = <BridgeResource>[];
    final split = current.split;
    if (start == 0 || lines == null) {
      _several = grouped.several || (split?.several ?? false);
      Future<BridgeAnswer> read({
        List<BridgeFieldTotal> totals = const [],
        BridgeSubGrouping? sub,
      }) => state.read(
        query(
          .groups,
          block: block,
          page: page,
          view: view,
          limit: 0,
          field: grouped.id,
          filters: current.filters,
          search: current.search,
          groupUnit: groupUnitOf(current.tab),
          totals: totals,
          sub: sub,
          emptyGroups: emptyGroupsUnder(current.search, current.tab, grouped),
        ),
      );
      final wanted = setup().tab.totals;
      final apart = split == null
          ? null
          : await read(
              sub: BridgeSubGrouping(
                field: split.id,
                folded: const [],
                hidden: const [],
                most: _everySubGroup,
              ),
            );
      final whole = apart == null || wanted.isNotEmpty
          ? await read(totals: wanted)
          : apart;
      final tab = setup().tab;
      final totals = await readTotals(current.filters, current.search);
      follows.addAll([...whole.follows, ...?apart?.follows, ...totals]);
      lines = _lines = GroupLines(
        apart == null || identical(apart, whole)
            ? whole.groups
            : withTotals(apart.groups, whole.groups),
        (value) => folds(tab.folded, value),
        subtotals: tab.totals.isNotEmpty,
        subs: apart?.subs ?? const [],
        subFolded: (value) => folds(tab.subFolded, value),
        hides: (value) => hidesGroup(tab, grouped, value),
      );
      _allRows = current.filters.isEmpty && current.search == null
          ? lines.total
          : (await state.read(
              query(.rows, block: block, page: page, view: view, limit: 0),
            )).count;
    }
    final rows = <BridgeRow>[];
    for (final part in lines.within(start, limit)) {
      final answer = await state.read(
        _asked(current, part.start, part.count, part.place),
      );
      _incomplete = answer.incomplete;
      rows.addAll(answer.rows);
      follows.addAll(answer.follows);
    }
    if (start == 0) {
      _reads++;
      _followed.sync(follows);
    }
    return (lines.rowCount, null, _rememberTimes(rows));
  }

  @override
  void dispose() {
    _followed.dispose();
    _window.dispose();
    super.dispose();
  }
}
