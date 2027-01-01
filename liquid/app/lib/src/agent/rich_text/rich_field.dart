import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../editing/line_field.dart';
import '../../editing/line_history.dart';
import '../../pasted_html.dart';
import '../../spelling/spelling.dart';
import '../../shortcuts/keymap.dart';
import '../../workspace/paste.dart';
import '../citation_text.dart';
import '../prompt_formatter.dart';
import 'inline_markdown.dart';
import 'rich_draft.dart';
import 'rich_look.dart';

part 'rich_paste.dart';

class const RichField({
  super.key,
  required final TextEditingController controller,
  required final FocusNode focusNode,
  required final PromptFormatter keys,
  required final LineHistory history,
  required final ChipBuilder chip,
  final Object? chipsFrom,
  required final bool Function(String name) isSkill,
  required final TextStyle style,
  final String? hint,
  final int minLines = 1,
}) extends StatefulWidget {
  @override
  State<RichField> createState() => RichFieldState();
}

class RichFieldState() extends State<RichField> {
  final _view = GlobalKey<LineFieldState>();
  final _draft = RichDraft();
  late final _look = RichLook(_draft, changed: _redraw);
  late final _actions = <Type, Action<Intent>>{
    for (final edits in [
      _RichEdit<DeleteCharacterIntent>(this),
      _RichEdit<DeleteToNextWordBoundaryIntent>(this),
      _RichEdit<DeleteToLineBreakIntent>(this),
    ])
      edits.intentType: edits,
    PasteTextIntent: CallbackAction<PasteTextIntent>(
      onInvoke: (intent) => _paste(intent.cause),
    ),
  };

  LineFieldState? get _field => _view.currentState;

  void _redraw() {
    if (mounted) setState(() {});
  }

  @override
  void initState() {
    super.initState();
    _draft.isSkill = widget.isSkill;
    _draft.addListener(_redraw);
    widget.controller.addListener(_moved);
    widget.focusNode.addListener(_moved);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _look.restyled();
  }

  @override
  void didUpdateWidget(RichField oldWidget) {
    super.didUpdateWidget(oldWidget);
    _draft.isSkill = widget.isSkill;
    if (oldWidget.style != widget.style ||
        oldWidget.chipsFrom != widget.chipsFrom) {
      _look.restyled();
    }
    if (oldWidget.controller != widget.controller) {
      oldWidget.controller.removeListener(_moved);
      widget.controller.addListener(_moved);
    }
    if (oldWidget.focusNode != widget.focusNode) {
      oldWidget.focusNode.removeListener(_moved);
      widget.focusNode.addListener(_moved);
    }
  }

  @override
  void dispose() {
    widget.controller.removeListener(_moved);
    widget.focusNode.removeListener(_moved);
    _look.dispose();
    _draft.dispose();
    super.dispose();
  }

  void _moved() {
    final TextEditingValue(:text, :selection) = widget.controller.value;
    if (text != _draft.lines.text) return;
    _draft.caretAt(
      widget.focusNode.hasFocus && selection.isValid
          ? _draft.lines.lineAt(selection.extentOffset)
          : null,
    );
  }

  void _write(TextEditingValue value, SelectionChangedCause cause) {
    final field = _field;
    if (field == null || value == field.value) return;
    field.userUpdate(value, cause, asIs: true);
  }

  bool caretOnEdgeLine({required bool first}) =>
      _field?.caretOnEdgeLine(first: first) ?? false;

  bool key(KeyEvent event) {
    final field = _field;
    if (field == null || event is KeyUpEvent) return false;
    final value = field.value;
    if (value.composing.isValid && !value.composing.isCollapsed) return false;
    final keys = HardwareKeyboard.instance;
    final bare =
        !keys.isMetaPressed && !keys.isControlPressed && !keys.isAltPressed;
    TextEditingValue? next;
    var alone = false;
    if (bare && event.logicalKey == .tab) {
      if (keys.isShiftPressed && _toComment(value)) return true;
      next = _draft.indented(value, back: keys.isShiftPressed);
    } else if (bare && !keys.isShiftPressed && event.logicalKey == .arrowDown) {
      if (value.selection.isValid && caretOnEdgeLine(first: false)) {
        next = _draft.below(value);
      }
    } else if (_markOf(event) case final mark?) {
      next = _draft.toggled(value, mark);
      alone = true;
    }
    if (next == null) return false;
    void write() => _write(next!, .keyboard);
    alone ? field.history.single(write) : write();
    return true;
  }

