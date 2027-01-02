import 'dart:async';

import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import '../after_build.dart';
import '../controls.dart';
import '../format.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agent_review.dart';
import 'cell_values.dart';
import 'card_layout.dart';
import 'comments.dart' show CommentCount;
import 'new_row_entry.dart';
import 'row_page_mark.dart';
import 'table_data.dart';
import 'table_cells.dart';
import 'table_groups.dart';
import 'table_tabs.dart';
import 'table_view_parts.dart' show touchFirst;
import 'workspace_state.dart';

const _dayHeight = 116.0;
const _shownPerDay = 3;
const _rowsRead = 1000;
const _listWidth = 260.0;

DateTime weekStart(DateTime day, int begins) => DateTime(
  day.year,
  day.month,
  day.day - (day.weekday - DateTime.monday - begins) % 7,
);

(DateTime, int) calendarSpan(DateTime day, bool week, int begins) {
  if (week) return (weekStart(day, begins), 1);
  final month = DateTime(day.year, day.month);
  final first = weekStart(month, begins);
  final back = (month.weekday - first.weekday) % 7;
  final days = DateTime(day.year, day.month + 1, 0).day;
  return (first, ((back + days) / 7).ceil());
}

String weekLabel(DateTime day, String locale, int begins) {
  final start = weekStart(day, begins);
  final end = DateTime(start.year, start.month, start.day + 6);
  return '${DateFormat.MMMd(locale).format(start)} – '
      '${DateFormat.MMMd(locale).format(end)}';
}

class const CalendarLayout({
  super.key,
  required super.data,
  required super.tab,
  required final BridgeField? date,
  required final DateTime month,
  required super.revision,
  required final VoidCallback onAddDate,
  required super.inputs,
  super.height,
}) extends CardLayout {
  @override
  BridgeField? get field => date;
  @override
  State<CalendarLayout> createState() => _CalendarLayoutState();
}

