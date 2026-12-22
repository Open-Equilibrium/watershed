import 'package:flutter/services.dart';

typedef ComposerTrigger = ({String sign, String query, int start, int end});

const _scriptPunctuation = r'(?=[　-〿＀-￯،؛؟۔])[\p{P}\p{S}]';
const _amount = r'[0-9][0-9,._]*(?:[kK]|[mMbBtT]n?|[eE][0-9]+)?';

final _pathSeparator = RegExp(r'[/\\]');
final _skill = RegExp(
  '(?:^|(?<=$_scriptPunctuation))\\p{Sc}((?:(?!$_scriptPunctuation)\\S)*)\$',
  unicode: true,
);
final _path = RegExp(
  '(?:^|(?<=$_scriptPunctuation))@((?:(?!$_scriptPunctuation@)\\S)*)\$',
  unicode: true,
);
final _money = RegExp(
  '^\\.?$_amount(?:[-–]\\p{Sc}?(?:$_amount)?)?(?:\\+[A-Za-z]*|%)?'
  r'(?:/(?:[0-9]+(?:\.[0-9]+)?)?[A-Za-z]*)*'
  r'''[.,;:!?)*~"'«“‘‹’”»›…]*$''',
  unicode: true,
);
final _lineReference = RegExp(r'[^:]:\d+(?:-\d+)?[^\w/\\]*$', unicode: true);

ComposerTrigger? composerTriggerAt(TextEditingValue value) {
  final selection = value.selection;
  if (!selection.isValid || !selection.isCollapsed) return null;
  final caret = selection.baseOffset;
  final text = value.text;
  final start = _wordStart(text, caret);
  final word = text.substring(start, caret);
  if (word.startsWith('/')) {
    final end = text.indexOf(RegExp(r'\s'), caret);
    final whole = text.substring(start + 1, end < 0 ? text.length : end);
    return whole.contains(_pathSeparator)
        ? null
        : (sign: '/', query: word.substring(1), start: start, end: caret);
  }
  for (final (sign, pattern, other) in [
    (r'$', _skill, _money),
    ('@', _path, _lineReference),
  ]) {
    final match = pattern.firstMatch(word);
    if (match == null) continue;
    final query = match[1]!;
    return other.hasMatch(query)
        ? null
        : (sign: sign, query: query, start: start + match.start, end: caret);
  }
  return null;
}

int _wordStart(String text, int caret) {
  var start = caret;
  while (start > 0 && text[start - 1].trim().isNotEmpty) {
    start--;
  }
  return start;
}

bool sameTrigger(ComposerTrigger? a, ComposerTrigger? b) =>
    a != null && b != null && a.sign == b.sign && a.start == b.start;

bool atPromptStart(String text, ComposerTrigger trigger) =>
    text.substring(0, trigger.start).trim().isEmpty;

TextEditingValue withTriggerReplaced(
  TextEditingValue value,
  ComposerTrigger trigger,
  String replacement,
) {
  final end =
      replacement.endsWith(' ') && value.text.startsWith(' ', trigger.end)
      ? trigger.end + 1
      : trigger.end;
  return TextEditingValue(
    text: value.text.replaceRange(trigger.start, end, replacement),
    selection: TextSelection.collapsed(
      offset: trigger.start + replacement.length,
    ),
  );
}
