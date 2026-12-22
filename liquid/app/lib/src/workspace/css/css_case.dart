final _longer = {
  for (final word
      in ('ßSS ŉ\u02bcN ǰJ\u030c \u0390\u0399\u0308\u0301 '
              '\u03b0\u03a5\u0308\u0301 \u0587\u0535\u0552 \u1e96H\u0331 '
              '\u1e97T\u0308 \u1e98W\u030a \u1e99Y\u030a \u1e9aA\u02be '
              '\u1f50\u03a5\u0313 \u1f52\u03a5\u0313\u0300 '
              '\u1f54\u03a5\u0313\u0301 \u1f56\u03a5\u0313\u0342 '
              '\u1f80\u1f08\u0399 \u1f81\u1f09\u0399 \u1f82\u1f0a\u0399 '
              '\u1f83\u1f0b\u0399 \u1f84\u1f0c\u0399 \u1f85\u1f0d\u0399 '
              '\u1f86\u1f0e\u0399 \u1f87\u1f0f\u0399 \u1f88\u1f08\u0399 '
              '\u1f89\u1f09\u0399 \u1f8a\u1f0a\u0399 \u1f8b\u1f0b\u0399 '
              '\u1f8c\u1f0c\u0399 \u1f8d\u1f0d\u0399 \u1f8e\u1f0e\u0399 '
              '\u1f8f\u1f0f\u0399 \u1f90\u1f28\u0399 \u1f91\u1f29\u0399 '
              '\u1f92\u1f2a\u0399 \u1f93\u1f2b\u0399 \u1f94\u1f2c\u0399 '
              '\u1f95\u1f2d\u0399 \u1f96\u1f2e\u0399 \u1f97\u1f2f\u0399 '
              '\u1f98\u1f28\u0399 \u1f99\u1f29\u0399 \u1f9a\u1f2a\u0399 '
              '\u1f9b\u1f2b\u0399 \u1f9c\u1f2c\u0399 \u1f9d\u1f2d\u0399 '
              '\u1f9e\u1f2e\u0399 \u1f9f\u1f2f\u0399 \u1fa0\u1f68\u0399 '
              '\u1fa1\u1f69\u0399 \u1fa2\u1f6a\u0399 \u1fa3\u1f6b\u0399 '
              '\u1fa4\u1f6c\u0399 \u1fa5\u1f6d\u0399 \u1fa6\u1f6e\u0399 '
              '\u1fa7\u1f6f\u0399 \u1fa8\u1f68\u0399 \u1fa9\u1f69\u0399 '
              '\u1faa\u1f6a\u0399 \u1fab\u1f6b\u0399 \u1fac\u1f6c\u0399 '
              '\u1fad\u1f6d\u0399 \u1fae\u1f6e\u0399 \u1faf\u1f6f\u0399 '
              '\u1fb2\u1fba\u0399 \u1fb3\u0391\u0399 \u1fb4\u0386\u0399 '
              '\u1fb6\u0391\u0342 \u1fb7\u0391\u0342\u0399 \u1fbc\u0391\u0399 '
              '\u1fc2\u1fca\u0399 \u1fc3\u0397\u0399 \u1fc4\u0389\u0399 '
              '\u1fc6\u0397\u0342 \u1fc7\u0397\u0342\u0399 \u1fcc\u0397\u0399 '
              '\u1fd2\u0399\u0308\u0300 \u1fd3\u0399\u0308\u0301 '
              '\u1fd6\u0399\u0342 \u1fd7\u0399\u0308\u0342 '
              '\u1fe2\u03a5\u0308\u0300 \u1fe3\u03a5\u0308\u0301 '
              '\u1fe4\u03a1\u0313 \u1fe6\u03a5\u0342 \u1fe7\u03a5\u0308\u0342 '
              '\u1ff2\u1ffa\u0399 \u1ff3\u03a9\u0399 \u1ff4\u038f\u0399 '
              '\u1ff6\u03a9\u0342 \u1ff7\u03a9\u0342\u0399 \u1ffc\u03a9\u0399 '
              '\ufb00FF \ufb01FI \ufb02FL \ufb03FFI \ufb04FFL \ufb05ST \ufb06ST '
              '\ufb13\u0544\u0546 \ufb14\u0544\u0535 \ufb15\u0544\u053b '
              '\ufb16\u054e\u0546 \ufb17\u0544\u053d')
          .split(' '))
    word[0]: word.substring(1),
};

