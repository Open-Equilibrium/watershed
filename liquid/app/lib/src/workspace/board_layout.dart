import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../rust/api/database.dart';
import '../rust/api/several_rows.dart';
import '../rust/api/workspace.dart';
import '../format.dart';
import '../menu.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agent_review.dart';
import 'board_card.dart';
import 'board_column.dart';
import 'card_layout.dart';
import 'cell_values.dart';
import 'lookup.dart';
import 'move_rows.dart';
import 'new_row_entry.dart';
import 'row_delete.dart';
import 'row_menu.dart' show moveToRow;
import 'row_picks.dart';
import 'row_picks_bar.dart' show deletePicked;
import 'same_content.dart';
import 'several_rows.dart';
import 'table_data.dart';
import 'table_groups.dart';
import 'table_tabs.dart';
import 'table_view_parts.dart' show touchFirst;
import 'workspace_state.dart';

part 'board_picks.dart';

const _cardsShown = 50;
const _cardsPerCell = 10;
const _lanesShown = 20;
const _columnsShown = 50;
const _moreColumnsAfter = Duration(milliseconds: 600);

class const BoardLayout({
  super.key,
  required super.data,
  required super.tab,
  required final BridgeField? group,
  required final BridgeField? subGroup,
  required final String? search,
  required super.revision,
  required final VoidCallback onAddGroup,
  required final void Function(BridgeCell group, bool hidden) onHide,
  required final ValueChanged<BridgeCell> onFold,
  required final void Function(BridgeCell group, int? rows) onLimit,
  required final void Function(BridgeField field, BridgeTotal? total) onTotal,
  required final Widget Function(BridgeField field, VoidCallback onDone)
  formula,
  required super.inputs,
  super.height,
  required final RowPicks? picks,
}) extends CardLayout {
  @override
  BridgeField? get field => group;
  @override
  Set<String> get split => {?group?.id, ?subGroup?.id};
  @override
  State<BoardLayout> createState() => _BoardLayoutState();
}

class const _Cell(
  final BridgeGroup group,
  final BridgeGroup? sub,
  final int count,
  final List<BridgeRow> rows,
) {
  RowGroup get at => (group: group.value, sub: sub?.value);

  String get key => _keyOf(at);
}

String _keyOf(RowGroup at) =>
    [groupKey(at.group), if (at.sub case final sub?) groupKey(sub)].join('/');

typedef _Lane = ({BridgeGroup? sub, List<_Cell> cells});

typedef _Shown = ({
  BridgeField? split,
  List<BridgeGroup> groups,
  List<_Lane> lanes,
  int left,
  Map<String, int>? unsearched,
});

typedef _Carried = ({BridgeRow row, RowGroup from});

class _BoardLayoutState() extends CardLayoutState<BoardLayout> {
  _Shown? _shown;
  final _more = <String, int>{};
  int _most = _lanesShown;
  int _columns = _columnsShown;
  int _reads = 0;
  _Carried? _dragged;
  String? _focused;
  String? _entering;
  final _entered = ValueNotifier<String?>(null);
  final _across = ScrollController();
  Timer? _overMore;
  final _hovered = ValueNotifier<String?>(null);
  late final _source = PickSource(rows: _shownRows, shown: _rowsShown);

  @override
  void initState() {
    super.initState();
    widget.picks?.layout = _source;
    unawaited(load());
  }

  @override
  void dispose() {
    if (widget.picks case final picks? when identical(picks.layout, _source)) {
      picks.layout = null;
    }
    _hovered.dispose();
    _overMore?.cancel();
    _entered.dispose();
    _across.dispose();
    super.dispose();
  }

  @override
  void didUpdateWidget(BoardLayout old) {
    super.didUpdateWidget(old);
    if (old.revision != widget.revision ||
        old.search != widget.search ||
        old.group?.id != widget.group?.id ||
        old.subGroup?.id != widget.subGroup?.id ||
        !sameContent(old.tab.totals, widget.tab.totals) ||
        !sameSetup(old.tab, widget.tab)) {
      unawaited(load());
    }
  }

