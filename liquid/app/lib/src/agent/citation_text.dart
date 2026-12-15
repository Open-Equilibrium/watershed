import 'dart:async' show unawaited;
import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../controls.dart';
import '../session/assistant_citation.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/inline_math.dart' show hiddenSize;
import 'citation_comment.dart';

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
    final base = style ?? const TextStyle();
    final composing = withComposing && value.isComposingRangeValid
        ? value.composing
        : TextRange.empty;
    final underlined = base.merge(
      const TextStyle(decoration: TextDecoration.underline),
    );
    final hidden = base.copyWith(
      fontSize: hiddenSize,
      color: const Color(0x00000000),
      letterSpacing: 0,
      decoration: TextDecoration.none,
    );
    final children = <InlineSpan>[];
    var at = 0;
    for (final cite in cites) {
      _plainSpans(children, at, cite.start, composing, underlined);
      children
        ..add(
          WidgetSpan(
            alignment: PlaceholderAlignment.middle,
            child: CitationChip(
              cite.citation,
              onEdit: (context) => unawaited(_editComment(context, cite)),
            ),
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
    _plainSpans(children, at, text.length, composing, underlined);
    return TextSpan(style: style, children: children);
  }

  void _plainSpans(
    List<InlineSpan> out,
    int from,
    int to,
    TextRange composing,
    TextStyle underlined,
  ) {
    final cuts = <int>{
      from,
      to,
      if (composing.isValid) composing.start,
      if (composing.isValid) composing.end,
    }.where((at) => at >= from && at <= to).toList()..sort();
    for (var i = 0; i + 1 < cuts.length; i++) {
      final start = cuts[i];
      final end = cuts[i + 1];
      final composed =
          composing.isValid && start >= composing.start && end <= composing.end;
      out.add(
        TextSpan(
          text: text.substring(start, end),
          style: composed ? underlined : null,
        ),
      );
    }
  }

  Future<void> _editComment(
    BuildContext context,
    ({int start, int end, AssistantCitation citation}) cited,
  ) async {
    final comment = await askCitationComment(context, cited.citation.comment);
    if (comment == null) return;
    final next = comment.trim();
    final link = assistantCitationLink(
      cited.citation.withComment(next.isEmpty ? null : next),
    );
    super.value = TextEditingValue(
      text: text.replaceRange(cited.start, cited.end, link),
      selection: TextSelection.collapsed(offset: cited.start + link.length),
    );
  }
}

class CitationChip extends StatelessWidget {
  const CitationChip(this.cite, {super.key, this.onEdit});

  final AssistantCitation cite;
  final void Function(BuildContext context)? onEdit;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final edit = onEdit;
    final chip = Container(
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
          Icon(LucideIcons.quote, size: 12, color: ws.textMuted),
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
    );
    return ConstrainedBox(
      constraints: BoxConstraints(maxWidth: WsMetrics.fsSmall * 16),
      child: edit == null
          ? chip
          : Shortcuts(
              shortcuts: activateKeys,
              child: InkWell(
                borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
                onTap: () => edit(context),
                child: chip,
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
