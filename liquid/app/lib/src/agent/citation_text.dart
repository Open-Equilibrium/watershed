import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../session/assistant_citation.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/inline_math.dart' show hiddenSize;

class CitationText extends TextEditingController {
  CitationText({super.text});

  CitationText.fromValue(super.value) : super.fromValue();

  @override
  set value(TextEditingValue next) => super.value = _guarded(value, next);

  @override
  TextSpan buildTextSpan({
    required BuildContext context,
    TextStyle? style,
    required bool withComposing,
  }) {
    final cites = assistantCitationsIn(text);
    if (cites.isEmpty) {
      return super.buildTextSpan(
        context: context,
        style: style,
        withComposing: withComposing,
      );
    }
    final hidden = (style ?? const TextStyle()).copyWith(
      fontSize: hiddenSize,
      color: const Color(0x00000000),
      letterSpacing: 0,
      decoration: TextDecoration.none,
    );
    final children = <InlineSpan>[];
    var at = 0;
    for (final cite in cites) {
      if (cite.start > at) {
        children.add(TextSpan(text: text.substring(at, cite.start)));
      }
      children
        ..add(
          WidgetSpan(
            alignment: PlaceholderAlignment.middle,
            child: CitationChip(cite.citation),
          ),
        )
        ..add(
          TextSpan(
            text: ''.padRight(cite.end - cite.start - 1, '\u00a0'),
            style: hidden,
          ),
        );
      at = cite.end;
    }
    if (at < text.length) children.add(TextSpan(text: text.substring(at)));
    return TextSpan(style: style, children: children);
  }
}

class CitationChip extends StatelessWidget {
  const CitationChip(this.cite, {super.key});

  final AssistantCitation cite;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return ConstrainedBox(
      constraints: BoxConstraints(maxWidth: WsMetrics.fsSmall * 16),
      child: Container(
        padding: const EdgeInsets.symmetric(
          horizontal: WsMetrics.space3,
          vertical: WsMetrics.space1,
        ),
        decoration: BoxDecoration(
          color: ws.subtle,
          borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(LucideIcons.textQuote, size: 12, color: ws.textMuted),
            const SizedBox(width: WsMetrics.space2),
            Flexible(
              child: Text(
                cite.label,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  color: ws.textMuted,
                  fontSize: WsMetrics.fsSmall,
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

TextEditingValue _guarded(TextEditingValue before, TextEditingValue next) {
  if (before.text == next.text) return _settled(next, before.selection);
  final old = before.text;
  final text = next.text;
  var from = 0;
  final shared = math.min(old.length, text.length);
  while (from < shared && old.codeUnitAt(from) == text.codeUnitAt(from)) {
    from++;
  }
  var oldEnd = old.length;
  var newEnd = text.length;
  while (oldEnd > from &&
      newEnd > from &&
      old.codeUnitAt(oldEnd - 1) == text.codeUnitAt(newEnd - 1)) {
    oldEnd--;
    newEnd--;
  }
  var start = from;
  var end = oldEnd;
  for (final cite in assistantCitationsIn(old)) {
    if (start < cite.end && end > cite.start) {
      start = math.min(start, cite.start);
      end = math.max(end, cite.end);
    }
  }
  if (start == from && end == oldEnd) return _settled(next, before.selection);
  final inserted = text.substring(from, newEnd);
  return TextEditingValue(
    text: old.substring(0, start) + inserted + old.substring(end),
    selection: TextSelection.collapsed(offset: start + inserted.length),
  );
}

TextEditingValue _settled(TextEditingValue next, TextSelection before) {
  final selection = next.selection;
  if (!selection.isValid) return next;
  final cites = assistantCitationsIn(next.text);
  int settle(int offset) {
    for (final cite in cites) {
      if (offset > cite.start && offset < cite.end) {
        return offset > before.extentOffset ? cite.end : cite.start;
      }
    }
    return offset;
  }

  final base = settle(selection.baseOffset);
  final extent = settle(selection.extentOffset);
  if (base == selection.baseOffset && extent == selection.extentOffset) {
    return next;
  }
  return next.copyWith(
    selection: selection.copyWith(baseOffset: base, extentOffset: extent),
  );
}