  int get _page => widget.subGroup == null ? _cardsShown : _cardsPerCell;

  Future<BridgeAnswer> _groups(
    int limit, {
    bool all = false,
    bool totals = false,
  }) {
    final (data, tab) = (widget.data, widget.tab);
    final sub = all || totals ? null : widget.subGroup;
    return data.read(
      query(
        .groups,
        block: data.block,
        page: data.onPage,
        view: data.view,
        limit: limit,
        field: widget.group!.id,
        sorts: tab.sorts,
        filters: tab.filters,
        search: all ? null : widget.search,
        groupUnit: groupUnitOf(tab),
        totals: all || sub != null ? const [] : tab.totals,
        emptyGroups: emptyGroupsUnder(
          all ? null : widget.search,
          tab,
          widget.group!,
        ),
        sub: sub == null
            ? null
            : BridgeSubGrouping(
                field: sub.id,
                folded: tab.subFolded,
                hidden: [
                  ...tab.folded,
                  for (final group in tab.hidden)
                    if (group.field == widget.group!.id) group.value,
                ],
                most: _most,
              ),
      ),
    );
  }

  _Cell _cell(
    BridgeGroup group,
    BridgeGroup? sub,
    int count,
    List<BridgeRow> rows,
  ) {
    final key = _keyOf((group: group.value, sub: sub?.value));
    return .new(group, sub, count, rows.take(_more[key] ?? _page).toList());
  }

  _Lane _laneOf(BridgeSubGroup sub, List<BridgeGroup> groups) {
    final held = {for (final cell in sub.cells) cell.at: cell};
    return (
      sub: sub.group,
      cells: [
        for (final (at, group) in groups.indexed)
          _cell(
            group,
            sub.group,
            held[at]?.count ?? 0,
            held[at]?.rows ?? const [],
          ),
      ],
    );
  }

  @override
  Future<void> load() async {
    final group = widget.group;
    final read = ++_reads;
    if (group == null) {
      setState(() => _shown = null);
      return;
    }
    final counts =
        widget.search != null &&
        widget.tab.limits.any((limit) => limit.field == group.id);
    try {
      final answer = await _groups(_more.values.fold(_page, math.max));
      final whole = counts ? await _groups(0, all: true) : null;
      final summed = widget.subGroup != null && widget.tab.totals.isNotEmpty
          ? await _groups(0, totals: true)
          : null;
      if (!mounted || read != _reads) return;
      final groups = summed == null
          ? answer.groups
          : withTotals(answer.groups, summed.groups);
      final split = answer.subs.isEmpty ? null : widget.subGroup;
      follow([answer, ?summed]);
      setState(() {
        _shown = (
          split: split,
          groups: groups,
          lanes: [
            if (split != null)
              for (final sub in answer.subs) _laneOf(sub, groups)
            else
              (
                sub: null,
                cells: [
                  for (final group in groups)
                    _cell(group, null, group.count, group.rows),
                ],
              ),
          ],
          left: split == null ? 0 : answer.count,
          unsearched: whole == null
              ? null
              : {
                  for (final group in whole.groups)
                    groupKey(group.value): group.count,
                },
        );
        showAdded();
      });
      unawaited(widget.picks?.recheck());
    } on Object {
      return;
    }
  }

  Iterable<_Cell> get _cells =>
      _shown?.lanes.expand((lane) => lane.cells) ?? const [];

  @override
  KeyEventResult? pickKey(String card, KeyEvent event) => _pickKey(card, event);

  @override
  bool shows(String id) =>
      _cells.any((cell) => cell.rows.any((row) => rowKey(row) == id));

  bool get _repeats =>
      (widget.group?.several ?? false) || (widget.subGroup?.several ?? false);

  String _cardKey(BridgeRow row, _Cell cell) =>
      _repeats ? '${cell.key} ${rowKey(row)}' : rowKey(row);

  @override
  String? cardOf(String row) {
    for (final cell in _cells) {
      for (final shown in cell.rows) {
        if (rowKey(shown) == row) return _cardKey(shown, cell);
      }
    }
    return null;
  }

