import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_math_fork/flutter_math.dart';

import '../highlight.dart';
import '../rust/api/markdown.dart';
import '../rust/api/section.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'section/section_editor.dart';
import 'section/section_links.dart';
import 'section/section_paragraph.dart';

class MarkdownView extends StatefulWidget {
  const MarkdownView({super.key, required this.text});

  final String text;

  @override
  State<MarkdownView> createState() => _MarkdownViewState();
}

class _MarkdownViewState extends State<MarkdownView> {
  final _taps = <TapGestureRecognizer>[];

  @override
  void dispose() {
    _drop();
    super.dispose();
  }

  void _drop() {
    for (final tap in _taps) {
      tap.dispose();
    }
    _taps.clear();
  }

  TapGestureRecognizer? _open(String? url) {
    if (url == null) return null;
    final tap = TapGestureRecognizer()
      ..onTap = () => unawaited(Links.browse(url));
    _taps.add(tap);
    return tap;
  }

  @override
  Widget build(BuildContext context) {
    _drop();
    final ws = context.ws;
    final items = SectionMarkdown.read(widget.text, true);
    var number = 0;
    return SelectionArea(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          for (final item in items)
            switch (item.kind) {
              BridgePastedKind.paragraph => _line(
                context,
                item.paragraph,
                item.paragraph.style == BridgeTextStyle.numbered
                    ? ++number
                    : number = 0,
              ),
              BridgePastedKind.code => _framed(
                ws,
                Text.rich(
                  highlight(context, item.text, language: item.language),
                  style: const TextStyle(
                    fontFamilyFallback: WsMetrics.fontMono,
                    fontSize: WsMetrics.fsCompact,
                  ),
                ),
              ),
              BridgePastedKind.math => _framed(
                ws,
                Math.tex(item.text, onErrorFallback: (_) => Text(item.text)),
              ),
            },
        ],
      ),
    );
  }

  Widget _framed(WsPalette ws, Widget child) => Container(
    margin: const EdgeInsets.symmetric(vertical: WsMetrics.space2),
    padding: const EdgeInsets.all(WsMetrics.space3),
    decoration: BoxDecoration(
      color: ws.subtle,
      borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
    ),
    child: child,
  );

  Widget _line(BuildContext context, BridgeParagraph paragraph, int number) {
    final ws = context.ws;
    final (size, line, weight, top) = paragraphMetrics(paragraph.style);
    final done = paragraph.style == BridgeTextStyle.done;
    final base = TextStyle(
      fontSize: size,
      height: line / size,
      fontWeight: weight,
      color: done ? ws.textFaint : ws.text,
      decoration: done ? TextDecoration.lineThrough : null,
    );
    Widget text = Text.rich(
      TextSpan(
        style: base,
        children: [
          for (final run in paragraph.runs)
            TextSpan(
              text: run.text,
              style: markedStyle(base, {
                for (final mark in run.marks) mark.kind: mark,
              }, ws),
              recognizer: _open(_url(run)),
            ),
        ],
      ),
    );
    Widget marker(Widget child) => SizedBox(width: 24, child: child);
    text = switch (paragraph.style) {
      BridgeTextStyle.bullet => Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          marker(Text('•', style: base)),
          Expanded(child: text),
        ],
      ),
      BridgeTextStyle.numbered => Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          marker(Text('$number.', style: base)),
          Expanded(child: text),
        ],
      ),
      BridgeTextStyle.todo || BridgeTextStyle.done => Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          marker(
            Icon(
              done ? LucideIcons.squareCheck : LucideIcons.square,
              size: 16,
              color: done ? ws.accent : ws.textMuted,
            ),
          ),
          Expanded(child: text),
        ],
      ),
      BridgeTextStyle.quote => Container(
        padding: const EdgeInsets.only(left: 14),
        decoration: BoxDecoration(
          border: Border(left: BorderSide(color: ws.text, width: 3)),
        ),
        child: text,
      ),
      _ => text,
    };
    return Padding(
      padding: EdgeInsets.only(top: top, bottom: WsMetrics.space1),
      child: text,
    );
  }

  static String? _url(BridgeRun run) => run.marks
      .where((mark) => mark.kind == BridgeMarkKind.link)
      .firstOrNull
      ?.url;
}
