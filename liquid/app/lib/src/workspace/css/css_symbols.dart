const emojiFont = 'Apple Color Emoji';
const interfaceFont = 'Hiragino Sans';
const interfaceScale = 0.9234375;

const _serif = {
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

bool tracked(int code) =>
    code >= 0x530 && code < 0x600 ||
    code >= 0x900 && code < 0x980 ||
    code >= 0x10a0 && code < 0x1100;

bool isSymbol(int code) =>
    code >= 0x370 &&
    (_typeds.containsKey(code) || code == 0x3000 || code == 0xfe0f);

String? symbolFont(int code, String family, {required bool system}) => (system
    ? _systems
    : family == 'Courier'
    ? _typeds
    : _serif.contains(family)
    ? _serifs
    : _plains)[code];