  List<Regrouping> _changes(_Carried carried, _Cell onto) => [
    for (final (field, from, value) in [
      (widget.group, carried.from.group, onto.at.group),
      (widget.subGroup, carried.from.sub, onto.at.sub),
    ])
      if (field != null && from != null && value != null)
        if (!sameGroup(from, value))
          widget.data.intoGroup(carried.row, field, from, value),
  ];

  String? _refusal(_Carried carried, _Cell onto) =>
      widget.data.refusalOf(carried.row, _changes(carried, onto));

  bool _enters(_Carried carried, _Cell onto) =>
      !sameGroup(carried.from.group, onto.group.value) &&
      !(widget.group!.several &&
          standsIn(
            widget.data.groupIn(carried.row, widget.group!),
            onto.group.value,
          ));

  bool _offered(_Carried carried, _Cell onto) {
    final taken = _refusal(carried, onto) == null;
    if (taken && _enters(carried, onto)) {
      _entered.value = groupKey(onto.group.value);
    }
    return taken;
  }

  void _dropped(_Carried carried, _Cell onto, BridgeRow? before) {
    _entered.value = null;
    if (_carriesPicked(carried.row)) {
      return _droppedPicked(carried, onto, before);
    }
    final row = carried.row;
    final changes = _changes(carried, onto);
    if (widget.data.refusalOf(row, changes) != null) return;
    final key = rowKey(row);
    final placed =
        widget.tab.sorts.isEmpty && before != null && rowKey(before) != key;
    if (!placed || joined == null && changes.isNotEmpty) {
      widget.data.regroup(row, changes).ignore();
      return;
    }
    final rows = [
      for (final shown in onto.rows)
        if (rowKey(shown) != key) shown,
    ];
    final at = rows.indexWhere((shown) => rowKey(shown) == rowKey(before));
    widget.data
        .move(
          row,
          after: at <= 0 ? null : .value(rows[at - 1]),
          changes: changes,
        )
        .ignore();
  }

  Map<String, BridgeCell> _valuesOf(_Cell cell) => {
    widget.group!.id: cell.at.group,
    if ((widget.subGroup, cell.at.sub) case (final field?, final value?))
      field.id: value,
  };

  void _add(_Cell cell) {
    if (joined != null) {
      setState(() => _entering = cell.key);
      return;
    }
    unawaited(
      addRow(cell.key, {
        for (final MapEntry(:key, :value) in _valuesOf(cell).entries)
          key: value.kind == .empty || value.kind == .checkbox && !value.checked
              ? null
              : value,
      }),
    );
  }

  List<String> _elsewhere(BridgeRow row, _Cell cell) {
    final field = widget.group!;
    if (!field.several) return const [];
    final held = widget.data.groupIn(row, field);
    final here = heldValues(cell.group.value);
    final ids = heldValues(held).where((id) => !here.contains(id)).toSet();
    return [
      if (field.kind == .link)
        for (final id in ids) titled(heldName(field, held, id))
      else
        for (final option in field.options)
          if (ids.contains(option.id)) titled(option.name),
    ];
  }

