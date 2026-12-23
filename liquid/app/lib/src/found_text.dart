import 'package:flutter/material.dart';

import 'theme/theme.dart';

class FoundPlace() {
  final key = GlobalKey();
  TextRange range = .empty;
}

class const FoundText({
  super.key,
  required final RegExp? pattern,
  required final int? active,
  required final FoundPlace place,
  required super.child,
}) extends InheritedWidget {
  static FoundText? of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<FoundText>();

  @override
  bool updateShouldNotify(FoundText old) =>
      pattern != old.pattern || active != old.active;
}

TextSpan markedText(
  TextSpan span,
  List<TextRange> ranges,
  int active,
  Color color, {
  double strength = 0.6,
}) {
  var at = 0;
  InlineSpan placed(InlineSpan span) {
    at += span.toPlainText().length;
    return span;
  }

  TextSpan marked(TextSpan span) {
    final text = span.text ?? '';
    final from = at;
    final cuts = <TextSpan>[];
    var done = 0;
    for (final (index, range) in ranges.indexed) {
      final start = (range.start - from).clamp(done, text.length);
      final end = (range.end - from).clamp(done, text.length);
      if (start >= end) continue;
      TextSpan cut(String text, [TextStyle? style]) =>
          TextSpan(text: text, style: style, recognizer: span.recognizer);
      if (start > done) cuts.add(cut(text.substring(done, start)));
      cuts.add(
        cut(
          text.substring(start, end),
          TextStyle(
            backgroundColor: color.withValues(
              alpha: index == active ? strength : 0.25,
            ),
          ),
        ),
      );
      done = end;
    }
    if (cuts.isNotEmpty && done < text.length) {
      cuts.add(
        TextSpan(text: text.substring(done), recognizer: span.recognizer),
      );
    }
    at += text.length;
    final children = [
      for (final child in span.children ?? const <InlineSpan>[])
        if (child is TextSpan) marked(child) else placed(child),
    ];
    return TextSpan(
      text: cuts.isEmpty ? span.text : null,
      style: span.style,
      recognizer: cuts.isEmpty ? span.recognizer : null,
      children: [...cuts, ...children],
    );
  }

  return marked(span);
}

class FoundMarks(BuildContext context) {
  this : _found = FoundText.of(context), _color = context.ws.warning;

  final FoundText? _found;
  final Color _color;
  var _seen = 0;

  bool get finding => _found?.pattern != null;
  bool reveals(Widget shown) =>
      shown.key != null && shown.key == _found?.place.key;

  Widget text(TextSpan span, {TextStyle? style}) {
    final found = _found;
    final pattern = found?.pattern;
    if (found == null || pattern == null) return Text.rich(span, style: style);
    final ranges = [
      for (final match in pattern.allMatches(span.toPlainText()))
        TextRange(start: match.start, end: match.end),
    ];
    if (ranges.isEmpty) return Text.rich(span, style: style);
    final active = (found.active ?? -1) - _seen;
    _seen += ranges.length;
    final shown = Text.rich(
      markedText(span, ranges, active, _color),
      style: style,
    );
    if (active < 0 || active >= ranges.length) return shown;
    found.place.range = ranges[active];
    return KeyedSubtree(key: found.place.key, child: shown);
  }
}
