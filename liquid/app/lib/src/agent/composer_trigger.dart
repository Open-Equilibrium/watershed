import 'package:flutter/services.dart';

typedef ComposerTrigger = ({String sign, String query, int start, int end});

const scriptPunctuation = r'(?=[　-〿＀-￯،؛؟۔])[\p{P}\p{S}]';
const _amount = r'[0-9][0-9,._]*(?:[kK]|[mMbBtT]n?|[eE][0-9]+)?';

final _pathSeparator = RegExp(r'[/\\]');
final _skill = RegExp(
  '(?:^|(?<=$scriptPunctuation))\\p{Sc}((?:(?!$scriptPunctuation)\\S)*)\$',
  unicode: true,
);
final _path = RegExp(
  '(?:^|(?<=$scriptPunctuation))@((?:(?!$scriptPunctuation@)\\S)*)\$',
  unicode: true,
);
final _money = RegExp(
  '^\\.?$_amount(?:[-–]\\p{Sc}?(?:$_amount)?)?(?:\\+[A-Za-z]*|%)?'
  r'(?:/(?:[0-9]+(?:\.[0-9]+)?)?[A-Za-z]*)*'
  r'''[.,;:!?)*~"'«“‘‹’”»›…]*$''',
  unicode: true,
);
final _lineReference = RegExp(r'[^:]:\d+(?:-\d+)?[^\w/\\]*$', unicode: true);

ComposerTrigger? composerTriggerAt(
  TextEditingValue value, {
  bool prose = false,
}) {
  final selection = value.selection;
  if (!selection.isValid || !selection.isCollapsed) return null;
  final caret = selection.baseOffset;
  final text = value.text;
  if (prose) {
    for (var i = caret - 1; i >= 0 && i >= caret - 100; i--) {
      final ch = text[i];
      if (ch == '\n' || ch == '\uFFFC') break;
      if (ch != '@') continue;
      if (i > 0 &&
          text[i - 1].trim().isNotEmpty &&
          (!'([{"“‘«\'.,;:!?)]}”’»'.contains(text[i - 1]) ||
              text.substring(_wordStart(text, i), i).contains('://'))) {
        return null;
      }
      if (i + 1 < caret &&
          (text[i + 1].trim().isEmpty ||
              '.,;:!?)]}”’»'.contains(text[caret - 1]))) {
        return null;
      }
      return (
        sign: '@',
        query: text.substring(i + 1, caret),
        start: i,
        end: caret,
      );
    }
    return null;
  }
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
    selection: .collapsed(offset: trigger.start + replacement.length),
  );
}