  Widget _card(BridgeRow row, _Cell cell, {required bool last}) {
    final data = widget.data;
    final card = _cardKey(row, cell);
    String place(BridgeField field, BridgeGroup group) => groupName(
      field,
      group.value,
      days: data.dayFormat,
      numbers: data.numbers,
      unit: groupUnitOf(widget.tab),
    );
    final carried = (row: row, from: cell.at);
    final elsewhere = _elsewhere(row, cell);
    final many = _carriesPicked(row);
    Widget face({bool lifted = false}) => BoardCard(
      data: data,
      row: row,
      fields: cardFields,
      table: switch (joined) {
        final joined? when joined.namesTables => joined.nameOf(row.table),
        _ => null,
      },
      lifted: lifted,
      corner: lifted ? null : _corner(row, cell, card),
    );
    Widget shown = TapButton(
      key: const Key('board card'),
      focusable: false,
      onTap: () => _tapTicks ? _tick(row, cell, card) : showRow(card),
      onSecondaryTapUp: (details) =>
          unawaited(_cardMenu(row, cell, card, details.globalPosition)),
      child: focusable(
        row,
        reviewedCard(context, row.table ?? data.block, row.id, face()),
        card: card,
        place: [
          place(widget.group!, cell.group),
          if (cell.sub case final sub?) place(widget.subGroup!, sub),
        ].join(', '),
        note: elsewhere.isEmpty ? null : 'Also in ${elsewhere.join(', ')}',
        echoed: _focused == rowKey(row),
        picked: _pickedNow(row),
        onFocus: elsewhere.isEmpty
            ? null
            : (focused) => setState(() {
                if (focused) {
                  _focused = rowKey(row);
                } else if (_focused == rowKey(row)) {
                  _focused = null;
                }
              }),
      ),
    );
    if (widget.picks != null) shown = _pickable(row, cell, card, shown);
    if (openRow == card) {
      shown = withPopover(row, shown, key: ValueKey('open $card'));
    }
    return Padding(
      key: ValueKey(card),
      padding: .only(bottom: last ? 0 : WsMetrics.space2),
      child: _target(
        cell,
        before: row,
        (over) => Column(
          mainAxisSize: .min,
          children: [
            if (over)
              Container(
                height: 2,
                margin: const .only(bottom: WsMetrics.space1),
                color: context.ws.accent,
              ),
            Draggable<_Carried>(
              data: carried,
              onDragStarted: _refuses || many
                  ? () => setState(() => _dragged = carried)
                  : null,
              onDragEnd: _refuses || many
                  ? (_) => setState(() => _dragged = null)
                  : null,
              feedback: Material(
                color: Colors.transparent,
                child: many ? _stacked(face(lifted: true)) : face(lifted: true),
              ),
              childWhenDragging: Opacity(opacity: 0.4, child: face()),
              child: _leaves(row) ? Opacity(opacity: 0.4, child: shown) : shown,
            ),
          ],
        ),
      ),
    );
  }

  bool get _refuses => joined != null || _repeats;

  Widget _stepping(String? refused, Widget child) => _refuses
      ? Opacity(opacity: refused == null ? 1 : 0.45, child: child)
      : child;

  Map<String, List<BridgeCell>> _filled = const {};

  Widget _new(_Cell cell) {
    if (joined case final joined?) {
      final offered = joined.offered(widget.tab.filters, {
        ..._filled,
        for (final MapEntry(:key, :value) in _valuesOf(cell).entries)
          key: [value],
      });
      if (_entering == cell.key && offered.isNotEmpty) {
        return NewRowEntry(
          data: joined,
          offered: offered,
          filters: widget.tab.filters,
          onClose: () => setState(() => _entering = null),
        );
      }
      return _newButton(
        offered.isEmpty ? null : () => _add(cell),
        NewRowButton(data: joined, offered: offered.keys),
      );
    }
    final ws = context.ws;
    return withNewCard(
      cell.key,
      _newButton(
        () => _add(cell),
        Row(
          children: [
            Icon(LucideIcons.plus, size: 14, color: ws.textFaint),
            const SizedBox(width: WsMetrics.space2),
            Text('New', style: compactStyle(ws.textFaint)),
          ],
        ),
      ),
    );
  }

  Widget _newButton(VoidCallback? onTap, Widget label) => InkButton(
    borderRadius: .circular(WsMetrics.radius),
    onTap: onTap,
    child: SizedBox(height: 28, child: label),
  );

  Widget _moreCards(_Cell cell) => TextButton(
    onPressed: () {
      _more[cell.key] = (_more[cell.key] ?? _page) + _page;
      unawaited(load());
    },
    child: Text(
      '${widget.data.numbers.format(cell.count - cell.rows.length)} more',
    ),
  );

  Widget _refused(String refused) => Padding(
    padding: const .symmetric(vertical: WsMetrics.space1),
    child: Text(refused, style: smallStyle(context.ws.textMuted)),
  );

