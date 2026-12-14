import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';

import '../theme/theme.dart';
import '../workspace/section/section_links.dart';

final _pageLinks = RegExp(r'\[([^\]\n]+)\]\((liquid://page/[^\s)]+)\)');

class SentText extends StatefulWidget {
  const SentText(this.text, {super.key, this.style, this.openPage});

  final String text;
  final TextStyle? style;
  final void Function(String page)? openPage;

  @override
  State<SentText> createState() => _SentTextState();
}

class _SentTextState extends State<SentText> {
  final _taps = <TapGestureRecognizer>[];

  void _drop() {
    for (final tap in _taps) {
      tap.dispose();
    }
    _taps.clear();
  }

  @override
  void dispose() {
    _drop();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    _drop();
    final open = widget.openPage;
    if (open == null) return Text(widget.text, style: widget.style);
    final text = widget.text;
    final spans = <InlineSpan>[];
    var at = 0;
    for (final match in _pageLinks.allMatches(text)) {
      final page = liquidReference(match[2]!)?.page;
      if (page == null) continue;
      spans.add(TextSpan(text: text.substring(at, match.start)));
      final tap = TapGestureRecognizer()..onTap = () => open(page);
      _taps.add(tap);
      spans.add(
        TextSpan(
          text: match[1],
          style: TextStyle(color: context.ws.accent),
          recognizer: tap,
        ),
      );
      at = match.end;
    }
    spans.add(TextSpan(text: text.substring(at)));
    return Text.rich(TextSpan(children: spans), style: widget.style);
  }
}
