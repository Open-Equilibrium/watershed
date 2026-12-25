const emojiFont = 'Apple Color Emoji';
const interfaceFont = 'Hiragino Sans';
const interfaceScale = 0.9234375;
const koreanTallness = 1.2;

final _wide = RegExp('^(Hiragino|Yu|PingFang|Songti|Heiti|Kaiti|ST)');

bool isWide(String family) =>
    family != 'STIX Two Math' && _wide.hasMatch(family);

const serifFonts = {
  'Times',
  'Times New Roman',
  'Georgia',
  'Palatino',
  'Baskerville',
  'Didot',
  'Hoefler Text',
  'Cochin',
  'Charter',
  'Big Caslon',
  'Bodoni 72',
  'Iowan Old Style',
  'Rockwell',
  'American Typewriter',
};

bool isHangul(int code) =>
    code >= 0x1100 && code < 0x1200 ||
    code >= 0x3130 && code < 0x3190 ||
    code >= 0xac00 && code < 0xd7b0;

const _always = {
  'Menlo': '⌨☄☘☠☢☣☦☪☮☸♟♾⚒⚔⚕⚖⚗⚙⚛⚜⚰⚱✉',
  'STIX Two Math': '⏭⏮⏯⏱⏲⏸⏹⏺⛈⛏⛑⛓⛩⛰⛱⛴⛷⛸',
  'Zapf Dingbats': '✂✏✒✔✖✝✡✳✴❄❇❣❤➡',
  'Apple Symbols': 'ℹ⚧',
};

const _system = {
  'Helvetica Neue': '‼⁉☹',
  'Apple SD Gothic Neo': '↕☯',
  'Lucida Grande': '↩↪',
  'Hiragino Sans': '▪▫◻◼☀☁☂☃☎♨♻♀♂⬅⬆⬇〰〽🈂🈷\u3000',
  'Helvetica': '☺',
};

const _plain = {
  'Hiragino Sans': '↔♠♣♥♦↗↙◀⚠Ⓜ⤴⤵🅰🅱🅾🅿◻◼☀☁☂☃☎♨♻♀♂⬅⬆⬇〰〽🈂🈷',
  'Lucida Grande': '↖↘⏏▶↩↪▪▫',
  'Apple Symbols': '☑',
  'Apple SD Gothic Neo': '↕☯',
  'Helvetica Neue': '‼⁉☹',
  'Helvetica': '☺',
  'Menlo': '✈',
};

const _footed = {
  'Times New Roman': '‼↔♠♣♥♦↕▪▫☺♀♂',
  'Lucida Grande': '⁉↖↘⏏▶↩↪',
  'Hiragino Mincho ProN': '↗↙◀⚠Ⓜ⤴⤵🅰🅱🅾🅿◻◼☀☁☂☃☎♨♻⬅⬆⬇〰〽🈂🈷',
  'Apple Symbols': '☑',
  'AppleMyungjo': '☯',
  'Helvetica': '☹',
  'Menlo': '✈',
};

const _texted = {
  'Apple Symbols': '⌚⌛◽◾☔☕♈♉♊♋♌♍♎♏♐♑♒♓♿⚓⚡⚪⚫🀄🃏',
  'STIX Two Math': '⏩⏪⏫⏬⏰⏳⚽⚾⛄⛅⛎⛔⛪⛲⛳⛵⛹⛺⛽⬛⬜⭐',
  'PingFang SC': '🈚🈯🈲🈳🈴🈵🈶🈸🈹🈺🉐🉑',
  'Hiragino Mincho ProN': '☝',
};

const _mayBeEmoji = r'\p{Emoji}';
const _isEmoji = r'\p{Emoji_Presentation}';

enum EmojiWay() {
  text,
  emoji,
  unicode;

  bool takes(int code) => _emoji.hasMatch(.fromCharCode(code));

  bool draws(int code) => switch (this) {
    text => false,
    emoji => takes(code),
    unicode => _shown.hasMatch(.fromCharCode(code)),
  };

  static final _emoji = RegExp(_mayBeEmoji, unicode: true);
  static final _shown = RegExp(_isEmoji, unicode: true);
}

