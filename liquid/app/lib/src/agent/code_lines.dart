import 'package:flutter/painting.dart';

class CodeLines {
  CodeLines(
    this.text, {
    required this.style,
    this.scaler = TextScaler.noScaling,
    this.width,
  }) {
    final columns = _columns;
    var from = 0;
    while (true) {
      final to = text.indexOf('\n', from);
      final line = text.substring(from, to < 0 ? text.length : to);
      starts.add(from);
      tops.add(tops.last + _rowsOf(line, columns) * _row);
      if (to < 0) break;
      from = to + 1;
    }
  }

  static final _wide = RegExp(r'[^\x20-\x7e]');

  final String text;
  final TextStyle style;
  final TextScaler scaler;
  final double? width;
  late final double _row = _heightOfRow();
  final starts = <int>[];
  final tops = <double>[0];

  int get count => starts.length;

  double heightOf(int line) => tops[line + 1] - tops[line];

  int lineAt(int offset) {
    var low = 0;
    var high = starts.length - 1;
    while (low < high) {
      final middle = (low + high + 1) >> 1;
      starts[middle] <= offset ? low = middle : high = middle - 1;
    }
    return low;
  }

  String lineOf(int line) => text.substring(
    starts[line],
    line + 1 < count ? starts[line + 1] - 1 : text.length,
  );

  String get numbers {
    final written = StringBuffer();
    for (var line = 0; line < count; line++) {
      if (line > 0) written.write('\n');
      written
        ..write(line + 1)
        ..write('\n' * ((heightOf(line) / _row).round() - 1));
    }
    return '$written';
  }

  bool matches(
    String text,
    TextStyle style,
    TextScaler scaler,
    double? width,
  ) =>
      width == this.width &&
      scaler == this.scaler &&
      style == this.style &&
      text == this.text;

  double _heightOfRow() {
    final painter = _painter('0')..layout();
    final height = painter.height;
    painter.dispose();
    return height;
  }

  int get _columns {
    final width = this.width;
    if (width == null) return 0;
    final painter = _painter('0' * 100)..layout();
    final columns = width ~/ (painter.width / 100);
    painter.dispose();
    return columns;
  }

  int _rowsOf(String line, int columns) {
    final width = this.width;
    if (width == null ||
        line.length <= columns &&
            (line.length * 8 <= columns || !line.contains(_wide))) {
      return 1;
    }
    final painter = _painter(line)..layout(maxWidth: width);
    final rows = painter.computeLineMetrics().length;
    painter.dispose();
    return rows;
  }

  TextPainter _painter(String line) => TextPainter(
    text: TextSpan(text: line, style: style),
    textDirection: TextDirection.ltr,
    textScaler: scaler,
    strutStyle: StrutStyle.fromTextStyle(style, forceStrutHeight: true),
  );
}
