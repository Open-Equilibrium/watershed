import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agent_cell.dart';
import 'agent_review.dart';
import 'cell_values.dart';
import 'card_layout.dart';
import 'row_page_mark.dart';
import 'table_data.dart';
import 'table_cells.dart';
import 'table_groups.dart';
import 'table_tabs.dart';
import 'workspace_state.dart';

const _columnWidth = 224.0;
const _cardsShown = 50;

class BoardLayout extends CardLayout {
  const BoardLayout({
    super.key,
    required super.data,
    required super.tab,
    required this.group,
    required this.search,
    required super.revision,
    required this.onAddGroup,
    required super.inputs,
    super.height,
  });

  final BridgeField? group;
  @override
  BridgeField? get field => group;
  final String? search;
  final VoidCallback onAddGroup;

  @override
  State<BoardLayout> createState() => _BoardLayoutState();
}

typedef _Column = ({BridgeGroup group, List<BridgeRow> rows});

Widget _scrolled(double? height, Widget child) =>
    height == null ? child : SingleChildScrollView(child: child);

class _BoardLayoutState extends CardLayoutState<BoardLayout> {
  List<_Column>? _columns;
  final _limits = <String, int>{};
  int _reads = 0;
  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  @override
  void didUpdateWidget(BoardLayout old) {
    super.didUpdateWidget(old);
    if (old.revision != widget.revision ||
        old.search != widget.search ||
        old.group?.id != widget.group?.id ||
        !sameSetup(old.tab, widget.tab)) {
      unawaited(_load());
    }
  }

  String _key(BridgeCell value) =>
      '${value.kind.name} ${value.text} ${value.checked}';

