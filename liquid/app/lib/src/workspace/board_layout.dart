import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../rust/api/database.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agent_cell.dart';
import 'agent_review.dart';
import 'cell_values.dart';
import 'card_layout.dart';
import 'comments.dart' show CommentCount;
import 'joined_data.dart';
import 'lookup.dart';
import 'moved_rows.dart' show movedLinks;
import 'new_row_entry.dart';
import 'row_page_mark.dart';
import 'table_data.dart';
import 'table_cells.dart';
import 'table_groups.dart';
import 'table_tabs.dart';
import 'workspace_state.dart';

const _columnWidth = 224.0;
const _cardsShown = 50;

class const BoardLayout({
  super.key,
  required super.data,
  required super.tab,
  required final BridgeField? group,
  required final String? search,
  required super.revision,
  required final VoidCallback onAddGroup,
  required super.inputs,
  super.height,
}) extends CardLayout {
  @override
  BridgeField? get field => group;
  @override
  State<BoardLayout> createState() => _BoardLayoutState();
}

typedef _Column = ({BridgeGroup group, List<BridgeRow> rows});

typedef _Carried = ({BridgeRow row, BridgeCell from});

Widget _scrolled(double? height, Widget child) =>
    height == null ? child : SingleChildScrollView(child: child);

class _BoardLayoutState() extends CardLayoutState<BoardLayout> {
  List<_Column>? _columns;
  final _limits = <String, int>{};
  int _reads = 0;
  _Carried? _dragged;
  String? _focused;
  String? _entering;

  @override
  void initState() {
    super.initState();
    unawaited(load());
  }

  @override
  void didUpdateWidget(BoardLayout old) {
    super.didUpdateWidget(old);
    if (old.revision != widget.revision ||
        old.search != widget.search ||
        old.group?.id != widget.group?.id ||
        !sameSetup(old.tab, widget.tab)) {
      unawaited(load());
    }
  }

  String _key(BridgeCell value) =>
      '${value.kind.name} ${value.text} ${value.checked}';

  @override
  Future<void> load() async {
    final group = widget.group;
    final read = ++_reads;
    if (group == null) {
      setState(() => _columns = const []);
      return;
    }
    final data = widget.data;
    final tab = widget.tab;
    try {
      final answer = await data.read(
        query(
          .groups,
          block: data.block,
          page: data.onPage,
          view: data.view,
          limit: _limits.values.fold(_cardsShown, math.max),
          field: group.id,
          sorts: tab.sorts,
          filters: tab.filters,
          search: widget.search,
          groupUnit: groupUnitOf(tab),
        ),
      );
      final columns = [
        for (final shown in answer.groups)
          (
            group: shown,
            rows: shown.rows
                .take(_limits[_key(shown.value)] ?? _cardsShown)
                .toList(),
          ),
      ];
      if (mounted && read == _reads) {
        follow([answer]);
        setState(() {
          _columns = columns;
          showAdded();
        });
      }
    } on Object {
      return;
    }
  }

  @override
  bool shows(String id) =>
      _columns?.any((column) => column.rows.any((row) => rowKey(row) == id)) ??
      false;

  String? _refusal(_Carried carried, _Column onto) =>
      sameGroup(carried.from, onto.group.value)
      ? null
      : widget.data.refusal(
          carried.row,
          widget.group!,
          onto.group.value,
          from: carried.from,
        );

  @override
  String cardKey(BridgeRow row, [BridgeCell? group]) =>
      group == null || !(widget.group?.several ?? false)
      ? rowKey(row)
      : '${_key(group)} ${rowKey(row)}';

  @override
  String? cardOf(String row) {
    for (final column in _columns ?? const <_Column>[]) {
      for (final shown in column.rows) {
        if (rowKey(shown) == row) return cardKey(shown, column.group.value);
      }
    }
    return null;
  }