const _typed =
    '↔↕↖↗↘↙↩↪⌨⏏▪▫▶◀◻◼☀☁☂☃☄☎☑☘☠☢☣☦☪☮☯☸☹☺♀♂♟♠♣♥♦♨♻♾⚒⚔⚕⚖⚗⚙⚛⚜⚠⚰⚱✂✈✉✏✒✔✖✝✡✳✴❄❇❣❤';

const _typedGreek =
    '͵ͺ΄ΆΈΉΊΌΎΐΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡΣΤΥΦΧΨΪΫάέήίΰαβγδεζηθικλμνξορςστυφχψωϊϋόύώϲϳ'
    'ⅣⅥⅦⅧⅨⅪⅫⅳⅵⅶⅷⅸⅺⅻ';

Map<int, String> _sorted(Map<String, String> fonts) => {
  for (final MapEntry(:key, :value) in {..._always, ...fonts}.entries)
    for (final code in value.runes) code: key,
  for (final MapEntry(:key, :value) in _always.entries)
    for (final code in value.runes) code: key,
};

final _systems = _sorted(_system);
final _typedNew = {..._plains, for (final code in _typed.runes) code: 'Menlo'};
final _typeds = {
  ..._typedNew,
  for (final code in _typedGreek.runes) code: 'Times',
};
final _plains = _sorted(_plain);
final _texts = _sorted(_texted);
final _serifs = _sorted(_footed);

const missing = '\u0001';
const joiner = '\u200d';

final _mark = RegExp(r'\p{M}', unicode: true);

bool isMark(int code) => _mark.hasMatch(.fromCharCode(code));

bool isCommon(int code) =>
    code >= 0x5d0 && code <= 0x5ea ||
    code >= 0x610 && code < 0x700 ||
    code >= 0x900 && code < 0xe00 ||
    code >= 0x2010 && code < 0x2040 ||
    code >= 0x3000 && code < 0xa000 ||
    code >= 0xac00 && code < 0xd7a4;

typedef Drift = (double, double Function(String letter));

const Drift undrifted = (0, _still);

double _still(String letter) => 0;

const indian = 'SF India';

String? tracksOf(int code) => switch (code) {
  >= 0x300 && < 0x600 || >= 0x10a0 && < 0x1100 => '',
  >= 0x1e00 && < 0x2000 => '',
  >= 0x900 && < 0xb80 || >= 0xc00 && < 0xd00 => indian,
  _ => null,
};

bool isDanda(int code) => code == 0x964 || code == 0x965;

bool leadsWithDanda(String text) {
  final signs = text.runes.where((code) => tracksOf(code) == indian);
  return signs.isNotEmpty &&
      isDanda(signs.first) &&
      signs.skip(1).take(1).any((code) => code < 0x980 && !isDanda(code));
}

double dandaGap(double size) => 0.038 - (size.clamp(17, 28) - 17) * 0.0005;

bool isLeading(int code) => const {
  ...{0x93f, 0x9bf, 0x9c7, 0x9c8, 0x9cb, 0x9cc, 0xa3f, 0xabf},
  ...{0xb47, 0xb48, 0xb4b, 0xb4c},
}.contains(code);

bool isJoined(int code) => code >= 0x300 && code < 0x370;

bool isAccented(int code) => code >= 0x1e00 && code < 0x2000;

bool isPolytonic(int code) => code >= 0x1efa && code < 0x2000;

final _reph = RegExp('^(\u0930\u094d|\u09b0\u09cd|\u0ab0\u0acd|\u0b30\u0b4d).');
final _joinsReph = RegExp(
  '[\u093f\u0940\u0947\u0948\u094b\u094c\u09bf'
  '\u0abf\u0ac0\u0ac7\u0ac8\u0acb\u0acc\u0b3f\u0b48]',
);

final _signed = RegExp('^.[\u093e-\u094c\u09be-\u09cc\u0abe-\u0acc]');

bool isSigned(String letter) => _signed.hasMatch(letter);

bool isReph(String letter) => _reph.hasMatch(letter);

int tracksIn(Iterable<String> letters) =>
    letters.length +
    (letters.first.runes.any(isLeading) ? 1 : 0) +
    letters
        .where((letter) => isReph(letter) && !_joinsReph.hasMatch(letter))
        .length;

