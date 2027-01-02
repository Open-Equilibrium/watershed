import 'dart:convert';
import 'dart:typed_data';

const _tags = {
  'p',
  'h1',
  'h2',
  'h3',
  'h4',
  'h5',
  'h6',
  'div',
  'span',
  'strong',
  'b',
  'em',
  'i',
  'u',
  's',
  'ul',
  'ol',
  'li',
  'blockquote',
  'pre',
  'code',
  'table',
  'thead',
  'tbody',
  'tr',
  'th',
  'td',
  'caption',
  'figure',
  'figcaption',
  'br',
  'hr',
  'sub',
  'sup',
  'dl',
  'dt',
  'dd',
  'img',
  'ruby',
  'rt',
  'rp',
};
const _empty = {'br', 'hr', 'img'};
const _dropped = {
  'script',
  'style',
  'template',
  'iframe',
  'object',
  'embed',
  'noscript',
  'textarea',
  'title',
  'svg',
  'math',
  'select',
  'xmp',
  'noembed',
  'noframes',
  'plaintext',
  'head',
  'frameset',
  'frame',
};
const _numbers = {'colspan', 'rowspan', 'start', 'value'};
final _name = RegExp(r'[A-Za-z][A-Za-z0-9-]*');
final _attribute = RegExp(
  r'''([^\s"'>/=]+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'=<>`]+)))?''',
);
final _entity = RegExp(
  r'&(?:[A-Za-z][A-Za-z0-9]{0,31}|#[0-9]{1,7}|#[xX][0-9A-Fa-f]{1,6});',
);
final _imageData = RegExp(
  r'^data:image/(?:png|jpeg|gif|webp);base64,([A-Za-z0-9+/=\s]+)$',
);
final _dataImages = RegExp(
  r'''src\s*=\s*(?:["']\s*)?data:image/[a-z+]+;base64,([A-Za-z0-9+/=\s]+)''',
  caseSensitive: false,
);

bool isImageBytes(Uint8List bytes) {
  bool starts(List<int> prefix, [int at = 0]) =>
      bytes.length >= at + prefix.length &&
      [for (var i = 0; i < prefix.length; i++) bytes[at + i]].join(',') ==
          prefix.join(',');
  return starts([0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) ||
      starts([0xFF, 0xD8, 0xFF]) ||
      starts(ascii.encode('GIF87a')) ||
      starts(ascii.encode('GIF89a')) ||
      (starts(ascii.encode('RIFF')) && starts(ascii.encode('WEBP'), 8));
}

Uint8List? imageOf(String encoded) {
  try {
    final bytes = base64Decode(encoded.replaceAll(RegExp(r'\s'), ''));
    return isImageBytes(bytes) ? bytes : null;
  } on FormatException {
    return null;
  }
}

bool htmlImagesValid(String html) =>
    _dataImages.allMatches(html).every((match) => imageOf(match[1]!) != null);

String _escape(String text) => text
    .replaceAllMapped(
      RegExp('&'),
      (match) =>
          _entity.matchAsPrefix(text, match.start) == null ? '&amp;' : '&',
    )
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;');

String _quoted(String value) => value
    .replaceAll('&', '&amp;')
    .replaceAll('"', '&quot;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;');

String? _attributes(String tag, String source) {
  final kept = <String>[];
  for (final match in _attribute.allMatches(source)) {
    final name = match[1]!.toLowerCase();
    final value = match[2] ?? match[3] ?? match[4] ?? '';
    if (tag == 'img' && name == 'src') {
      final data = _imageData.firstMatch(value.trim());
      if (data == null || imageOf(data[1]!) == null) return null;
      kept.add('src="${_quoted(value.trim())}"');
    } else if (name == 'alt' && tag == 'img') {
      kept.add('alt="${_quoted(value)}"');
    } else if (_numbers.contains(name) &&
        RegExp(r'^\d{1,4}$').hasMatch(value)) {
      kept.add('$name="$value"');
    }
  }
  if (tag == 'img' && !kept.any((attribute) => attribute.startsWith('src='))) {
    return null;
  }
  return kept.isEmpty ? '' : ' ${kept.join(' ')}';
}

int _tagEnd(String html, int from) {
  String? quote;
  for (var at = from; at < html.length; at++) {
    final character = html[at];
    if (quote != null) {
      if (character == quote) quote = null;
    } else if (character == '"' || character == "'") {
      quote = character;
    } else if (character == '>') {
      return at;
    }
  }
  return html.length;
}

String sanitizeNotebookHtml(String html) {
  final out = StringBuffer();
  final open = <String>[];
  var text = 0;
  var at = 0;
  void flush(int until) {
    if (until > text) out.write(_escape(html.substring(text, until)));
  }

  while (at < html.length) {
    final next = html.indexOf('<', at);
    if (next < 0) break;
    at = next;
    if (html.startsWith('<!--', at)) {
      flush(at);
      final end = html.indexOf('-->', at + 4);
      at = text = end < 0 ? html.length : end + 3;
      continue;
    }
    if (html.startsWith('<!', at) || html.startsWith('<?', at)) {
      flush(at);
      at = text = _tagEnd(html, at) + 1;
      continue;
    }
    final closing = html.startsWith('</', at);
    final name = _name.matchAsPrefix(html, at + (closing ? 2 : 1));
    if (name == null) {
      at++;
      continue;
    }
    flush(at);
    final tag = name[0]!.toLowerCase();
    final end = _tagEnd(html, name.end);
    final after = end + 1;
    if (closing) {
      final index = open.lastIndexOf(tag);
      if (index >= 0) {
        while (open.length > index) {
          out.write('</${open.removeLast()}>');
        }
      }
    } else if (_dropped.contains(tag)) {
      final close = RegExp('</$tag[\\s>/]', caseSensitive: false);
      final found = close.allMatches(html, after).firstOrNull;
      at = text = found == null ? html.length : _tagEnd(html, found.start) + 1;
      continue;
    } else if (_tags.contains(tag)) {
      final attributes = _attributes(
        tag,
        html.substring(name.end, end.clamp(name.end, html.length)),
      );
      if (attributes != null) {
        out.write('<$tag$attributes>');
        if (!_empty.contains(tag)) open.add(tag);
      }
    }
    at = text = after.clamp(0, html.length);
  }
  flush(html.length);
  while (open.isNotEmpty) {
    out.write('</${open.removeLast()}>');
  }
  return out.toString();
}

const notebookHtmlPolicy =
    "default-src 'none'; img-src data:; style-src 'unsafe-inline'; "
    "base-uri 'none'; form-action 'none'";

String notebookHtmlDocument(
  String sanitized, {
  required bool dark,
  required String background,
}) =>
    '<!doctype html><html><head><meta charset="utf-8">'
    '<meta http-equiv="Content-Security-Policy" content="$notebookHtmlPolicy">'
    '<style>html,body{margin:0;padding:0;background:$background;'
    'color:${dark ? '#e5e5e5' : '#1f1f1f'};'
    'font:13px -apple-system,system-ui,sans-serif}'
    'table{border-collapse:collapse}th,td{border:1px solid '
    '${dark ? '#3a3a3a' : '#d9d9d9'};padding:2px 6px;text-align:right}'
    'img{max-width:100%}pre,code{font-family:ui-monospace,monospace}'
    '</style></head><body>$sanitized</body></html>';
