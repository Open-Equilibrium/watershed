import 'package:flutter/material.dart';

import '../after_build.dart';
import '../found_text.dart';
import '../highlight.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'code_lines.dart';
import 'file_find.dart';

class FileText extends StatefulWidget {
  const FileText({
    super.key,
    required this.path,
    required this.text,
    required this.line,
    required this.opens,
    required this.wrap,
    required this.find,
  });

  final String path;
  final String text;
  final int? line;
  final int opens;
  final bool wrap;
  final FileFind find;

  @override
  State<FileText> createState() => _FileTextState();
}

class _FileTextState extends State<FileText> {
  static const _gutter = 44.0;
  static const _before = _gutter + WsMetrics.space3;

  final _scroll = ScrollController();
  CodeLines? _lines;
  late var _steps = widget.find.steps;

  @override
  void initState() {
    super.initState();
    widget.find.addListener(_found);
    afterBuild(() => widget.find.read([widget.text]));
    _jumpLater();
  }

  @override
  void didUpdateWidget(FileText old) {
    super.didUpdateWidget(old);
    if (widget.opens != old.opens) _jumpLater();
  }

  @override
  void dispose() {
    widget.find.removeListener(_found);
    _scroll.dispose();
    super.dispose();
  }

  void _jumpLater() {
    if (widget.line case final line?) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _show(line - 1));
    }
  }

  void _show(int line) {
    final lines = _lines;
    if (!mounted || !_scroll.hasClients || lines == null) return;
    _scroll.jumpTo(
      lines.tops[line.clamp(0, lines.count)]
          .clamp(0.0, _scroll.position.maxScrollExtent)
          .toDouble(),
    );
  }

  void _found() {
    setState(() {});
    if (_steps == widget.find.steps) return;
    _steps = widget.find.steps;
    final match = widget.find.match;
    if (match != null) _show(_lines!.lineAt(match.range.start));
  }

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) {
      final style = monoStyle(context);
      final width = widget.wrap ? box.maxWidth - _before : null;
      final scaler = MediaQuery.textScalerOf(context);
      final known = _lines;
      final lines =
          known != null && known.matches(widget.text, style, scaler, width)
          ? known
          : _lines = CodeLines(
              widget.text,
              style: style,
              scaler: scaler,
              width: width,
            );
      final list = ListView.builder(
        controller: _scroll,
        itemExtentBuilder: (index, _) =>
            index < lines.count ? lines.heightOf(index) : null,
        itemCount: lines.count,
        itemBuilder: (context, index) => _line(context, lines, index),
      );
      if (width != null) return list;
      var longest = 0;
      for (var line = 0; line < lines.count; line++) {
        if (lines.lineOf(line).length > lines.lineOf(longest).length) {
          longest = line;
        }
      }
      final measure = TextPainter(
        text: TextSpan(text: lines.lineOf(longest), style: style),
        textDirection: TextDirection.ltr,
        textScaler: scaler,
      )..layout();
      final wide = _before + measure.width + WsMetrics.space3;
      measure.dispose();
      return SingleChildScrollView(
        scrollDirection: Axis.horizontal,
        child: SizedBox(width: wide, child: list),
      );
    },
  );

  Widget _line(BuildContext context, CodeLines lines, int index) {
    final ws = context.ws;
    final from = lines.starts[index];
    final text = lines.lineOf(index);
    final found = widget.find.inText(0);
    return ColoredBox(
      color: index + 1 == widget.line ? ws.accentSubtle : Colors.transparent,
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SizedBox(
            width: _gutter,
            child: Text(
              '${index + 1}',
              textAlign: TextAlign.right,
              style: monoStyle(context, color: ws.textFaint),
            ),
          ),
          const SizedBox(width: WsMetrics.space3),
          Expanded(
            child: Text.rich(
              markedText(
                highlight(context, text, language: languageOf(widget.path)),
                [
                  for (final range in found.ranges)
                    TextRange(start: range.start - from, end: range.end - from),
                ],
                found.active,
                ws.warning,
              ),
              maxLines: widget.wrap ? null : 1,
              softWrap: widget.wrap,
            ),
          ),
        ],
      ),
    );
  }
}
