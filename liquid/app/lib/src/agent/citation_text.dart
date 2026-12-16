import 'dart:async' show unawaited;
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../session/assistant_citation.dart';
import '../text.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/inline_math.dart' show hiddenSize;
import 'citation_comment.dart';

class CitationText extends TextEditingController {
  CitationText({super.text, required this.onOpen});

  CitationText.fromValue(super.value, {required this.onOpen})
    : super.fromValue();

  final void Function(AssistantCitation citation) onOpen;

  @override
  set value(TextEditingValue next) => super.value = _guarded(value, next);

  void _replace(TextEditingValue next) => super.value = next;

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
              onOpen: () => onOpen(cite.citation),
              onEdit: (context) =>
                  unawaited(_editComment(context, cite.citation)),
              onBack: (context) => _placeCaret(
                this,
                context.findAncestorStateOfType<EditableTextState>(),
                cite.end,
              ),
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
}

class CitationChip extends StatelessWidget {
  const CitationChip(
    this.cite, {
    super.key,
    required this.onOpen,
    this.onEdit,
    this.onBack,
  });

  final AssistantCitation cite;
  final VoidCallback onOpen;
  final void Function(BuildContext context)? onEdit;
  final void Function(BuildContext context)? onBack;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final edit = onEdit;
    final back = onBack;
    final tip = cite.comment == null
        ? 'Add comment to citation'
        : 'Edit citation comment';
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
            Flexible(
              child: Semantics(
                link: true,
                label: 'View cited assistant text: ${cite.label}',
                child: Shortcuts(
                  shortcuts: activateKeys,
                  child: InkWell(
                    borderRadius: BorderRadius.circular(WsMetrics.radiusSm),
                    onTap: onOpen,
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
                  ),
                ),
              ),
            ),
            if (edit != null) ...[
              const SizedBox(width: WsMetrics.space1),
              Focus(
                canRequestFocus: false,
                skipTraversal: true,
                onKeyEvent: (node, event) {
                  if (back == null || !_plainTab(event)) {
                    return KeyEventResult.ignored;
                  }
                  back(context);
                  return KeyEventResult.handled;
                },
                child: Tooltip(
                  message: tip,
                  child: Semantics(
                    button: true,
                    label: tip,
                    child: Shortcuts(
                      shortcuts: activateKeys,
                      child: InkWell(
                        borderRadius: BorderRadius.circular(WsMetrics.radiusSm),
                        onTap: () => edit(context),
                        child: Icon(
                          LucideIcons.pencil,
                          size: 12,
                          color: ws.textMuted,
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }
}

bool replaceDraft(TextEditingController controller, TextEditingValue value) {
  if (controller is! CitationText || controller.text == value.text) {
    return writeText(controller, value);
  }
  controller._replace(value);
  return true;
}

Future<void> _editComment(
  BuildContext context,
  AssistantCitation citation,
) async {
  final field = context.findAncestorStateOfType<EditableTextState>();
  final comment = await askCitationComment(context, citation.comment);
  if (field == null || !field.mounted) return;
  final controller = field.widget.controller;
  final link = assistantCitationLink(citation);
  final cited = assistantCitationsIn(controller.text)
      .where((cite) => assistantCitationLink(cite.citation) == link)
      .firstOrNull;
  if (cited == null) return;
  var caret = cited.end;
  if (comment != null) {
    final next = comment.trim();
    final edited = assistantCitationLink(
      citation.withComment(next.isEmpty ? null : next),
    );
    caret = cited.start + edited.length;
    replaceDraft(
      controller,
      TextEditingValue(
        text: controller.text.replaceRange(cited.start, cited.end, edited),
        selection: TextSelection.collapsed(offset: caret),
      ),
    );
  }
  _placeCaret(controller, field, caret);
}

void _placeCaret(
  TextEditingController controller,
  EditableTextState? field,
  int offset,
) {
  controller.selection = TextSelection.collapsed(offset: offset);
  if (field != null && field.mounted) field.requestKeyboard();
}

bool _plainTab(KeyEvent event) =>
    event is KeyDownEvent &&
    event.logicalKey == LogicalKeyboardKey.tab &&
    !HardwareKeyboard.instance.isShiftPressed &&
    !HardwareKeyboard.instance.isAltPressed &&
    !HardwareKeyboard.instance.isControlPressed &&
    !HardwareKeyboard.instance.isMetaPressed;

TextEditingValue _guarded(TextEditingValue before, TextEditingValue next) {
  if (before.text == next.text) return _settled(next, before.selection);
  final old = before.text;
  final text = next.text;
  final edit = _editedAt(before, next) ?? _diffed(old, text);
  var start = edit.from;
  var end = edit.oldEnd;
  for (final cite in assistantCitationsIn(old)) {
    if (start < cite.end && end > cite.start) {
      start = math.min(start, cite.start);
      end = math.max(end, cite.end);
    }
  }
  if (start == edit.from && end == edit.oldEnd) {
    return _settled(next, before.selection);
  }
  final inserted = text.substring(
    edit.from,
    text.length - (old.length - edit.oldEnd),
  );
  return TextEditingValue(
    text: old.substring(0, start) + inserted + old.substring(end),
    selection: TextSelection.collapsed(offset: start + inserted.length),
  );
}

({int from, int oldEnd})? _editedAt(
  TextEditingValue before,
  TextEditingValue next,
) {
  final selection = before.selection;
  final caret = next.selection.baseOffset;
  if (!selection.isValid || caret < 0) return null;
  final old = before.text;
  final text = next.text;
  final replaced = (from: selection.start, oldEnd: selection.end);
  final from = math.min(selection.start, caret);
  final removed = (from: from, oldEnd: from + old.length - text.length);
  for (final edit in [replaced, removed]) {
    if (edit.oldEnd < edit.from || edit.oldEnd > old.length) continue;
    final newEnd = text.length - (old.length - edit.oldEnd);
    if (newEnd >= edit.from &&
        text.startsWith(old.substring(0, edit.from)) &&
        text.endsWith(old.substring(edit.oldEnd))) {
      return edit;
    }
  }
  return null;
}

({int from, int oldEnd}) _diffed(String old, String text) {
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
  return (from: from, oldEnd: oldEnd);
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