bool isCursive(int code) =>
    code >= 0x600 && code < 0x8a0 ||
    code >= 0xfb50 && code < 0xfe00 ||
    code >= 0xfe70 && code < 0xff00;

final _strong = RegExp(r'\p{L}', unicode: true);

const _narrow = 0x202f;

final _latin = RegExp(r'\p{Script=Latin}', unicode: true);

bool isJoining(int code) => code == _narrow || isCursive(code);

List<bool> flowing(String text) {
  final flows = <bool?>[];
  var latin = false;
  int? narrow;
  void settle(bool joins) {
    if (narrow case final from?) {
      flows.fillRange(from, flows.length, joins);
      narrow = null;
    }
  }

  for (final code in text.runes) {
    final letter = String.fromCharCode(code);
    final strong = _strong.hasMatch(letter);
    if (strong) {
      latin = _latin.hasMatch(letter);
      settle(!latin);
    }
    if (code == _narrow && !latin) narrow ??= flows.length;
    final own = isCursive(code)
        ? true
        : strong
        ? false
        : flows.lastOrNull;
    flows.addAll(List.filled(letter.length, own));
  }
  settle(true);
  final first = flows.firstWhere((flow) => flow != null, orElse: () => false)!;
  return [for (final flow in flows) flow ?? first];
}

const _cuts = [30.9, 110.7, 274.3, 400.0, 510.0, 590.0, 700.0, 860.0, 1000.0];

const _cursiveCuts = [
  ...[1.0, 100.8, 267.0, 400.0, 511.1, 622.2, 711.1, 844.4, 1000.0],
];

double cutOf(int code, double weight) => (isCursive(code)
    ? _cursiveCuts
    : _cuts)[((weight / 100).round() - 1).clamp(0, 8)];

bool isSymbol(int code) =>
    code >= 0x370 &&
    (_typeds.containsKey(code) || code == 0x3000 || code == 0xfe0f);

String? symbolFont(
  int code,
  String family, {
  required bool system,
  EmojiWay? way,
}) => (way == .text && _texts.containsKey(code)
    ? _texts
    : system
    ? _systems
    : family == 'Courier'
    ? _typeds
    : family == 'Courier New'
    ? _typedNew
    : serifFonts.contains(family)
    ? _serifs
    : _plains)[code];

bool isSign(int code) => code >= 0x2100 && code < 0x2e00;

final _scripts = [
  RegExp(r'\p{Script=Latin}', unicode: true),
  RegExp(r'\p{Script=Greek}', unicode: true),
  RegExp(r'\p{Script=Cyrillic}', unicode: true),
  RegExp(
    r'\p{Script=Han}|\p{Script=Hiragana}|\p{Script=Katakana}',
    unicode: true,
  ),
  RegExp(r'\p{Script=Hangul}', unicode: true),
  RegExp(r'\p{Script=Arabic}', unicode: true),
  RegExp(r'\p{Script=Hebrew}', unicode: true),
  RegExp(r'\p{Script=Thai}', unicode: true),
  RegExp(r'\p{Script=Devanagari}', unicode: true),
];
const _shownAsEmoji = r'\p{Emoji_Presentation}|\ufe0f';
final _emoji = RegExp(_shownAsEmoji, unicode: true);

bool _isLetter(int code) => !isSign(code);

Iterable<Set<int>> scriptRuns(String text) sync* {
  if (!text.codeUnits.any(isSign)) return;
  var (run, script) = (<int>{}, -1);
  final codes = text.runes.toList();
  for (final (index, code) in codes.indexed) {
    if (code < 0x21) continue;
    final letter = String.fromCharCode(code);
    final own = _scripts.indexWhere((script) => script.hasMatch(letter));
    if (own >= 0 && script >= 0 && own != script) {
      yield run;
      run = {};
    }
    if (own >= 0) script = own;
    final emoji =
        index + 1 < codes.length && codes[index + 1] == 0xfe0f ||
        _emoji.hasMatch(letter);
    if (isSign(code) ? !emoji : code >= 0x300 && !run.any(_isLetter)) {
      run.add(code);
    }
  }
  yield run;
}
