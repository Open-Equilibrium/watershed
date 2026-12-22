import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';

import '../found_text.dart';
import '../session/pasted_keys.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/section/section_links.dart';
import 'secured_key.dart';

final _links = RegExp(
  r'\[([^\]\n]+)\]\((liquid://(?:page|code|source)/[^\s)]+)\)',
);

String sentPlainText(String text) =>
    withSecuredKeyNames(text).replaceAllMapped(_links, (match) => match[1]!);

class SentText extends StatefulWidget {
  const SentText(
    this.text, {
    super.key,
    this.style,
    this.openPage,
    this.openCode,
    this.openSource,
  });

  final String text;
  final TextStyle? style;
  final void Function(String page)? openPage;
  final void Function(String code)? openCode;
  final OpenSourceTab? openSource;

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
    final openPage = widget.openPage;
    final openCode = widget.openCode;
    final openSource = widget.openSource;
    final keys = securedKeysIn(widget.text);
    if (openPage == null &&
        openCode == null &&
        openSource == null &&
        keys.isEmpty) {
      return FoundMarks(context)
          .text(TextSpan(text: widget.text), style: widget.style);
    }
    final text = widget.text;
    final spans = <InlineSpan>[];
    var at = 0;
    void before(int end) {
      for (final key in keys) {
        if (key.start < at || key.end > end) continue;
        spans
          ..add(TextSpan(text: text.substring(at, key.start)))
          ..add(
            const WidgetSpan(
              alignment: PlaceholderAlignment.middle,
              child: Padding(
                padding: EdgeInsets.only(right: WsMetrics.space1),
                child: SecuredKeyIcon(),
              ),
            ),
          )
          ..add(
            TextSpan(
              text: key.name,
              style: const TextStyle(fontWeight: WsMetrics.fwMedium),
            ),
          );
        at = key.end;
      }
      spans.add(TextSpan(text: text.substring(at, end)));
    }

    for (final match in _links.allMatches(text)) {
      final url = match[2]!;
      final VoidCallback? open = switch ((
        liquidReference(url)?.page,
        codeReference(url),
        sourceReference(url),
      )) {
        (final page?, _, _) when openPage != null => () => openPage(page),
        (_, final code?, _) when openCode != null => () => openCode(code),
        (_, _, (:final source, :final list, :final tab))
            when openSource != null =>
          () => openSource(source, list, tab),
        _ => null,
      };
      if (open == null) continue;
      before(match.start);
      final tap = TapGestureRecognizer()..onTap = open;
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
    before(text.length);
    return FoundMarks(context)
        .text(TextSpan(children: spans), style: widget.style);
  }
}
