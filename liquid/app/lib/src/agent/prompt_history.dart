import 'package:flutter/widgets.dart';

import '../editing/line_field.dart';
import '../session/chat_items.dart';
import 'composer_attachments.dart';

class PromptHistory() {
  ({int item, String prompt})? _at;
  var _isAtOldest = false;

  bool get isAtOldest => _isAtOldest;

  String? step(
    List<ItemView> items, {
    required bool back,
    required String typed,
  }) {
    _isAtOldest = false;
    final prompts = _promptsOf(items);
    final at = _at?.prompt == typed ? _at : null;
    var index = -1;
    if (at != null) {
      index = prompts.indexWhere((entry) => entry.item == at.item);
      if (index < 0) {
        index = prompts.lastIndexWhere((entry) => entry.prompt == at.prompt);
      }
    }
    if (index < 0 && (typed.isNotEmpty || !back)) return null;
    final next = back ? (index < 0 ? prompts.length : index) - 1 : index + 1;
    if (next < 0) {
      _isAtOldest = true;
      return null;
    }
    _at = next < prompts.length ? prompts[next] : null;
    return _at?.prompt ?? '';
  }

  static List<({int item, String prompt})> _promptsOf(List<ItemView> items) {
    final prompts = <({int item, String prompt})>[];
    for (final item in items) {
      if (item.kind != .userMessage ||
          item.routine != null ||
          item.opening != .none) {
        continue;
      }
      final prompt = item.text.value.trim();
      if (prompt.isEmpty || prompt == attachmentOnlyPrompt) continue;
      if (prompts.lastOrNull?.prompt == prompt) prompts.removeLast();
      prompts.add((item: item.id, prompt: prompt));
    }
    return prompts;
  }
}

bool caretOnEdgeLine(FocusNode? field, {required bool first}) {
  if (LineFieldState.of(field?.context) case final lines?) {
    return lines.caretOnEdgeLine(first: first);
  }
  final editor = field?.context?.findAncestorStateOfType<EditableTextState>();
  if (editor == null) return false;
  final selection = editor.textEditingValue.selection;
  if (!selection.isValid || !selection.isCollapsed) return false;
  double line(TextPosition at) =>
      editor.renderEditable.getLocalRectForCaret(at).center.dy;
  final edge = first ? 0 : editor.textEditingValue.text.length;
  return (line(selection.extent) - line(TextPosition(offset: edge))).abs() < 1;
}
