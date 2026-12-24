const pinch = '\u2060';

final _halving = RegExp('[、。，．：；・·　〈-】〔-〛〝-〟（）［］｛｝｟｠]');

const _opens = {
  ...{0x3008, 0x300a, 0x300c, 0x300e, 0x3010, 0x3014, 0x3016, 0x3018, 0x301a},
  ...{0x301d, 0xff08, 0xff3b, 0xff5b, 0xff5f},
};
const _closes = {
  ...{0x3009, 0x300b, 0x300d, 0x300f, 0x3011, 0x3015, 0x3017, 0x3019, 0x301b},
  ...{0x301e, 0x301f, 0xff09, 0xff3d, 0xff5d, 0xff60},
};
const _dots = {0x3001, 0x3002, 0xff0c, 0xff0e};
const _middles = {0xff1a, 0xff1b, 0x30fb, 0xb7, 0x3000};
const _narrowOpens = {0x28, 0x5b, 0x7b, 0x2018, 0x201c};
const _narrowCloses = {0x29, 0x5d, 0x7d, 0x2019, 0x201d};

bool opensWide(int code) => _opens.contains(code);

bool closesWide(int code) => _closes.contains(code);

Set<int> halved(String text) {
  if (text.length < 2 || !_halving.hasMatch(text)) return const {};
  final found = <int>{};
  for (var at = 1; at < text.length; at++) {
    final (before, code) = (text.codeUnitAt(at - 1), text.codeUnitAt(at));
    final ends = _closes.contains(before) || _dots.contains(before);
    if (_opens.contains(code)) {
      if (ends ||
          _opens.contains(before) ||
          _middles.contains(before) ||
          _narrowOpens.contains(before)) {
        found.add(at);
      }
    } else if (ends &&
        (_closes.contains(code) ||
            _dots.contains(code) ||
            _middles.contains(code) ||
            _narrowCloses.contains(code) ||
            code == 0x2060)) {
      found.add(at - 1);
    }
  }
  return found;
}
