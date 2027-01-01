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
final _entity = RegExp(r'&(#\d+|#[xX][0-9a-fA-F]+|[a-zA-Z]+);');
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
const _names = {
  'amp': '&',
  'lt': '<',
  'gt': '>',
  'quot': '"',
  'apos': "'",
  'nbsp': '\u00a0',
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
