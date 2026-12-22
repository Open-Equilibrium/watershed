import 'package:flutter/widgets.dart';

const _rtlLetters =
    r'\u0590-\u08FF\uFB1D-\uFDFF\uFE70-\uFEFC\u{10800}-\u{10FFF}\u{1E800}-\u{1EFFF}';
final _rtl = RegExp('[$_rtlLetters]', unicode: true);
final _letter = RegExp(r'\p{L}', unicode: true);
final _sentenceEnd = RegExp(
  r'(?<=[.!?؟．！？])(?<!\b(?:e[.．]g|i[.．]e)[.．])[\s\u200B]+|\n+',
  caseSensitive: false,
);
final _wordEnd = RegExp(
  '[\\s\\u200B\\u2013\\u2014]+|(?<=[$_rtlLetters])/(?=[$_rtlLetters])',
  unicode: true,
);

bool hasRightToLeft(String text) => _rtl.hasMatch(text);

TextDirection? _most(
  Iterable<TextDirection?> units, [
  TextDirection? Function()? tie,
]) {
  var (rtl, ltr) = (0, 0);
  TextDirection? first;
  for (final direction in units.nonNulls) {
    first ??= direction;
    direction == TextDirection.rtl ? rtl++ : ltr++;
  }
  if (rtl == ltr) return tie == null ? first : tie();
  return rtl > ltr ? TextDirection.rtl : TextDirection.ltr;
}

TextDirection? _ofWord(String word) {
  final letter = _letter.stringMatch(word);
  if (letter == null) return null;
  return _rtl.hasMatch(letter) ? TextDirection.rtl : TextDirection.ltr;
}

TextDirection? proseDirection(String text) {
  if (!_rtl.hasMatch(text)) {
    return _letter.hasMatch(text) ? TextDirection.ltr : null;
  }
  Iterable<TextDirection?> words(String text) =>
      text.split(_wordEnd).map(_ofWord);
  return _most(
    text.split(_sentenceEnd).map((sentence) => _most(words(sentence))),
    () => _most(words(text)),
  );
}
