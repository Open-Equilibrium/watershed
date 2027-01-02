import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/cells.dart';
import '../rust/api/database.dart';
import '../rust/api/replica.dart';
import '../rust/api/workspace.dart';
import 'cell_values.dart';
import 'follow.dart';
import 'table_data.dart';
import 'table_groups.dart';
import 'windowed_list.dart';
import 'workspace_state.dart';

class const TableChanged() implements Exception {
  @override
  String toString() => 'The Table changed. Try again when editing stops.';
}

Future<T> retryTableRead<T>(Future<T> Function() read) async {
  for (var attempt = 1; ; attempt++) {
    try {
      return await read();
    } on TableChanged {
      if (attempt == 3) rethrow;
    }
  }
}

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

typedef RowSpan = ({List<BridgeRowId> ids, List<BridgeQuery> queries});

String _lineKey(String id, GroupPlace? place) => place == null
    ? id
    : [
        id,
        ...heldValues(place.group.value),
        if (place.sub case final sub?) groupKey(sub.group.value),
      ].join('#');

class RowPicture(
  final int count,
  final int order,
  final GroupLines? repeated,
  final Map<int, BridgeRowId> loaded,
  final Map<int, BridgeRowId> known,
  final List<BridgeQuery> Function(int, int) ask,
  final Future<void> ready,
  final LiquidWorkspace workspace,
) {
  String lineKey(int index, String id) =>
      _lineKey(id, repeated?.groupOf(index));

  int? indexOf(BridgeRowId id) {
    for (final entry in loaded.entries) {
      if (entry.value == id) return entry.key;
    }
    return null;
  }

  BridgeRowId? seen(int index) => loaded[index] ?? known[index];

  void check(int start, List<BridgeRowId> ids) {
    for (final (offset, id) in ids.indexed) {
      if (seen(start + offset) case final shown? when shown != id) {
        throw changedRows();
      }
    }
  }

  Future<RowSpan> span(int start, int length) async {
    final size = length.clamp(0, (count - start).clamp(0, count));
    final shown = [for (var i = 0; i < size; i++) loaded[start + i]];
    if (!shown.contains(null)) {
      return (ids: shown.cast<BridgeRowId>(), queries: const <BridgeQuery>[]);
    }
    await ready;
    final queries = ask(start, size);
    final ids = await workspace.rowIds(queries: queries);
    if (ids.length != size) throw changedRows();
    check(start, ids);
    return (ids: ids, queries: queries);
  }
}

typedef _Shown = (int, RowsSetup, GroupLines?);

