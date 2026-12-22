import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../editing/line_field.dart';
import '../session/assistant_citation.dart';
import '../session/pasted_keys.dart';
import '../text.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/inline_math.dart' show hiddenSize;
import 'citation_comment.dart';
import 'secured_key.dart';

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
    final tokens = promptTokensIn(text);
    if (tokens.isEmpty) {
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
    for (final (:start, :end, :citation, :secured) in tokens) {
      _plainSpans(children, at, start, composing, underlined);
      children
        ..add(
          WidgetSpan(
            alignment: PlaceholderAlignment.middle,
            child: citation == null
                ? SecuredKeyChip(secured!)
                : chipOf(citation, (_) => end),
          ),
        )
        ..add(
          TextSpan(text: ''.padRight(end - start - 1, '\u00a0'), style: hidden),
        );
      at = end;
    }
    _plainSpans(children, at, text.length, composing, underlined);
    return TextSpan(style: style, children: children);
  }

  CitationChip chipOf(
    AssistantCitation citation,
    int Function(BuildContext chip) end,
  ) => CitationChip(
    citation,
    onOpen: () => onOpen(citation),
    onEdit: (context) => _editComment(context, citation),
    onBack: (context) => _placeCaret(_fieldOf(context), end(context)),
  );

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

List<({int start, int end, AssistantCitation? citation, String? secured})>
promptTokensIn(String text) => [
  for (final cite in assistantCitationsIn(text))
    (start: cite.start, end: cite.end, citation: cite.citation, secured: null),
  for (final key in securedKeysIn(text))
    (start: key.start, end: key.end, citation: null, secured: key.name),
]..sort((a, b) => a.start.compareTo(b.start));

class CitationChip extends StatefulWidget {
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
  State<CitationChip> createState() => _CitationChipState();
}

class _CitationChipState extends State<CitationChip> {
  final _pencil = FocusNode();

  @override
  void dispose() {
    _pencil.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final CitationChip(:cite, onEdit: edit, onBack: back) = widget;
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
        decoration: roundedBox(ws.subtle),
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
                    borderRadius: BorderRadius.circular(WsMetrics.radius),
                    onTap: widget.onOpen,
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
                            style: smallStyle(ws.textMuted),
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
                        borderRadius: BorderRadius.circular(WsMetrics.radius),
                        focusNode: _pencil,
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

bool focusCitationPencil(BuildContext field, String source) {
  var found = false;
  void visit(Element element) {
    if (found) return;
    if (element
        case StatefulElement(
          state: _CitationChipState(:final widget, :final _pencil),
        )
        when assistantCitationLink(widget.cite) == source) {
      _pencil.requestFocus();
      found = true;
    }
    element.visitChildren(visit);
  }

  field.visitChildElements(visit);
  return found;
}

bool replaceDraft(TextEditingController controller, TextEditingValue value) {
  if (controller is! CitationText || controller.text == value.text) {
    return writeText(controller, value);
  }
  controller._replace(value);
  return true;
}

void _editComment(BuildContext context, AssistantCitation citation) {
  final field = _fieldOf(context);
  if (field == null) return;
  askCitationComment(context, citation.comment, (comment) {
    if (!field.state.mounted) return;
    final controller = field.draft();
    final link = assistantCitationLink(citation);
    final cited = assistantCitationsIn(controller.text)
        .where((cite) => assistantCitationLink(cite.citation) == link)
        .firstOrNull;
    if (cited == null) return;
    final next = comment.trim();
    final edited = assistantCitationLink(
      citation.withComment(next.isEmpty ? null : next),
    );
    final caret = cited.start + edited.length;
    replaceDraft(
      controller,
      TextEditingValue(
        text: controller.text.replaceRange(cited.start, cited.end, edited),
        selection: TextSelection.collapsed(offset: caret),
      ),
    );
    _placeCaret(field, caret);
  });
}

typedef _Field = ({
  State state,
  TextEditingController Function() draft,
  VoidCallback focus,
});

_Field? _fieldOf(BuildContext context) {
  final editable = context.findAncestorStateOfType<EditableTextState>();
  if (editable != null) {
    return (
      state: editable,
      draft: () => editable.widget.controller,
      focus: editable.requestKeyboard,
    );
  }
  final lines = context.findAncestorStateOfType<LineFieldState>();
  return lines == null
      ? null
      : (
          state: lines,
          draft: () => lines.widget.controller,
          focus: () => lines.widget.focusNode.requestFocus(),
        );
}

void _placeCaret(_Field? field, int offset) {
  if (field == null || !field.state.mounted) return;
  field.draft().selection = TextSelection.collapsed(offset: offset);
  field.focus();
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
  for (final token in promptTokensIn(old)) {
    if (start < token.end && end > token.start) {
      start = math.min(start, token.start);
      end = math.max(end, token.end);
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

TextRange insertedRange(TextEditingValue before, TextEditingValue next) {
  final edit = _editedAt(before, next) ?? _diffed(before.text, next.text);
  final end = next.text.length - (before.text.length - edit.oldEnd);
  return TextRange(start: edit.from, end: math.max(edit.from, end));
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
  final tokens = promptTokensIn(next.text);
  int settle(int offset) {
    for (final token in tokens) {
      if (offset > token.start && offset < token.end) {
        return offset > before.extentOffset ? token.end : token.start;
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
