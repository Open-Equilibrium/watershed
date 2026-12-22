const emojiFont = 'Apple Color Emoji';
const interfaceFont = 'Hiragino Sans';
const interfaceScale = 0.9234375;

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
final _typeds = {
  ..._plains,
  for (final code in _typed.runes) code: 'Menlo',
  for (final code in _typedGreek.runes) code: 'Times',
};
final _plains = _sorted(_plain);
final _serifs = _sorted(_footed);

const indian = 'SF India';

String? tracksOf(int code) => switch (code) {
  >= 0x300 && < 0x600 || >= 0x10a0 && < 0x1100 => '',
  >= 0x1e00 && < 0x2000 => '',
  >= 0x900 && < 0xb80 || >= 0xc00 && < 0xd00 => indian,
  _ => null,
};

bool isLeading(int code) => const {
  ...{0x93f, 0x9bf, 0x9c7, 0x9c8, 0x9cb, 0x9cc, 0xa3f, 0xabf},
  ...{0xb47, 0xb48, 0xb4b, 0xb4c},
}.contains(code);

bool isCursive(int code) =>
    code >= 0x600 && code < 0x8a0 ||
    code >= 0xfb50 && code < 0xfe00 ||
    code >= 0xfe70 && code < 0xff00;

bool isSymbol(int code) =>
    code >= 0x370 &&
    (_typeds.containsKey(code) || code == 0x3000 || code == 0xfe0f);

String? symbolFont(int code, String family, {required bool system}) => (system
    ? _systems
    : family == 'Courier'
    ? _typeds
    : serifFonts.contains(family)
    ? _serifs
    : _plains)[code];