  String? _refusedNow(_Cell cell) => switch (_dragged) {
    final dragged? => _refusal(dragged, cell),
    null => null,
  };

  List<Widget> _cards(_Cell cell, String? refused, {bool lane = false}) => [
    for (final row in cell.rows)
      _stepping(
        refused,
        _card(row, cell, last: lane && identical(row, cell.rows.last)),
      ),
    if (cell.count > cell.rows.length) _moreCards(cell),
  ];

  Widget _head(BridgeGroup group) {
    final field = widget.group!;
    return ColumnHead(
      key: ValueKey('head ${groupKey(group.value)}'),
      data: widget.data,
      field: field,
      unit: groupUnitOf(widget.tab),
      group: group,
      counted: switch (_shown?.unsearched) {
        final counts? => counts[groupKey(group.value)] ?? 0,
        null => group.count,
      },
      limit: limitOf(widget.tab, field.id, group.value),
      entered: _entered,
      onHide: () => widget.onHide(group.value, true),
      onLimit: (rows) => widget.onLimit(group.value, rows),
      totals: widget.tab.totals,
      onTotal: widget.onTotal,
      formula: widget.formula,
    );
  }

  Widget _target(
    _Cell cell,
    Widget Function(bool over) shown, {
    BridgeRow? before,
  }) => DragTarget<_Carried>(
    onWillAcceptWithDetails: (offered) => _offered(offered.data, cell),
    onLeave: (_) => _entered.value = null,
    onAcceptWithDetails: (dropped) => _dropped(dropped.data, cell, before),
    builder: (context, offered, _) => shown(offered.isNotEmpty),
  );

  Widget _unseen(
    BridgeGroup group,
    Widget Function(bool over, String? refused) shown,
  ) {
    final cell = _Cell(group, null, group.count, const []);
    return _stepping(
      _refusedNow(cell),
      DragTarget<_Carried>(
        onWillAcceptWithDetails: (offered) =>
            _refusal(offered.data, cell) == null,
        onAcceptWithDetails: (dropped) => _carriesPicked(dropped.data.row)
            ? _droppedPicked(dropped.data, cell, null)
            : widget.data
                  .regroupUnseen(
                    dropped.data.row,
                    _changes(dropped.data, cell),
                    _named(widget.group!, group.value),
                  )
                  .ignore(),
        builder: (context, offered, refused) =>
            shown(offered.isNotEmpty, switch (refused.firstOrNull) {
              final _Carried carried => _refusal(carried, cell),
              _ => null,
            }),
      ),
    );
  }

  void _showMore() => setState(() => _columns += _columnsShown);

  Widget _moreColumns(int more) => DragTarget<_Carried>(
    onWillAcceptWithDetails: (_) {
      _overMore?.cancel();
      _overMore = Timer(_moreColumnsAfter, _showMore);
      return false;
    },
    onLeave: (_) => _overMore?.cancel(),
    builder: (context, _, _) => TextButton(
      key: const Key('more columns'),
      onPressed: _showMore,
      child: Text('${widget.data.numbers.format(more)} more columns'),
    ),
  );

  Widget _column(_Cell cell) {
    final ws = context.ws;
    final height = widget.height;
    final refused = _refusedNow(cell);
    final content = Column(
      crossAxisAlignment: .start,
      mainAxisSize: .min,
      children: [
        _stepping(
          refused,
          KeyedSubtree(
            key: const Key('column header'),
            child: _head(cell.group),
          ),
        ),
        const SizedBox(height: WsMetrics.space1),
        ..._cards(cell, refused),
        refused == null ? _new(cell) : _refused(refused),
      ],
    );
    return _target(
      cell,
      (over) => Container(
        key: const Key('board column'),
        width: boardColumnWidth,
        height: height,
        margin: const .only(right: WsMetrics.space2),
        padding: const .all(WsMetrics.space2),
        decoration: roundedBox(over ? ws.accentSubtle : ws.subtle),
        child: height == null ? content : SingleChildScrollView(child: content),
      ),
    );
  }

