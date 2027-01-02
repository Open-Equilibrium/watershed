part 'pasted_html/page_markdown.dart';

final _token = RegExp(
  r'<!--.*?-->|<![dD][oO][cC][tT][yY][pP][eE][^>]*>|<(/?)([a-zA-Z][\w:-]*)((?:"[^"]*"|'
  "'[^']*'"
  r'''|[^>"'])*)>|[^<]+|<''',
  dotAll: true,
);
final _attribute = RegExp(
  r'''([\w:-]+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+)))?''',
);
final _entity = RegExp(r'&(#\d+|#[xX][0-9a-fA-F]+|[a-zA-Z][a-zA-Z0-9]+);');
final _hidden = RegExp(
  r'display\s*:\s*none|visibility\s*:\s*(?:hidden|collapse)',
);
final _address = RegExp(r'^(?:https?://|mailto:)', caseSensitive: false);
final _web = RegExp(r'^https?://\S+$', caseSensitive: false);
final _webEnd = RegExp(r'''[?!.,:*_~';)]+$''');
final _webRest = RegExp(r'^[^\s</]*/?');
final _listMarker = RegExp(r'(?:\d{1,9}[.)]|[•◦▪‣·*+-])(?=\s)');
final _visible = RegExp(r'\S', unicode: true);
final _markers = RegExp(
  r'\\(?=[!-/:-@\[-`{-~\n]|$)|[`\[\]]|<(?=[A-Za-z/!?])|&(?=#?[A-Za-z0-9]+;)|\*+|_+|~{2,}',
);
const _void = {'br', 'hr', 'img', 'input', 'link', 'meta', 'wbr', 'col'};
final _names = {
  for (final pair
      in ('nbsp\u00a0 iexcl¡ cent¢ pound£ curren¤ yen¥ brvbar¦ sect§ uml¨ copy© ordfª '
              'laquo« not¬ shy\u00ad reg® macr¯ deg° plusmn± sup2² sup3³ acute´ microµ '
              'para¶ middot· cedil¸ sup1¹ ordmº raquo» frac14¼ frac12½ frac34¾ '
              'iquest¿ AgraveÀ AacuteÁ AcircÂ AtildeÃ AumlÄ AringÅ AEligÆ CcedilÇ '
              'EgraveÈ EacuteÉ EcircÊ EumlË IgraveÌ IacuteÍ IcircÎ IumlÏ ETHÐ '
              'NtildeÑ OgraveÒ OacuteÓ OcircÔ OtildeÕ OumlÖ times× OslashØ UgraveÙ '
              'UacuteÚ UcircÛ UumlÜ YacuteÝ THORNÞ szligß agraveà aacuteá acircâ '
              'atildeã aumlä aringå aeligæ ccedilç egraveè eacuteé ecircê eumlë '
              'igraveì iacuteí icircî iumlï ethð ntildeñ ograveò oacuteó ocircô '
              'otildeõ oumlö divide÷ oslashø ugraveù uacuteú ucircû uumlü yacuteý '
              'thornþ yumlÿ OEligŒ oeligœ ScaronŠ scaronš YumlŸ fnofƒ circˆ tilde˜ '
              'AlphaΑ BetaΒ GammaΓ DeltaΔ EpsilonΕ ZetaΖ EtaΗ ThetaΘ IotaΙ KappaΚ '
              'LambdaΛ MuΜ NuΝ XiΞ OmicronΟ PiΠ RhoΡ SigmaΣ TauΤ UpsilonΥ PhiΦ ChiΧ '
              'PsiΨ OmegaΩ alphaα betaβ gammaγ deltaδ epsilonε zetaζ etaη thetaθ '
              'iotaι kappaκ lambdaλ muμ nuν xiξ omicronο piπ rhoρ sigmafς sigmaσ '
              'tauτ upsilonυ phiφ chiχ psiψ omegaω thetasymϑ upsihϒ pivϖ ensp\u2002 emsp\u2003 '
              'thinsp\u2009 zwnj\u200c zwj\u200d lrm\u200e rlm\u200f ndash– mdash— lsquo‘ rsquo’ sbquo‚ '
              'ldquo“ rdquo” bdquo„ dagger† Dagger‡ bull• hellip… permil‰ prime′ '
              'Prime″ lsaquo‹ rsaquo› oline‾ frasl⁄ euro€ imageℑ weierp℘ realℜ '
              'trade™ alefsymℵ larr← uarr↑ rarr→ darr↓ harr↔ crarr↵ lArr⇐ uArr⇑ '
              'rArr⇒ dArr⇓ hArr⇔ forall∀ part∂ exist∃ empty∅ nabla∇ isin∈ notin∉ ni∋ '
              'prod∏ sum∑ minus− lowast∗ radic√ prop∝ infin∞ ang∠ and∧ or∨ cap∩ cup∪ '
              'int∫ there4∴ sim∼ cong≅ asymp≈ ne≠ equiv≡ le≤ ge≥ sub⊂ sup⊃ nsub⊄ '
              'sube⊆ supe⊇ oplus⊕ otimes⊗ perp⊥ sdot⋅ lceil⌈ rceil⌉ lfloor⌊ rfloor⌋ '
              'lang〈 rang〉 loz◊ spades♠ clubs♣ hearts♥ diams♦')
          .split(' '))
    pair.substring(0, pair.length - 1): pair[pair.length - 1],
  'amp': '&',
  'lt': '<',
  'gt': '>',
  'quot': '"',
  'apos': "'",
};

