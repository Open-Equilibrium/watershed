import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import '../after_build.dart';
import '../found_text.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'delimited_text.dart';
import 'file_find.dart';

final renderTable = ValueNotifier(true);

const _minColumn = 128.0;
const _maxColumn = 320.0;
const _measuredRows = 20;
const _rowHeight = 29.0;

class FileTable extends StatefulWidget {
  const FileTable({
    super.key,
    required this.name,
    required this.text,
    required this.delimiter,
    required this.find,
  });

  final String name;
  final String text;
  final String delimiter;
  final FileFind find;

  @override
  State<FileTable> createState() => _FileTableState();
}

class _FileTableState extends State<FileTable> {
  static final _number = NumberFormat.decimalPattern('en_US');

  final _across = ScrollController();
  final _down = ScrollController();
  late final _read = readDelimited(widget.text, widget.delimiter);
  late final _rows = _read.rows;
  late final _columns = _rows.fold(
    0,
    (most, row) => math.max(most, row.length),
  );
  late final _widths = [
    for (var column = 0; column < _columns; column++) _widthOf(column),
  ];
  late final _lefts = [
    for (var at = 0.0, column = 0; column <= _columns; column++)
      if (column == 0) at else at += _widths[column - 1],
  ];
  late final _numbers = math.max(56.0, 16 + 8.0 * '${_rows.length}'.length);
  late var _steps = widget.find.steps;

  double _widthOf(int column) {
    var longest = 0;
    for (final row in _rows.take(_measuredRows)) {
      if (column < row.length) longest = math.max(longest, row[column].length);
    }
    return (longest * 7.0 + 2 * WsMetrics.space3).clamp(_minColumn, _maxColumn);
  }

  @override
  void initState() {
    super.initState();
    widget.find.addListener(_found);
    afterBuild(
      () => widget.find.read([
        for (final row in _rows)
          for (var column = 0; column < _columns; column++)
            column < row.length ? row[column] : '',
      ]),
    );
  }

  @override
  void dispose() {
    widget.find.removeListener(_found);
    _across.dispose();
    _down.dispose();
    super.dispose();
  }

  void _found() {
    setState(() {});
    if (_steps == widget.find.steps) return;
    _steps = widget.find.steps;
    final match = widget.find.match;
    if (match == null || !_down.hasClients) return;
    final row = match.text ~/ _columns;
    final left = _lefts[match.text % _columns];
    if (row > 0) {
      final last = _down.position.maxScrollExtent;
      _down.jumpTo(math.min(last, last * (row - 1) / (_rows.length - 1)));
    }
    _across.jumpTo(math.min(left, _across.position.maxScrollExtent));
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = smallStyle(ws.textMuted);
    String count(int count, String noun) =>
        '${_number.format(count)} $noun${count == 1 ? '' : 's'}';
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Container(
          padding: const EdgeInsets.symmetric(
            horizontal: WsMetrics.space3,
            vertical: WsMetrics.space2,
          ),
          decoration: ruledBox(ws),
          child: Text(
            '${count(math.max(0, _rows.length - 1), 'row')} · '
            '${count(_columns, 'column')}',
            style: muted,
          ),
        ),
        if (_read.columnsCut)
          Container(
            padding: const EdgeInsets.symmetric(
              horizontal: WsMetrics.space3,
              vertical: WsMetrics.space2,
            ),
            color: ws.subtle,
            child: Text(
              'Showing the first 1,024 columns. Source and Save retain every '
              'column.',
              style: muted,
            ),
          ),
        Expanded(
          child: _rows.isEmpty
              ? Center(child: Text('This file is empty.', style: muted))
              : _table(ws),
        ),
      ],
    );
  }

  Widget _table(WsPalette ws) => LayoutBuilder(
    builder: (context, box) {
      final width = math.max(box.maxWidth, _numbers + _lefts.last);
      return Semantics(
        container: true,
        label: widget.name,
        child: SelectionArea(
          child: Scrollbar(
            controller: _across,
            child: SingleChildScrollView(
              controller: _across,
              scrollDirection: Axis.horizontal,
              child: SizedBox(
                width: width,
                child: ListenableBuilder(
                  listenable: _across,
                  builder: (context, _) {
                    final left = _across.hasClients ? _across.offset : 0.0;
                    final first = _columnAt(left);
                    final last = _columnAt(left + box.maxWidth) + 1;
                    Widget row(int index) => _row(ws, index, left, first, last);
                    return Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        row(0),
                        Expanded(
                          child: ListView.builder(
                            key: const Key('table rows'),
                            controller: _down,
                            itemCount: _rows.length - 1,
                            itemBuilder: (context, index) => row(index + 1),
                          ),
                        ),
                      ],
                    );
                  },
                ),
              ),
            ),
          ),
        ),
      );
    },
  );

  int _columnAt(double x) {
    var from = 0, to = _columns - 1;
    while (from < to) {
      final middle = (from + to + 1) ~/ 2;
      _lefts[middle] <= x ? from = middle : to = middle - 1;
    }
    return from;
  }

  Widget _row(WsPalette ws, int index, double left, int first, int last) {
    final header = index == 0;
    final cells = _rows[index];
    final side = BorderSide(color: ws.border);
    final fill = header || index.isEven ? ws.subtle : ws.surface;
    return Container(
      constraints: const BoxConstraints(minHeight: _rowHeight),
      decoration: BoxDecoration(
        color: fill,
        border: Border(bottom: side),
      ),
      child: Stack(
        children: [
          Padding(
            padding: EdgeInsets.only(left: _numbers + _lefts[first]),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                for (
                  var column = first;
                  column < math.min(last, _columns);
                  column++
                )
                  _cell(
                    ws,
                    index * _columns + column,
                    column < cells.length ? cells[column] : '',
                    width: _widths[column],
                    header: header,
                  ),
              ],
            ),
          ),
          Positioned(
            left: left,
            top: 0,
            bottom: 0,
            width: _numbers,
            child: SelectionContainer.disabled(
              child: Container(
                alignment: Alignment.topRight,
                padding: const EdgeInsets.symmetric(
                  horizontal: WsMetrics.space2,
                  vertical: _padding,
                ),
                decoration: BoxDecoration(
                  color: fill,
                  border: Border(right: side),
                ),
                child: header
                    ? null
                    : Text('$index', style: smallStyle(ws.textFaint)),
              ),
            ),
          ),
        ],
      ),
    );
  }

  static const _padding = 6.0;

  Widget _cell(
    WsPalette ws,
    int at,
    String text, {
    required double width,
    required bool header,
  }) {
    final found = widget.find.pattern == null ? null : widget.find.inText(at);
    final span = TextSpan(text: text);
    final cell = Text.rich(
      found == null || found.ranges.isEmpty
          ? span
          : markedText(span, found.ranges, found.active, ws.warning),
      maxLines: header ? 1 : null,
      overflow: header ? TextOverflow.ellipsis : null,
      style: smallStyle(
        ws.text,
        header ? WsMetrics.fwMedium : null,
      ).copyWith(fontFeatures: const [FontFeature.tabularFigures()]),
    );
    return Container(
      width: width,
      padding: const EdgeInsets.symmetric(
        horizontal: WsMetrics.space3,
        vertical: _padding,
      ),
      child: header && text.isNotEmpty
          ? Tooltip(message: text, child: cell)
          : cell,
    );
  }
}