  Widget _laneCell(_Cell cell) {
    final refused = _refusedNow(cell);
    return _LaneCell(
      shows:
          cell.rows.isEmpty ||
          touchFirst ||
          refused != null ||
          _entering == cell.key,
      foot: refused == null ? _new(cell) : _refused(refused),
      children: _cards(cell, refused, lane: true),
    );
  }

  Widget _stuck(Widget child) => ListenableBuilder(
    listenable: _across,
    builder: (context, child) => Padding(
      padding: .only(left: _across.hasClients ? _across.offset : 0),
      child: child,
    ),
    child: child,
  );

  Widget _laneHead(BridgeField field, BridgeGroup sub) {
    final ws = context.ws;
    final shut = folds(widget.tab.subFolded, sub.value);
    return InkButton(
      key: const Key('lane header'),
      expanded: !shut,
      borderRadius: .circular(WsMetrics.radius),
      onTap: () => widget.onFold(sub.value),
      child: SizedBox(
        height: 32,
        child: Row(
          mainAxisSize: .min,
          children: [
            Icon(
              shut ? LucideIcons.chevronRight : LucideIcons.chevronDown,
              size: 14,
              color: ws.textFaint,
            ),
            const SizedBox(width: WsMetrics.space3),
            Flexible(
              child: GroupLabel(
                field: field,
                value: sub.value,
                days: widget.data.dayFormat,
                numbers: widget.data.numbers,
                unit: groupUnitOf(widget.tab),
                weight: WsMetrics.fwMedium,
              ),
            ),
            const SizedBox(width: WsMetrics.space3),
            Text(
              widget.data.numbers.format(sub.count),
              style: compactStyle(ws.textFaint),
            ),
          ],
        ),
      ),
    );
  }

  Widget _lane(BridgeField split, _Lane lane, Set<String> drawn) {
    final ws = context.ws;
    final cells = _cellsOf(lane, drawn);
    return Column(
      key: const Key('board lane'),
      crossAxisAlignment: .start,
      mainAxisSize: .min,
      children: [
        _stuck(_laneHead(split, lane.sub!)),
        if (!folds(widget.tab.subFolded, lane.sub!.value))
          Stack(
            children: [
              Positioned.fill(
                child: Row(
                  crossAxisAlignment: .stretch,
                  children: [
                    for (final cell in cells)
                      _target(
                        cell,
                        (over) => Container(
                          key: const Key('board cell'),
                          width: boardColumnWidth,
                          margin: const .only(right: WsMetrics.space2),
                          decoration: roundedBox(
                            over ? ws.accentSubtle : ws.subtle,
                          ),
                        ),
                      ),
                  ],
                ),
              ),
              Row(
                crossAxisAlignment: .start,
                children: [for (final cell in cells) _laneCell(cell)],
              ),
            ],
          ),
      ],
    );
  }

  List<_Cell> _cellsOf(_Lane lane, Set<String> drawn) => [
    for (final cell in lane.cells)
      if (drawn.contains(groupKey(cell.group.value))) cell,
  ];

  bool _hides(BridgeGroup group) =>
      hidesGroup(widget.tab, widget.group!, group.value);

  ({Set<String> keys, int more}) _drawn(List<BridgeGroup> groups) {
    final keys = <String>{};
    var (at, hits, more) = (0, 0, 0);
    for (final group in groups) {
      if (_hides(group)) continue;
      final hit = widget.search == null || group.count > 0;
      if (at < _columns || hit && hits < _columns) {
        keys.add(groupKey(group.value));
      } else if (hit) {
        more++;
      }
      at++;
      if (hit) hits++;
    }
    return (keys: keys, more: more);
  }