class TableRows({
  required final WorkspaceState state,
  required final String block,
  required final String? page,
  required final RowsSetup Function() setup,
  required final void Function(Object error) report,
  final String? view,
  final List<String> tables = const [],
}) extends ChangeNotifier {
  this {
    _window.addListener(() {
      _displayed = null;
      notifyListeners();
    });
  }

  late final _window = WindowedList<BridgeRow, _Shown>(_read, report, kept: 5);

  late final FollowedSources _followed = FollowedSources(
    state,
    changed: () => unawaited(reread()),
    failed: report,
  );

  GroupLines? _lines;
  GroupLines? get _repeated {
    final setup = _window.head?.$2;
    return (setup?.grouped?.several ?? false) ||
            (setup?.split?.several ?? false)
        ? _window.head?.$3
        : null;
  }

  Map<String, BridgeComputed> _totals = const {};
  int? _allRows;
  bool _incomplete = false;
  int _reads = 0;

  GroupLines? get lines => _lines;
  Map<String, BridgeComputed> get totals => _totals;
  int? get allRows => _allRows;
  bool get incomplete => _incomplete;

  int get reads => _reads;
  int get generation => _window.generation;

  int? get count => _window.count;

  BridgeRow? at(int index) => _window.at(index);

  String? get shownTab => _window.head?.$2.tab.id;

  int get order => _window.head?.$1 ?? 0;
  int? _remembered;
  Map<int, BridgeRowId> _known = const {};

  Map<int, BridgeRowId>? _displayed;
  Map<int, BridgeRowId> get _loaded => _displayed ??= _window.snapshot(
    (row) => BridgeRowId(table: row.table, row: row.id),
  );

  void rememberAnchor() {
    _remembered = order;
    _known = _loaded;
  }

  void remember(RowPicture picture, int start, List<BridgeRowId> ids) {
    if (order != picture.order) return;
    _remembered = order;
    _known = {for (final (offset, id) in ids.indexed) start + offset: id};
  }

  RowPicture picture(Future<void> read) {
    final (order, current, lines) = _window.head ?? (0, setup(), _lines);
    return RowPicture(
      count ?? 0,
      order,
      _repeated,
      _loaded,
      _remembered == order ? _known : const {},
      (start, size) => _queries(current, lines, start, size),
      Future.wait([read, ?_window.refreshing]),
      state.workspace,
    );
  }

  bool mayHavePages(int start, int end) {
    for (var row = start; row <= end; row++) {
      if (_window.peek(row)?.page ?? true) return true;
    }
    return false;
  }

  RowGroup? groupAt(int index) => switch (_lines?.groupOf(index)) {
    final place? => (group: place.group.value, sub: place.sub?.group.value),
    null => null,
  };

  String? keyAt(int index) => switch (_window.peek(index)) {
    final row? => _lineKey(rowKey(row), _repeated?.groupOf(index)),
    null => null,
  };

  int? indexOf(String key) {
    final group = key.indexOf('#');
    if (group < 0) return indexWhere((row) => rowKey(row) == key);
    final id = key.substring(0, group);
    return _window.indexOf(
          (index, row) =>
              rowKey(row) == id &&
              _lineKey(id, _repeated?.groupOf(index)) == key,
        ) ??
        indexWhere((row) => rowKey(row) == id);
  }

  int? indexWhere(bool Function(BridgeRow row) test) =>
      _window.indexWhere(test);

  Future<int?> find(bool Function(BridgeRow row) test) => _window.find(test);

  Future<BridgeRow?> load(int index) => _window.load(index);

  Future<List<BridgeChange>> _revision() => Future.wait([
    for (final id in tables.isEmpty ? [block] : tables)
      follow(state.workspace, BridgeResource(kind: .table, block: id)).first,
    if (view != null)
      follow(state.workspace, BridgeResource(kind: .views, page: page)).first,
  ]);

  Future<void> _check(List<BridgeChange> before) async {
    if (!listEquals(before, await _revision())) throw const TableChanged();
  }

  Stream<BridgeRow> all() async* {
    final before = await _revision();
    var start = 0;
    while (true) {
      final (count, _, rows) = await _read(start, window);
      yield* Stream.fromIterable(rows);
      start += rows.length;
      await _check(before);
      if (start >= count) return;
      if (rows.isEmpty) throw const TableChanged();
    }
  }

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

  List<BridgeQuery> _queries(
    RowsSetup current,
    GroupLines? lines,
    int start,
    int count,
  ) => [
    if (lines == null)
      _asked(current, start, count)
    else
      for (final part in lines.within(start, count))
        _asked(current, part.start, part.count, part.place),
  ];

  Future<List<BridgeRowId>> ids(int start, int count) =>
      state.workspace.rowIds(queries: _queries(setup(), _lines, start, count));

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

  Future<(int, _Shown, List<BridgeRow>)> _read(int start, int limit) async {
    final order = _window.generation;
    final current = setup();
    if (current.grouped case final grouped?) {
      final (count, rows) = await _grouped(grouped, start, limit, current);
      return (count, (order, current, _lines), rows);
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
    return (answer.count, (order, current, null), _rememberTimes(answer.rows));
  }

  Future<(int, List<BridgeRow>)> _grouped(
    BridgeField grouped,
    int start,
    int limit,
    RowsSetup current,
  ) async {
    var lines = _lines;
    final follows = <BridgeResource>[];
    final split = current.split;
    if (start == 0 || lines == null) {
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
        entries: tab.layout == .list,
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
      if (answer.rows.length != part.count) throw const TableChanged();
      _incomplete = answer.incomplete;
      rows.addAll(answer.rows);
      follows.addAll(answer.follows);
    }
    if (start == 0) {
      _reads++;
      _followed.sync(follows);
    }
    return (lines.rowCount, _rememberTimes(rows));
  }

  @override
  void dispose() {
    _followed.dispose();
    _window.dispose();
    super.dispose();
  }
}