  void _dropped(_Carried carried, _Column onto, BridgeRow? before) {
    final (:row, :from) = carried;
    final group = widget.group!;
    final same = sameGroup(from, onto.group.value);
    if (joined case final joined?) {
      _droppedInView(joined, carried, onto, before, same: same);
      return;
    }
    if (!same) {
      if (_refusal(carried, onto) != null) return;
      widget.data.regroup(row, group, onto.group.value, from: from).ignore();
      return;
    }
    if (widget.tab.sorts.isNotEmpty || before == null || before.id == row.id) {
      return;
    }
    final rows = [
      for (final shown in onto.rows)
        if (shown.id != row.id) shown,
    ];
    final at = rows.indexWhere((shown) => shown.id == before.id);
    widget.data
        .write(
          widget.data.change(
            .moveRow,
            row: row.id,
            after: at <= 0 ? null : rows[at - 1].id,
          ),
        )
        .ignore();
  }

  void _droppedInView(
    JoinedData joined,
    _Carried carried,
    _Column onto,
    BridgeRow? before, {
    required bool same,
  }) {
    final (:row, :from) = carried;
    final (group, value, key) = (widget.group!, onto.group.value, rowKey(row));
    if (!same && _refusal(carried, onto) != null) return;
    final placed =
        widget.tab.sorts.isEmpty && before != null && rowKey(before) != key;
    if (!placed) {
      if (!same) joined.regroup(row, group, value, from: from).ignore();
      return;
    }
    final rows = [
      for (final shown in onto.rows)
        if (rowKey(shown) != key) shown,
    ];
    final at = rows.indexWhere((shown) => rowKey(shown) == rowKey(before));
    joined
        .move(
          row,
          after: at <= 0 ? null : rows[at - 1],
          column: same ? null : group,
          group: same ? null : value,
          from: same ? null : from,
        )
        .ignore();
  }

  Future<void> _add(_Column column) async {
    final value = column.group.value;
    if (joined != null) {
      setState(() => _entering = _key(value));
      return;
    }
    return addRow(
      value.kind == .empty || value.kind == .checkbox && !value.checked
          ? null
          : value,
    );
  }

  List<String> _elsewhere(BridgeRow row, BridgeCell group) {
    final field = widget.group!;
    if (!field.several) return const [];
    final held = heldValues(widget.data.groupIn(row, field));
    return [
      for (final option in field.options)
        if (option.id != group.text && held.contains(option.id))
          titled(option.name),
    ];
  }