class _CalendarLayoutState() extends CardLayoutState<CalendarLayout> {
  Map<String, List<BridgeRow>> _days = const {};
  List<BridgeRow> _undated = const [];
  int _undatedCount = 0;
  bool _timed = false;
  ({int shown, int count}) _dated = (shown: 0, count: 0);
  int _reads = 0;
  String? _listed;
  final _hovered = ValueNotifier<String?>(null);
  DateTime? _first;
  int _weeks = 5;
  String? _entering;
  BridgeRow? _dragged;
  var _narrow = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _span();
    unawaited(load());
  }

  @override
  void didUpdateWidget(CalendarLayout old) {
    super.didUpdateWidget(old);
    if (old.month != widget.month || old.tab.week != widget.tab.week) _span();
    if (old.revision != widget.revision ||
        old.month != widget.month ||
        old.date?.id != widget.date?.id ||
        !sameSetup(old.tab, widget.tab)) {
      unawaited(load());
    }
  }

  void _span() {
    _listed = null;
    final (first, weeks) = calendarSpan(
      widget.month,
      widget.tab.week,
      widget.data.views.state.weekBegins,
    );
    _first = first;
    _weeks = weeks;
  }

  DateTime _dayAt(int index) =>
      DateTime(_first!.year, _first!.month, _first!.day + index);

  @override
  Future<void> load() async {
    final date = widget.date;
    final read = ++_reads;
    if (date == null || _first == null) return;
    final data = widget.data;
    final tab = widget.tab;
    BridgeQuery within(BridgeFilter range, int limit) => query(
      .rows,
      block: data.block,
      page: data.onPage,
      view: data.view,
      limit: limit,
      sorts: tab.sorts,
      filters: tab.filters,
      within: [range],
    );
    try {
      final dated = await data.read(
        within(
          BridgeFilter(
            field: date.id,
            matches: .between,
            value: textValue(.date, isoDay(_dayAt(0))),
            until: isoDay(_dayAt(_weeks * 7 - 1)),
          ),
          _rowsRead,
        ),
      );
      final undated = await data.read(
        within(
          BridgeFilter(field: date.id, matches: .empty),
          _listed == '' || openRow != null ? _rowsRead : 0,
        ),
      );
      if (!mounted || read != _reads) return;
      follow([dated, undated]);
      final days = <String, List<BridgeRow>>{};
      for (final row in dated.rows) {
        final day = data.valueIn(row, date)?.text;
        if (day != null) (days[day.split('T').first] ??= []).add(row);
      }
      _timed = false;
      for (final rows in days.values) {
        if (rows.any((r) => (data.valueIn(r, date)?.text?.length ?? 0) > 10)) {
          _timed = true;
          final sorted = rows.indexed.toList()
            ..sort((a, b) {
              String key(BridgeRow r) =>
                  data.valueIn(r, date)!.text!.split('[').first;
              final order = key(a.$2).compareTo(key(b.$2));
              return order == 0 ? a.$1.compareTo(b.$1) : order;
            });
          rows.setAll(0, sorted.map((r) => r.$2));
        }
      }
      setState(() {
        _days = days;
        _undated = undated.rows;
        _undatedCount = undated.count;
        _dated = (shown: dated.rows.length, count: dated.count);
        showAdded();
      });
    } on Object {
      return;
    }
  }

  @override
  bool shows(String id) =>
      _undated.any((row) => rowKey(row) == id) ||
      _days.values.any((rows) => rows.any((row) => rowKey(row) == id));

  @override
  String placeOf(String card) {
    if (!_narrow) return card;
    bool holds(MapEntry<String, List<BridgeRow>> day) =>
        day.value.any((row) => rowKey(row) == card);
    return _days.entries.where(holds).firstOrNull?.key ?? card;
  }

  BridgeCell _dayValue(String day) => textValue(.date, day);

  String? _refusal(BridgeRow row, String day) =>
      joined?.refusal(row, widget.date!, _dayValue(day));

  void _moveTo(BridgeRow row, String day) {
    final date = widget.date!;
    if (widget.data.valueIn(row, date)?.text?.split('T').first == day) return;
    widget.data.regroup(row, [
      (field: date, value: widget.data.onDay(row, date, day), from: null),
    ]).ignore();
  }

  void _openList(String? day) {
    setState(() {
      _listed = day;
      _dragged = null;
    });
    if (day == '') unawaited(load());
  }

  String _chipText(BridgeRow row, String clock) {
    final data = widget.data;
    return [
      clock,
      rowTitle(row, data.of(row).database),
      if (widget.tab.cards != null)
        for (final column in cardFields)
          if (data.fieldIn(row, column) case final field?)
            if (cellOf(row, field.id) case final cell?)
              cellPlainText(field, cell, data.numbers, data.dayFormat),
      if (joined case final joined? when joined.namesTables)
        joined.nameOf(row.table),
    ].where((text) => text.isNotEmpty).join(' · ');
  }

  Widget _chip(
    BridgeRow row,
    String place, {
    bool listed = false,
    bool inMenu = false,
  }) {
    final ws = context.ws;
    final value = widget.data.valueIn(row, widget.date!)?.text;
    final clock = value != null && value.contains('[') ? clockText(value) : '';
    final text = _chipText(row, listed ? '' : clock);
    Widget face({bool lifted = false}) => Container(
      height: listed ? 34 : 20,
      padding: const .symmetric(horizontal: WsMetrics.space2),
      alignment: .centerLeft,
      decoration: listed
          ? BoxDecoration(
              border: Border(top: BorderSide(color: ws.border)),
            )
          : BoxDecoration(
              color: ws.surface,
              border: .all(color: ws.border),
              borderRadius: .circular(WsMetrics.radius),
              boxShadow: lifted ? ws.shadow : null,
            ),
      child: Row(
        children: [
          if (listed)
            ConstrainedBox(
              constraints: BoxConstraints(
                minWidth: clockIs24Hour ? 52 : 68,
                maxWidth: lifted ? 80 : _listWidth / 2,
              ),
              child: Padding(
                padding: const .only(right: WsMetrics.space2),
                child: OneLine(clock, compactStyle(ws.textMuted)),
              ),
            ),
          if (row.page) ...[
            const ExcludeSemantics(child: RowPageMark(size: 12)),
            const SizedBox(width: WsMetrics.space1),
          ],
          Expanded(
            child: Text(
              text,
              semanticsLabel: spokenTitle(row, text),
              maxLines: 1,
              overflow: .ellipsis,
              style: listed ? uiStyle(ws.text) : smallStyle(ws.text),
            ),
          ),
          if (row.comments > 0) ...[
            const SizedBox(width: WsMetrics.space1),
            CommentCount(row.comments.toInt()),
          ],
        ],
      ),
    );
    Widget spaced(Widget chip) =>
        Padding(padding: const .only(top: 2), child: chip);
    final reviewed = reviewedCard(
      context,
      row.table ?? widget.data.block,
      row.id,
      dateHover(value, widget.data.dayFormat, face()),
    );
    final drag = listed && touchFirst
        ? LongPressDraggable<BridgeRow>.new
        : Draggable<BridgeRow>.new;
    return drag(
      data: row,
      onDragStarted: () => setState(() => _dragged = row),
      onDragEnd: (_) => setState(() => _dragged = null),
      feedback: Material(
        color: Colors.transparent,
        child: SizedBox(width: 140, child: spaced(face(lifted: true))),
      ),
      childWhenDragging: Opacity(opacity: 0.4, child: spaced(face())),
      child: inMenu
          ? reviewed
          : TapButton(
              focusable: false,
              onTap: () {
                _listed = null;
                showRow(rowKey(row));
              },
              child: focusable(
                row,
                spaced(reviewed),
                place: place,
                listed: listed,
              ),
            ),
    );
  }

  @override
  void dispose() {
    _hovered.dispose();
    super.dispose();
  }

  Widget _withPopover(List<BridgeRow> rows, Widget child, {Key? key}) {
    final open = rows.where((row) => rowKey(row) == openRow).firstOrNull;
    if (open == null) return child;
    return withPopover(open, child, key: key);
  }

  Widget _list(
    String title,
    List<BridgeRow> rows,
    Widget child, {
    VoidCallback? add,
  }) {
    void close() => _openList(null);
    void leave() {
      final day = _listed!;
      close();
      afterBuild(() => focusCard(day));
    }

    return AnchoredMenu(
      width: _listWidth,
      onClose: leave,
      onLeave: close,
      menu: (_) => IgnorePointer(
        ignoring: _dragged != null,
        child: Opacity(
          opacity: _dragged == null ? 1 : 0,
          child: Menu(
            key: const Key('day list'),
            width: _listWidth,
            keys: add != null,
            tall: true,
            entries: [
              MenuHeading(title),
              for (final row in rows)
                if (add == null)
                  MenuWidget(_chip(row, title, listed: true))
                else
                  MenuRow.custom(
                    label: '$title, ${_chipText(row, '')}',
                    onTap: () {
                      close();
                      showRow(rowKey(row));
                    },
                    child: _chip(row, title, listed: true, inMenu: true),
                  ),
              if (add != null)
                MenuRow(label: 'Add a row', icon: LucideIcons.plus, onTap: add),
            ],
          ),
        ),
      ),
      child: child,
    );
  }

  Widget _day(DateTime day, double width) {
    final ws = context.ws;
    final key = isoDay(day);
    final rows = _days[key] ?? const <BridgeRow>[];
    final inMonth = widget.tab.week || day.month == widget.month.month;
    final today = key == isoDay(.now());
    final more = rows.length - _shownPerDay;
    final narrow = _narrow;
    final tight = width < 56;
    final number = ExcludeSemantics(
      excluding: narrow,
      child: Container(
        padding: .symmetric(horizontal: tight ? 2 : 5),
        decoration: roundedBox(today ? ws.accent : null),
        child: Text(
          '${day.day}',
          softWrap: false,
          style: smallStyle(
            today
                ? ws.surface
                : inMonth
                ? ws.textMuted
                : ws.textFaint,
          ),
        ),
      ),
    );
    void create() {
      if (_listed != null) _openList(null);
      if (joined == null) {
        unawaited(addRow(key, {widget.date!.id: _dayValue(key)}));
      } else {
        setState(() => _entering = key);
      }
    }

    final add = TapButton(
      key: Key('add on $key'),
      label: 'Add a row on ${DateFormat.MMMd().format(day)}',
      behavior: .deferToChild,
      focusable: !narrow,
      onTap: create,
      child: Icon(LucideIcons.plus, size: 14, color: ws.textFaint),
    );
    Widget moreLabel = TapButton(
      behavior: .deferToChild,
      onTap: () => _openList(key),
      child: Padding(
        padding: const .only(top: 2, left: WsMetrics.space1),
        child: OneLine(
          '+${widget.data.numbers.format(more)} more',
          smallStyle(ws.textMuted),
        ),
      ),
    );
    if (!narrow && _listed == key) {
      moreLabel = _list(DateFormat.MMMd().format(day), rows, moreLabel);
    }
    final title = DateFormat('EEEE d MMMM', daysLocale(context)).format(day);
    final cell = narrow ? Ink.new : Container.new;
    Widget dayCell(Widget child) {
      if (!narrow) return child;
      final button = Semantics(
        label: '$title, ${plural(rows.length, 'entry', 'entries')}',
        button: true,
        child: Material(
          type: MaterialType.transparency,
          child: InkWell(
            focusNode: focusOf(key),
            focusColor: ws.accentSubtle,
            onTap: () => _openList(key),
            child: child,
          ),
        ),
      );
      return _listed == key ? _list(title, rows, button, add: create) : button;
    }

    return ActionRegion(
      key: Key('day $key'),
      onHover: (over) {
        if (over || _hovered.value == key) _hovered.value = over ? key : null;
      },
      child: DragTarget<BridgeRow>(
        onWillAcceptWithDetails: (offered) =>
            _refusal(offered.data, key) == null,
        onAcceptWithDetails: (dropped) => _moveTo(dropped.data, key),
        builder: (context, offered, _) => _withPopover(
          rows,
          dayCell(
            cell(
              width: width,
              height: narrow ? 48 : _dayHeight,
              padding: const .all(WsMetrics.space1),
              decoration: BoxDecoration(
                color: offered.isNotEmpty
                    ? ws.accentSubtle
                    : inMonth
                    ? ws.card
                    : ws.subtle,
                border: Border(
                  right: BorderSide(color: ws.border),
                  bottom: BorderSide(color: ws.border),
                ),
              ),
              child: Column(
                crossAxisAlignment: .stretch,
                children: [
                  SizedBox(
                    height: 20,
                    child: tight
                        ? ValueListenableBuilder(
                            valueListenable: _hovered,
                            builder: (context, hovered, number) => Align(
                              alignment: .centerLeft,
                              child: hovered == key ? add : number,
                            ),
                            child: number,
                          )
                        : Row(
                            children: [
                              number,
                              const Spacer(),
                              ValueListenableBuilder(
                                valueListenable: _hovered,
                                builder: (context, hovered, add) {
                                  final shown = hovered == key || touchFirst;
                                  return narrow && !shown
                                      ? const SizedBox.shrink()
                                      : Revealed(shown: shown, child: add!);
                                },
                                child: add,
                              ),
                            ],
                          ),
                  ),
                  if (narrow && rows.isNotEmpty)
                    Center(child: ColourDot(ws.accent, size: 5))
                  else if (!narrow) ...[
                    for (final row in rows.take(_shownPerDay))
                      _chip(row, title),
                    if (more > 0) moreLabel,
                  ],
                ],
              ),
            ),
          ),
          key: ValueKey('open day $key'),
        ),
      ),
    );
  }

  Widget _withEntry(String day, Widget child) {
    final data = joined;
    if (data == null) return withNewCard(day, child);
    if (_entering != day) return child;
    final offered = data.offered(widget.tab.filters, {
      ...widget.data.views.state.newRowValues(widget.tab.filters),
      widget.date!.id: [_dayValue(day)],
    });
    void close() => setState(() => _entering = null);
    return AnchoredMenu(
      key: ValueKey('entry $day'),
      width: _listWidth,
      onClose: offered.isEmpty ? close : null,
      menu: (_) => FloatingPanel(
        width: _listWidth,
        padding: const .all(WsMetrics.space2),
        child: offered.isEmpty
            ? Text(noTableOffered, style: compactStyle(context.ws.textMuted))
            : NewRowEntry(
                data: data,
                offered: offered,
                filters: widget.tab.filters,
                onClose: close,
              ),
      ),
      child: child,
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    if (widget.date == null) {
      return missingField(
        'A Calendar places its rows on the days of a Date field.',
        joined == null ? 'Add a date field' : 'Add a date field to all Tables',
        widget.onAddDate,
      );
    }
    final weekdays = DateFormat.E(daysLocale(context));
    Widget noDate = TapButton(
      behavior: .deferToChild,
      onTap: () => _openList(''),
      child: Text(
        'No date · ${widget.data.numbers.format(_undatedCount)}',
        style: compactStyle(ws.textMuted),
      ),
    );
    if (_listed == '') noDate = _list('No date', _undated, noDate);
    final refused = switch (_dragged) {
      final dragged? => _refusal(dragged, ''),
      null => null,
    };
    return LayoutBuilder(
      builder: (context, constraints) {
        final width = (constraints.maxWidth - 1) / 7;
        _narrow = width < (_timed ? 132 : 72);
        final height = widget.height;
        final weeks = [
          for (var week = 0; week < _weeks; week++)
            Row(
              children: [
                for (var index = 0; index < 7; index++)
                  _withEntry(
                    isoDay(_dayAt(week * 7 + index)),
                    _day(_dayAt(week * 7 + index), width),
                  ),
              ],
            ),
        ];
        final grid = OneStop(
          child: ClipRRect(
            borderRadius: .circular(WsMetrics.radius),
            child: Container(
              decoration: BoxDecoration(
                border: Border(
                  left: BorderSide(color: ws.border),
                  top: BorderSide(color: ws.border),
                ),
              ),
              child: Column(
                children: [
                  Row(
                    children: [
                      for (var index = 0; index < 7; index++)
                        Container(
                          width: width,
                          height: 26,
                          alignment: .center,
                          decoration: BoxDecoration(
                            color: ws.subtle,
                            border: Border(
                              right: BorderSide(color: ws.border),
                              bottom: BorderSide(color: ws.border),
                            ),
                          ),
                          child: Text(
                            weekdays.format(_dayAt(index)),
                            style: smallStyle(ws.textFaint),
                          ),
                        ),
                    ],
                  ),
                  if (height == null)
                    ...weeks
                  else
                    Expanded(
                      child: SingleChildScrollView(
                        child: Column(children: weeks),
                      ),
                    ),
                ],
              ),
            ),
          ),
        );
        final shown = joined == null
            ? grid
            : Opacity(opacity: refused == null ? 1 : 0.45, child: grid);
        return Column(
          crossAxisAlignment: .stretch,
          children: [
            height == null
                ? shown
                : SizedBox(
                    key: const Key('calendar grid'),
                    height: height,
                    child: shown,
                  ),
            if (_undatedCount > 0 ||
                _dated.count > _dated.shown ||
                refused != null)
              Padding(
                padding: const .only(top: WsMetrics.space2),
                child: Row(
                  children: [
                    if (_undatedCount > 0) _withPopover(_undated, noDate),
                    if (refused != null) ...[
                      const SizedBox(width: WsMetrics.space3),
                      Text(refused, style: compactStyle(ws.textMuted)),
                    ],
                    const Spacer(),
                    if (_dated.count > _dated.shown)
                      Text(
                        '${widget.data.numbers.format(_dated.shown)} of '
                        '${widget.data.numbers.format(_dated.count)} rows shown',
                        style: compactStyle(ws.textFaint),
                      ),
                  ],
                ),
              ),
          ],
        );
      },
    );
  }
}
