const _space = 0x20;
final _opening = '([{（［｛「『【〈《〔〖｟'.runes.toSet();
final _glue = '"\'“”‘’«»‹›\u00a0\u202f\u2007\u2011\u2060\ufeff\u00ad'.runes
    .toSet();
final _closing = '!),./:;?]}|，、。．！？：；）］｝」』】〉》〕〗｠…‥–‐-\u2009\u200a\u2002\u2003'
    .runes
    .toSet();
final _afterQuestion = '!"\'),./:;?]}'.runes.toSet();
final _afterHyphen = r'!$),./:;?]}'.runes.toSet();
final _brackets = '(<[{'.runes.toSet();
final _beforeBracket = r'!"#%&)*+,.:;=>\]|}~'.runes.toSet();
final _currency = r'$€£¥−+\№'.runes.toSet();
final _percent = '%°‰¢％￠'.runes.toSet();
final _wideStops = '，、。．！？：；）］｝」』】〉》〕〗｠…‥\u2009\u200a\u2002\u2003'.runes
    .toSet();

final _nonstarters = 'ゝゞヽヾ々〻゛゜・･〜‼⁇⁈⁉ﾞﾟ'.runes.toSet();
final _small = 'ぁぃぅぇぉっゃゅょゎゕゖァィゥェォッャュョヮヵヶーㇰㇱㇲㇳㇴㇵㇶㇷㇸㇹㇺㇻㇼㇽㇾㇿｧｨｩｪｫｬｭｮｯｰ'.runes
    .toSet();

bool isBlank(int char) => char == _space || char == 0x09;

bool _wide(int char) =>
    char == 0xfffc ||
    char >= 0x2e80 && char <= 0xa4cf ||
    char >= 0xac00 && char <= 0xd7a3 ||
    char >= 0xf900 && char <= 0xfaff ||
    char >= 0xff01 && char <= 0xff60 ||
    char >= 0x1f000 && char <= 0x1faff ||
    char >= 0x20000 && char <= 0x3fffd ||
    char >= 0x2600 && char <= 0x2604 ||
    char >= 0x2614 && char <= 0x2618;

bool _joins(int char) =>
    char == 0x200d ||
    char >= 0xfe00 && char <= 0xfe0f ||
    char >= 0x0300 && char <= 0x036f ||
    char >= 0x1f3fb && char <= 0x1f3ff ||
    char >= 0x20d0 && char <= 0x20ff;

bool _tag(int char) => char >= 0x1f1e6 && char <= 0x1f1ff;

final _spoken = RegExp(r'[\p{L}\p{N}\p{M}]', unicode: true);

bool _letters(int char) => _spoken.hasMatch(String.fromCharCode(char));

bool breaksBetween(
  int before,
  int after, {
  int? earlier,
  bool all = false,
  bool keep = false,
  bool strict = false,
}) {
  if (before == 0x200b) return true;
  if (isBlank(before)) return !isBlank(after);
  if (isBlank(after) || after == 0x200b) return false;
  if (_joins(after) || before == 0x200d) return false;
  if (_tag(before) && _tag(after)) return false;
  if (!all && before < 0x7f && after < 0x7f) {
    return _ascii(before, after, earlier);
  }
  if (_glue.contains(before) || _glue.contains(after)) return false;
  if (_opening.contains(before) || _closing.contains(after)) return false;
  if (!all && _nonstarters.contains(after)) return false;
  if (strict && _small.contains(after)) return false;
  if (keep && _letters(before) && _letters(after)) return false;
  if (before == 0x2014) return after != 0x2014;
  if (after == 0x2014) return true;
  if (_currency.contains(before)) return _opening.contains(after);
  if (_wideStops.contains(before)) return true;
  if (before == 0x2013 || before == 0x2010) {
    final first = earlier == null || isBlank(earlier);
    return !first || _wide(after);
  }
  if (_percent.contains(after)) return false;
  if (all || _wide(before)) return true;
  if (after < 0x7f) return false;
  return _wide(after) || _opening.contains(after);
}

bool _digit(int char) => char >= 0x30 && char <= 0x39;

bool _letter(int char) => (char | 0x20) >= 0x61 && (char | 0x20) <= 0x7a;

bool _ascii(int before, int after, int? earlier) {
  if (before == 0x3f) return !_afterQuestion.contains(after);
  if (before == 0x2d && _digit(after)) {
    return earlier != null && (_digit(earlier) || _letter(earlier));
  }
  if (before == 0x2d) return !_afterHyphen.contains(after);
  return _brackets.contains(after) && _beforeBracket.contains(before);
}