  Future<void> _load() async {
    final group = widget.group;
    final read = ++_reads;
    if (group == null) {
      setState(() => _columns = const []);
      return;
    }
    final data = widget.data;
    final tab = widget.tab;
    try {
      final groups = (await data.read(
        query(
          BridgeQueryKind.groups,
          block: data.block,
          page: data.onPage,
          limit: _limits.values.fold(_cardsShown, math.max),
          field: group.id,
          sorts: tab.sorts,
          filters: tab.filters,
          search: widget.search,
          groupUnit: groupUnitOf(tab),
        ),
      )).groups;
      final columns = [
        for (final shown in groups)
          (
            group: shown,
            rows: shown.rows
                .take(_limits[_key(shown.value)] ?? _cardsShown)
                .toList(),
          ),
      ];
      if (mounted && read == _reads) {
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
      _columns?.any((column) => column.rows.any((row) => row.id == id)) ??
      false;

  void _dropped(BridgeRow row, _Column onto, BridgeRow? before) {
    final group = widget.group!;
    final held = cellOf(row, group.id) ?? emptyValue;
    final from = _columns!.where(
      (column) => column.rows.any((shown) => shown.id == row.id),
    );
    final same = from.isNotEmpty && identical(from.first, onto);
    if (!same) {
      final value = onto.group.value;
      if (sameGroup(held, value)) return;
      widget.data.setCell(row.id, group.id, value).ignore();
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
            BridgeMutationKind.moveRow,
            row: row.id,
            after: at <= 0 ? null : rows[at - 1].id,
          ),
        )
        .ignore();
  }

  Future<void> _add(_Column column) {
    final value = column.group.value;
    return addRow(
      value.kind == BridgeCellKind.empty ||
              value.kind == BridgeCellKind.checkbox && !value.checked
          ? null
          : value,
    );
  }

  Widget _card(BridgeRow row, _Column column) {
    final ws = context.ws;
    final data = widget.data;
    final days = data.dayFormat;
    final title = rowTitle(row, data.database);
    final shownFields = [
      for (final field in cardFields)
        if (field.kind == BridgeFieldKind.button ||
            field.kind == BridgeFieldKind.agent ||
            cellOf(row, field.id) != null)
          field,
    ];
    Widget face({bool lifted = false}) => Container(
      width: _columnWidth - 2 * WsMetrics.space2,
      padding: const EdgeInsets.all(WsMetrics.space2),
      decoration: BoxDecoration(
        color: ws.surface,
        border: Border.all(color: ws.border),
        borderRadius: BorderRadius.circular(WsMetrics.radius),
        boxShadow: lifted ? ws.shadow : null,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: [
          Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Flexible(
                child: Text(
                  title,
                  semanticsLabel: spokenTitle(row, title),
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: compactStyle(ws.text, WsMetrics.fwMedium),
                ),
              ),
              if (row.page)
                const Padding(
                  padding: EdgeInsets.only(left: WsMetrics.space1, top: 2),
                  child: ExcludeSemantics(child: RowPageMark(size: 12)),
                ),
            ],
          ),
          for (final field in shownFields)
            if (field.kind == BridgeFieldKind.agent)
              DefaultTextStyle.merge(
                style: const TextStyle(fontSize: WsMetrics.fsSmall),
                child: AgentCell(
                  gap: const EdgeInsets.only(top: WsMetrics.space1),
                  state: data.views.state,
                  table: data.block,
                  row: row.id,
                  title: rowTitle(row, data.database),
                  worker: workerOn(row),
                  onRemove: () =>
                      unawaited(data.setCell(row.id, field.id, emptyValue)),
                ),
              )
            else if (field.kind != BridgeFieldKind.button)
              Padding(
                padding: const EdgeInsets.only(top: WsMetrics.space1),
                child: DefaultTextStyle.merge(
                  style: TextStyle(fontSize: WsMetrics.fsSmall),
                  child: CellView(
                    cell: cellOf(row, field.id),
                    kind: field.kind,
                    options: data.options,
                    numbers: data.numbers,
                    days: days,
                  ),
                ),
              ),
          for (final field in shownFields)
            if (field.kind == BridgeFieldKind.button)
              Align(
                alignment: Alignment.centerLeft,
                child: RowButton(
                  gap: const EdgeInsets.only(top: WsMetrics.space1),
                  state: data.views.state,
                  table: data.block,
                  row: row,
                  field: field,
                ),
              ),
        ],
      ),
    );
    Widget shown = GestureDetector(
      key: const Key('board card'),
      behavior: HitTestBehavior.opaque,
      onTap: () => showRow(row.id),
      child: focusable(row, reviewedCard(context, data.block, row.id, face())),
    );
    if (openRow == row.id) {
      shown = withPopover(row, shown);
    }
    return Padding(
      padding: const EdgeInsets.only(bottom: WsMetrics.space2),
      child: DragTarget<BridgeRow>(
        onAcceptWithDetails: (dropped) => _dropped(dropped.data, column, row),
        builder: (context, offered, _) => Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            if (offered.isNotEmpty)
              Container(
                height: 2,
                margin: const EdgeInsets.only(bottom: WsMetrics.space1),
                color: ws.accent,
              ),
            Draggable<BridgeRow>(
              data: row,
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

  Widget _column(_Column column, double? height) {
    final ws = context.ws;
    final group = widget.group!;
    final data = widget.data;
    final more = column.group.count - column.rows.length;
    return DragTarget<BridgeRow>(
      onAcceptWithDetails: (dropped) => _dropped(dropped.data, column, null),
      builder: (context, offered, _) => Container(
        key: const Key('board column'),
        width: _columnWidth,
        height: height,
        margin: const EdgeInsets.only(right: WsMetrics.space2),
        padding: const EdgeInsets.all(WsMetrics.space2),
        decoration: roundedBox(
          offered.isNotEmpty ? ws.accentSubtle : ws.subtle,
        ),
        child: _scrolled(
          height,
          Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            mainAxisSize: MainAxisSize.min,
            children: [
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
              const SizedBox(height: WsMetrics.space1),
              for (final row in column.rows) _card(row, column),
              if (more > 0)
                TextButton(
                  onPressed: () {
                    final key = _key(column.group.value);
                    _limits[key] = (_limits[key] ?? _cardsShown) + _cardsShown;
                    unawaited(_load());
                  },
                  child: Text('${data.numbers.format(more)} more'),
                ),
              InkWell(
                borderRadius: BorderRadius.circular(WsMetrics.radius),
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
        'Add a select field',
        widget.onAddGroup,
      );
    }
    final columns = _columns;
    if (columns == null) return const SizedBox(height: 120);
    return SingleChildScrollView(
      key: const Key('board columns'),
      scrollDirection: Axis.horizontal,
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          for (final column in columns) _column(column, widget.height),
        ],
      ),
    );
  }
}
