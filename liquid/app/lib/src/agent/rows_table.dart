import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../after_build.dart';
import '../found_text.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'file_find.dart';

const _minColumn = 128.0;
const _maxColumn = 320.0;
const _measuredRows = 20;
const _rowHeight = 29.0;

class RowsTable extends StatefulWidget {
  const RowsTable({
    super.key,
    required this.name,
    required this.rows,
    required this.find,
    this.rowsBefore = 0,
    this.numbers,
  });

  final String name;
  final List<List<String>> rows;
  final FileFind find;
  final int rowsBefore;
  final List<int>? numbers;

  @override
  State<RowsTable> createState() => _RowsTableState();
}

class _RowsTableState extends State<RowsTable> {
  final _across = ScrollController();
  final _down = ScrollController();
  late final _rows = widget.rows;
  late final _columns = columnCount(_rows);
  late final _starts = [
    for (var at = 0, row = 0; row < _rows.length; at += _rows[row++].length) at,
  ];
  late final _widths = [
    for (var column = 0; column < _columns; column++) _widthOf(column),
  ];
  late final _lefts = [
    for (var at = 0.0, column = 0; column <= _columns; column++)
      if (column == 0) at else at += _widths[column - 1],
  ];
  late final _numbers = math.max(
    56.0,
    16 + 8.0 * '${_numberOf(_rows.length - 1) + 1}'.length,
  );
  late var _steps = widget.find.steps;

  int _numberOf(int row) =>
      row == 0 ? 0 : widget.numbers?[row - 1] ?? widget.rowsBefore + row;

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
    afterBuild(() => widget.find.read([for (final row in _rows) ...row]));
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
    final row = lowerBound(_rows.length, (at) => _starts[at] <= match.text) - 1;
    final left = _lefts[match.text - _starts[row]];
    if (row > 0) {
      final last = _down.position.maxScrollExtent;
      _down.jumpTo(math.min(last, last * (row - 1) / (_rows.length - 1)));
    }
    _across.jumpTo(math.min(left, _across.position.maxScrollExtent));
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return LayoutBuilder(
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
                      Widget row(int index) =>
                          _row(ws, index, left, first, last);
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
  }

  int _columnAt(double x) =>
      math.max(0, lowerBound(_columns, (at) => _lefts[at] <= x) - 1);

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
                    column < cells.length ? _starts[index] + column : null,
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
                    : Text(
                        '${_numberOf(index)}',
                        style: smallStyle(ws.textFaint),
                      ),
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
    int? at,
    String text, {
    required double width,
    required bool header,
  }) {
    final found = at == null || widget.find.pattern == null
        ? null
        : widget.find.inText(at);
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

int columnCount(List<List<String>> rows) =>
    rows.fold(0, (most, row) => math.max(most, row.length));