typedef _Open = ({
  String name,
  bool hidden,
  bool code,
  Object? item,
  String? link,
});

class _Text(final String? link, final Object? item) {
  final text = StringBuffer();
}

String withPastedLinks(String plain, String? html) {
  if (html == null || plain.isEmpty) return plain;
  final texts = _textsOf(html);
  if (texts.every((text) => text.link == null)) return plain;
  final marked = <Object>{};
  final out = StringBuffer();
  var copied = 0;
  var at = 0;
  for (final part in texts) {
    int? start;
    var end = 0;
    for (final char in _visible.allMatches(part.text.toString())) {
      var found = _visible.allMatches(plain, at).firstOrNull;
      final item = part.item;
      if (found != null &&
          found[0] != char[0] &&
          item != null &&
          !marked.contains(item)) {
        final marker = _listMarker.matchAsPrefix(plain, found.start);
        if (marker != null) {
          found = _visible.allMatches(plain, marker.end).firstOrNull;
        }
      }
      if (item != null) marked.add(item);
      if (found == null || found[0] != char[0]) return plain;
      start ??= found.start;
      at = end = found.end;
    }
    final link = part.link;
    if (link == null || start == null) continue;
    final label = plain.substring(start, end);
    if (_linksItself(label, link, plain.substring(end))) continue;
    out
      ..write(
        plain
            .substring(copied, start)
            .replaceFirstMapped(
              RegExp(r'(?<!\\)((?:\\\\)*)([!\\])$'),
              (match) => '${match[1]}\\${match[2]}',
            ),
      )
      ..write(
        label.replaceAllMapped(
          RegExp(r'\S(?:[^\n]*\S)?'),
          (line) => _link(line[0]!, link),
        ),
      );
    copied = end;
  }
  if (copied == 0 || _visible.allMatches(plain, at).isNotEmpty) return plain;
  out.write(plain.substring(copied));
  return out.toString();
}

List<_Text> _textsOf(String html) {
  final texts = <_Text>[];
  final open = <_Open>[];
  for (final token in _token.allMatches(html)) {
    final source = token[0]!;
    final name = token[2]?.toLowerCase();
    if (source.startsWith('<!')) continue;
    if (name == null) {
      final top = open.lastOrNull;
      if (top != null && top.hidden) continue;
      final link = top?.link;
      if (link == null || texts.isEmpty || texts.last.link != link) {
        texts.add(_Text(link, top?.item));
      }
      texts.last.text.write(_decoded(source));
      continue;
    }
    if (token[1]!.isNotEmpty) {
      final at = open.lastIndexWhere((tag) => tag.name == name);
      if (at >= 0) open.removeRange(at, open.length);
      if (name == 'a') texts.add(_Text(null, open.lastOrNull?.item));
      continue;
    }
    if (_void.contains(name) || source.endsWith('/>')) continue;
    final attributes = _attributes(token);
    final above = open.lastOrNull;
    final code = (above?.code ?? false) || name == 'pre' || name == 'code';
    open.add((
      name: name,
      hidden:
          (above?.hidden ?? false) ||
          name == 'script' ||
          name == 'style' ||
          attributes.containsKey('hidden') ||
          _hidden.hasMatch(attributes['style'] ?? ''),
      code: code,
      item: name == 'li' ? Object() : above?.item,
      link: name == 'a' && !code ? _addressOf(attributes['href']) : above?.link,
    ));
  }
  return texts;
}

String? _addressOf(String? href) {
  final address = href?.trim() ?? '';
  if (!_address.hasMatch(address)) return null;
  if (!_web.hasMatch(address)) return address;
  final uri = Uri.tryParse(address);
  if (uri == null) return null;
  return uri.hasAuthority && uri.path.isEmpty
      ? uri.replace(path: '/').toString()
      : uri.toString();
}

bool _linksItself(String label, String link, String rest) {
  if (!_web.hasMatch(link)) return label == link;
  if (!_web.hasMatch(label) || _webEnd.hasMatch(label)) return false;
  final read = '$label${_webRest.stringMatch(rest)}'.replaceFirst(_webEnd, '');
  return read == label && _addressOf(label) == link;
}

String _link(String label, String link) {
  final text = label.replaceAllMapped(
    _markers,
    (match) => [for (final char in match[0]!.split('')) '\\$char'].join(),
  );
  return '[$text](${_destination(link)})';
}

String _destination(String link) => link
    .replaceAll(' ', '%20')
    .replaceAllMapped(RegExp(r'[\\()]'), (match) => '\\${match[0]}')
    .replaceAll('&', '&amp;');

String _decoded(String text) => text.replaceAllMapped(_entity, (match) {
  final name = match[1]!;
  if (!name.startsWith('#')) return _names[name] ?? match[0]!;
  final hex = name.startsWith(RegExp('#[xX]'));
  final code = int.tryParse(name.substring(hex ? 2 : 1), radix: hex ? 16 : 10);
  return code == null || code > 0x10FFFF || code == 0
      ? match[0]!
      : .fromCharCode(code);
});

Map<String, String> _attributes(RegExpMatch token) => {
  for (final attribute in _attribute.allMatches(token[3]!))
    attribute[1]!.toLowerCase(): _decoded(
      attribute[2] ?? attribute[3] ?? attribute[4] ?? '',
    ),
};