const _plain = {
  '\u0386': 'Α',
  '\u0388': 'Ε',
  '\u0389': 'Η',
  '\u038a': 'Ι',
  '\u038c': 'Ο',
  '\u038e': 'Υ',
  '\u038f': 'Ω',
  '\u0399\u0308\u0301': '\u03aa',
  '\u03a5\u0308\u0301': '\u03ab',
};

const _dotted = {'\u0399': '\u03aa', '\u03a5': '\u03ab'};

final _letter = RegExp(r'\p{L}', unicode: true);
final _cased = RegExp(r'[\p{Lu}\p{Ll}\p{Lt}]', unicode: true);
final _within = RegExp(r"[\p{L}\p{M}\p{N}_'\u2019]", unicode: true);
final _apart = RegExp(r'[\p{Ideographic}\u3040-\u30ff]', unicode: true);
final _tones = RegExp(
  "[\u03b1-\u03c9\u0386-\u03ce\u1f00-\u1fff\u0300-\u036f']+",
);

String _speaks(String? language) =>
    language?.split('-').first.toLowerCase() ?? '';

String _upper(String char, String language) => switch ((char, language)) {
  ('i', 'tr' || 'az') => '\u0130',
  _ => _longer[char] ?? char.toUpperCase(),
};

String _greek(String word) {
  if (word == '\u03ae' || word == '\u0389') return '\u0389';
  final out = StringBuffer();
  var toned = false;
  for (final code in word.runes) {
    final char = _upper(String.fromCharCode(code), 'el');
    final plain = _plain[char];
    out.write(toned ? _dotted[char] ?? plain ?? char : plain ?? char);
    toned = plain != null && plain.length == 1 && 'ΑΕΟΥ'.contains(plain);
  }
  return '$out';
}

String inUpper(String text, String? language) {
  final speaks = _speaks(language);
  String each(String text) =>
      [for (final code in text.runes) _upper(String.fromCharCode(code), speaks)]
          .join();
  if (speaks != 'el') return each(text);
  return text.splitMapJoin(
    _tones,
    onMatch: (word) => _greek(word[0]!),
    onNonMatch: each,
  );
}

String inLower(String text, String? language) {
  final turkic = const {'tr', 'az'}.contains(_speaks(language));
  final chars = [for (final code in text.runes) String.fromCharCode(code)];
  bool cased(int at) =>
      at >= 0 && at < chars.length && _cased.hasMatch(chars[at]);
  return [
    for (final (at, char) in chars.indexed)
      switch (char) {
        'I' when turkic => '\u0131',
        '\u0130' => turkic ? 'i' : 'i\u0307',
        '\u03a3' when cased(at - 1) && !cased(at + 1) => '\u03c2',
        _ => char.toLowerCase(),
      },
  ].join();
}

String inTitle(String text, String? language, {String? before}) {
  final speaks = _speaks(language);
  final out = StringBuffer();
  var held = before;
  final chars = [for (final code in text.runes) String.fromCharCode(code)];
  for (var at = 0; at < chars.length; at++) {
    final char = chars[at];
    final starts =
        held == null || !_within.hasMatch(held) || _apart.hasMatch(held);
    if (!starts || !_letter.hasMatch(char)) {
      out.write(char);
    } else if (speaks == 'nl' &&
        char == 'i' &&
        chars.elementAtOrNull(at + 1) == 'j') {
      out.write('IJ');
      at++;
    } else {
      final upper = _upper(char, speaks);
      out.write(
        upper.length > char.length && _longer.containsKey(char)
            ? upper[0] + upper.substring(1).toLowerCase()
            : upper,
      );
    }
    held = chars[at];
  }
  return '$out';
}