  Widget _lanes(BridgeField split, _Shown shown, Set<String> drawn) {
    final ws = context.ws;
    final groups = [
      for (final group in shown.groups)
        if (drawn.contains(groupKey(group.value))) group,
    ];
    final lanes = Column(
      crossAxisAlignment: .start,
      mainAxisSize: .min,
      children: [
        for (final lane in shown.lanes)
          KeyedSubtree(
            key: ValueKey(groupKey(lane.sub!.value)),
            child: _lane(split, lane, drawn),
          ),
        if (shown.left > 0)
          _stuck(
            TextButton(
              onPressed: () {
                _most += _lanesShown;
                unawaited(load());
              },
              child: Text('${widget.data.numbers.format(shown.left)} more'),
            ),
          ),
      ],
    );
    return SizedBox(
      width: math.max(1, groups.length) * (boardColumnWidth + WsMetrics.space2),
      height: widget.height,
      child: Column(
        crossAxisAlignment: .start,
        mainAxisSize: .min,
        children: [
          Row(
            crossAxisAlignment: .start,
            children: [
              for (final group in groups)
                Padding(
                  key: ValueKey(groupKey(group.value)),
                  padding: const .only(right: WsMetrics.space2),
                  child: Container(
                    key: const Key('column header'),
                    width: boardColumnWidth,
                    padding: const .symmetric(
                      horizontal: WsMetrics.space3,
                      vertical: 3,
                    ),
                    decoration: roundedBox(ws.subtle),
                    child: _head(group),
                  ),
                ),
            ],
          ),
          if (widget.height == null)
            lanes
          else
            Expanded(child: SingleChildScrollView(child: lanes)),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    if (joined != null) {
      _filled = widget.data.views.state.newRowValues(widget.tab.filters);
    }
    if (widget.group == null) {
      return missingField(
        'A Board groups its rows by a Select field.',
        joined == null
            ? 'Add a select field'
            : 'Add a select field to all Tables',
        widget.onAddGroup,
      );
    }
    final shown = _shown;
    if (shown == null) return const SizedBox(height: 120);
    final hidden = shown.groups.where(_hides).toList();
    final (keys: drawn, :more) = _drawn(shown.groups);
    final stretch = widget.height == null && shown.split == null;
    final columns = Row(
      crossAxisAlignment: stretch ? .stretch : .start,
      children: [
        if (shown.split case final split?)
          _lanes(split, shown, drawn)
        else
          for (final cell in _cellsOf(shown.lanes.single, drawn)) _column(cell),
        if (more > 0) _moreColumns(more),
        if (hidden.isNotEmpty)
          HiddenColumns(
            data: widget.data,
            field: widget.group!,
            unit: groupUnitOf(widget.tab),
            groups: hidden,
            onShow: (group) => widget.onHide(group, false),
            target: _unseen,
          ),
      ],
    );
    final board = SingleChildScrollView(
      key: const Key('board columns'),
      controller: _across,
      scrollDirection: .horizontal,
      child: stretch ? IntrinsicHeight(child: columns) : columns,
    );
    if (!widget.group!.several) return board;
    return Column(
      crossAxisAlignment: .start,
      mainAxisSize: .min,
      children: [
        Padding(
          padding: const .only(bottom: WsMetrics.space2),
          child: Text(
            spreadText(widget.data.numbers, shown.groups),
            key: const Key('board rows'),
            style: compactStyle(context.ws.textFaint),
          ),
        ),
        board,
      ],
    );
  }
}

class const _LaneCell({
  required final bool shows,
  required final Widget foot,
  required final List<Widget> children,
}) extends StatefulWidget {
  @override
  State<_LaneCell> createState() => _LaneCellState();
}

class _LaneCellState() extends State<_LaneCell> {
  bool _hovered = false;
  bool _focused = false;

  @override
  Widget build(BuildContext context) => ActionRegion(
    opaque: false,
    onHover: (over) => setState(() => _hovered = over),
    child: Container(
      width: boardColumnWidth,
      margin: const .only(right: WsMetrics.space2),
      padding: const .all(WsMetrics.space2),
      child: Column(
        crossAxisAlignment: .start,
        mainAxisSize: .min,
        children: [
          ...widget.children,
          Focus(
            canRequestFocus: false,
            skipTraversal: true,
            onFocusChange: (focused) => setState(() => _focused = focused),
            child: Revealed(
              shown: widget.shows || _hovered || _focused,
              child: widget.foot,
            ),
          ),
        ],
      ),
    ),
  );
}