  Widget _card(BridgeRow row, _Column column) {
    final ws = context.ws;
    final data = widget.data;
    final days = data.dayFormat;
    final own = data.of(row);
    final title = rowTitle(row, own.database);
    final value = column.group.value;
    final card = cardKey(row, value);
    final carried = (row: row, from: value);
    final elsewhere = _elsewhere(row, value);
    final options = own.options;
    final shownFields = [
      for (final column in cardFields)
        if (data.fieldIn(row, column) case final field?)
          if (field.kind == .button ||
              field.kind == .agent ||
              cellOf(row, field.id) != null)
            field,
    ];
    Widget face({bool lifted = false}) => Container(
      width: _columnWidth - 2 * WsMetrics.space2,
      padding: const .all(WsMetrics.space2),
      decoration: BoxDecoration(
        color: ws.surface,
        border: .all(color: ws.border),
        borderRadius: .circular(WsMetrics.radius),
        boxShadow: lifted ? ws.shadow : null,
      ),
      child: Column(
        crossAxisAlignment: .start,
        mainAxisSize: .min,
        children: [
          Row(
            crossAxisAlignment: .start,
            children: [
              Flexible(
                child: Text(
                  title,
                  semanticsLabel: spokenTitle(row, title),
                  maxLines: 2,
                  overflow: .ellipsis,
                  style: compactStyle(ws.text, WsMetrics.fwMedium),
                ),
              ),
              if (row.page)
                const Padding(
                  padding: .only(left: WsMetrics.space1, top: 2),
                  child: ExcludeSemantics(child: RowPageMark(size: 12)),
                ),
              if (row.comments > 0)
                Padding(
                  padding: const .only(left: WsMetrics.space1, top: 2),
                  child: CommentCount(row.comments.toInt()),
                ),
            ],
          ),
          for (final field in shownFields)
            if (field.kind == .agent)
              DefaultTextStyle.merge(
                style: const TextStyle(fontSize: WsMetrics.fsSmall),
                child: AgentCell(
                  gap: const .only(top: WsMetrics.space1),
                  state: data.views.state,
                  table: own.block,
                  row: row.id,
                  title: title,
                  worker: workerOn(row),
                  onRemove: () =>
                      unawaited(own.setCell(row.id, field.id, emptyValue)),
                ),
              )
            else if (field.kind != .button)
              Padding(
                padding: const .only(top: WsMetrics.space1),
                child: DefaultTextStyle.merge(
                  style: TextStyle(fontSize: WsMetrics.fsSmall),
                  child: CellView(
                    cell: cellOf(row, field.id),
                    kind: field.kind,
                    options: options,
                    numbers: data.numbers,
                    days: days,
                    moved: movedLinks(data.views.state, field),
                    wrap: true,
                  ),
                ),
              ),
          for (final field in shownFields)
            if (field.kind == .button)
              Align(
                alignment: .centerLeft,
                child: RowButton(
                  gap: const .only(top: WsMetrics.space1),
                  state: data.views.state,
                  table: own.block,
                  row: row,
                  field: field,
                ),
              ),
          if (joined case final joined? when joined.namesTables)
            Padding(
              padding: const .only(top: WsMetrics.space1),
              child: TableChip(joined.nameOf(row.table)),
            ),
        ],
      ),
    );
    Widget shown = GestureDetector(
      key: const Key('board card'),
      behavior: .opaque,
      onTap: () => showRow(card),
      child: focusable(
        row,
        reviewedCard(context, row.table ?? data.block, row.id, face()),
        card: card,
        note: elsewhere.isEmpty ? null : 'Also in ${elsewhere.join(', ')}',
        echoed: _focused == rowKey(row),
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
    if (openRow == card) {
      shown = withPopover(row, shown, key: ValueKey('open $card'));
    }
    return Padding(
      padding: const .only(bottom: WsMetrics.space2),
      child: DragTarget<_Carried>(
        onWillAcceptWithDetails: (offered) =>
            _refusal(offered.data, column) == null,
        onAcceptWithDetails: (dropped) => _dropped(dropped.data, column, row),
        builder: (context, offered, _) => Column(
          mainAxisSize: .min,
          children: [
            if (offered.isNotEmpty)
              Container(
                height: 2,
                margin: const .only(bottom: WsMetrics.space1),
                color: ws.accent,
              ),
            Draggable<_Carried>(
              data: carried,
              onDragStarted: _refuses
                  ? () => setState(() => _dragged = carried)
                  : null,
              onDragEnd: _refuses
                  ? (_) => setState(() => _dragged = null)
                  : null,
              feedback: Material(
                color: Colors.transparent,
                child: face(lifted: true),
              ),
              childWhenDragging: Opacity(opacity: 0.4, child: face()),
              child: shown,
            ),
          ],
        ),
      ),
    );
  }

  bool get _refuses => joined != null || widget.group!.several;

  double _strength(String? refused) => refused == null ? 1 : 0.45;

  Widget _foot(JoinedData joined, _Column column) {
    final offered = joined.offered({
      ...JoinedData.wanted(widget.tab.filters),
      widget.group!.id: [column.group.value],
    });
    if (_entering == _key(column.group.value) && offered.isNotEmpty) {
      return NewRowEntry(
        data: joined,
        offered: offered,
        filters: widget.tab.filters,
        onClose: () => setState(() => _entering = null),
      );
    }
    return InkWell(
      borderRadius: .circular(WsMetrics.radius),
      onTap: offered.isEmpty ? null : () => unawaited(_add(column)),
      child: SizedBox(
        height: 28,
        child: NewRowButton(data: joined, offered: offered.keys),
      ),
    );
  }

  Widget _column(_Column column, double? height) {
    final ws = context.ws;
    final group = widget.group!;
    final data = widget.data;
    final more = column.group.count - column.rows.length;
    final refused = switch (_dragged) {
      final dragged? => _refusal(dragged, column),
      null => null,
    };
    Widget stepping(Widget child) =>
        _refuses ? Opacity(opacity: _strength(refused), child: child) : child;
    return DragTarget<_Carried>(
      onWillAcceptWithDetails: (offered) =>
          _refusal(offered.data, column) == null,
      onAcceptWithDetails: (dropped) => _dropped(dropped.data, column, null),
      builder: (context, offered, _) => Container(
        key: const Key('board column'),
        width: _columnWidth,
        height: height,
        margin: const .only(right: WsMetrics.space2),
        padding: const .all(WsMetrics.space2),
        decoration: roundedBox(
          offered.isNotEmpty ? ws.accentSubtle : ws.subtle,
        ),
        child: _scrolled(
          height,
          Column(
            crossAxisAlignment: .start,
            mainAxisSize: .min,
            children: [
              stepping(
                SizedBox(
                  key: const Key('column header'),
                  height: 28,
                  child: Row(
                    children: [
                      Flexible(
                        child: GroupLabel(
                          field: group,
                          value: column.group.value,
                          days: data.dayFormat,
                          numbers: data.numbers,
                          unit: groupUnitOf(widget.tab),
                        ),
                      ),
                      const SizedBox(width: WsMetrics.space2),
                      Text(
                        data.numbers.format(column.group.count),
                        style: compactStyle(ws.textFaint),
                      ),
                    ],
                  ),
                ),
              ),
              const SizedBox(height: WsMetrics.space1),
              for (final row in column.rows) stepping(_card(row, column)),
              if (more > 0)
                TextButton(
                  onPressed: () {
                    final key = _key(column.group.value);
                    _limits[key] = (_limits[key] ?? _cardsShown) + _cardsShown;
                    unawaited(load());
                  },
                  child: Text('${data.numbers.format(more)} more'),
                ),
              if (refused != null)
                Padding(
                  padding: const .symmetric(vertical: WsMetrics.space1),
                  child: Text(refused, style: smallStyle(ws.textMuted)),
                )
              else if (joined case final joined?)
                _foot(joined, column)
              else
                InkWell(
                  borderRadius: .circular(WsMetrics.radius),
                  onTap: () => unawaited(_add(column)),
                  child: SizedBox(
                    height: 28,
                    child: Row(
                      children: [
                        Icon(LucideIcons.plus, size: 14, color: ws.textFaint),
                        const SizedBox(width: WsMetrics.space2),
                        Text('New', style: compactStyle(ws.textFaint)),
                      ],
                    ),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    if (widget.group == null) {
      return missingField(
        'A Board groups its rows by a Select field.',
        joined == null
            ? 'Add a select field'
            : 'Add a select field to all Tables',
        widget.onAddGroup,
      );
    }
    final columns = _columns;
    if (columns == null) return const SizedBox(height: 120);
    final board = SingleChildScrollView(
      key: const Key('board columns'),
      scrollDirection: .horizontal,
      child: Row(
        crossAxisAlignment: .start,
        children: [
          for (final column in columns) _column(column, widget.height),
        ],
      ),
    );
    if (!widget.group!.several) return board;
    return Column(
      crossAxisAlignment: .start,
      mainAxisSize: .min,
      children: [
        Padding(
          padding: const .only(bottom: WsMetrics.space2),
          child: Text(
            spreadText(widget.data.numbers, [
              for (final column in columns) column.group,
            ]),
            key: const Key('board rows'),
            style: compactStyle(context.ws.textFaint),
          ),
        ),
        board,
      ],
    );
  }
}