  bool _toComment(TextEditingValue value) {
    final caret = value.selection;
    if (!caret.isValid || !caret.isCollapsed) return false;
    final lines = _draft.lines;
    final line = lines.lineAt(caret.extentOffset);
    final start = lines.startOf(line);
    final column = caret.extentOffset - start;
    final chip = _draft
        .chipsOf(line)
        .where(
          (chip) =>
              chip.kind == .citation &&
              (chip.end == column ||
                  chip.end + 1 == column &&
                      caret.extentOffset == lines.endOf(line) &&
                      lines.shown(line)[chip.end] == ' '),
        )
        .firstOrNull;
    if (chip == null) return false;
    final source = lines.shown(line).substring(chip.start, chip.end);
    return focusCitationPencil(_view.currentContext!, source);
  }

  InlineMark? _markOf(KeyEvent event) {
    final keys = HardwareKeyboard.instance;
    if (event is! KeyDownEvent ||
        !keys.isLeadPressed ||
        keys.isOtherLeadPressed ||
        keys.isAltPressed) {
      return null;
    }
    final shift = keys.isShiftPressed;
    final mark = switch (event.logicalKey) {
      .keyB => InlineMark.bold,
      .keyI => InlineMark.italic,
      .keyE when !shift => InlineMark.code,
      .keyS when shift => InlineMark.strike,
      _ => null,
    };
    if (mark == null) return null;
    final selection = widget.controller.selection;
    if (mark == InlineMark.bold && !shift && !selection.isCollapsed) {
      return mark;
    }
    final shortcuts = Keymap.of(context);
    final taken = Command.values.any(
      (command) =>
          (command.area == Area.app || command.area == Area.input) &&
          shortcuts
              .bindings(command)
              .any((bound) => bound.activator.accepts(event, keys)),
    );
    return taken ? null : mark;
  }

  @override
  Widget build(BuildContext context) => Actions(
    actions: _actions,
    child: ListenableBuilder(
      listenable: widget.controller,
      builder: (context, _) {
        _look.prepare(
          context,
          style: Theme.of(context).textTheme.bodyLarge!.merge(widget.style),
          value: widget.controller.value,
          chip: widget.chip,
        );
        return Spelling(
          text: widget.controller,
          focus: widget.focusNode,
          lines: _view,
          exclude: (line) => [
            if (_draft.kinds[line].inCode)
              TextRange(start: 0, end: _draft.lines.raw(line).length)
            else
              for (final chip in _draft.chipsOf(line))
                TextRange(start: chip.start, end: chip.end),
          ],
          builder: (spelling) => LineField(
            marks: spelling.marks,
            onMenu: spelling.show,
            key: _view,
            controller: widget.controller,
            focusNode: widget.focusNode,
            style: widget.style,
            inputWindow: null,
            minLines: widget.minLines,
            history: widget.history,
            inputFormatters: [widget.keys, _draft],
            look: _look.of,
            onLines: _draft.follow,
            hint: widget.hint,
            label: widget.hint,
          ),
        );
      },
    ),
  );
}

class _RichEdit<T extends DirectionalTextEditingIntent>(
  final RichFieldState field,
) extends Action<T> {
  @override
  Object? invoke(T intent) {
    final value = field._field?.value;
    final composing =
        value == null ||
        value.composing.isValid && !value.composing.isCollapsed ||
        !value.selection.isValid;
    final next = composing
        ? null
        : intent.forward
        ? field._draft.deleted(value)
        : field._draft.backspaced(value);
    if (next == null) return callingAction?.invoke(intent);
    field._write(next, .keyboard);
    return null;
  }
}
