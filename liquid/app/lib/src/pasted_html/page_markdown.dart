part of '../pasted_html.dart';

const maxPageHtml = 256 * 1024;
final _invisible = RegExp(
  r'[\x00-\x08\x0b\x0c\x0e-\x1f\u061c\u200b\u200e\u200f\u202a-\u202e\u2066-\u2069\ufeff]',
);
final _space = RegExp(r'[ \t\r\n]+');
final _punctuation = RegExp(r'[!-/:-@\[-`{-~]');
final _bold = RegExp(r'font-weight:(?:bold|[6-9]00)');
final _ticks = RegExp(r'`+');

final _itemMarker = RegExp('${_listMarker.pattern}|[o#](?=\\s)');

bool sameWebText(
  Iterable<({String text, bool list, bool quote})> items,
  String plain,
) {
  var at = 0;
  for (final item in items) {
    var previous = 0;
    for (final char in _visible.allMatches(item.text)) {
      var found = _visible.allMatches(plain, at).firstOrNull;
      if (found == null) return false;
      if (found[0] != char[0]) {
        final lineStart =
            previous == 0 &&
            (at == 0 || plain.substring(at, found.start).contains('\n'));
        final cell = item.text.substring(previous, char.start).contains('\t');
        int? marker;
        if (lineStart && item.list) {
          marker = _itemMarker.matchAsPrefix(plain, found.start)?.end;
        } else if (lineStart && item.quote && found[0] == '>' ||
            cell && found[0] == '|') {
          marker = found.end;
        }
        if (marker == null) return false;
        found = _visible.allMatches(plain, marker).firstOrNull;
        if (found == null || found[0] != char[0]) return false;
      }
      at = found.end;
      previous = char.end;
    }
  }
  return _visible.allMatches(plain, at).isEmpty;
}

class _Element(final String name, final Map<String, String> attributes) {
  final body = StringBuffer();
  late final bool strike =
      name == 's' ||
      name == 'del' ||
      name == 'strike' ||
      RegExp(r'text-decoration(?:-line)?:[^;]*line-through').hasMatch(style);

  late final String style = (attributes['style'] ?? '')
      .toLowerCase()
      .replaceAll(_space, '');
}

String? pageMarkdown(String? html, {String plain = ''}) {
  if (html == null || html.length > maxPageHtml) return null;
  late final labels = {
    ...plain.split('\n').map((line) => line.trim()),
    ...plain.split(_space),
  };
  final stack = [_Element('', const {})];
  var structured = false;
  var oversized = false;
  var count = 0;
  bool inside(String name) => stack.any((e) => e.name == name);
  String literal(String text) =>
      text.replaceAllMapped(_punctuation, (m) => '\\${m[0]}');

  void close() {
    final element = stack.removeLast();
    final name = element.name;
    final raw = element.body.toString();
    final parent = stack.last.body;
    if (!inside('table') && (inside('pre') || inside('code'))) {
      parent.write(raw);
      return;
    }
    if (raw.length > maxPageHtml) {
      oversized = true;
      return;
    }
    final text = raw.trim();
    if (inside('table')) {
      parent.write(switch (name) {
        'td' || 'th' => '$text\t',
        'tr' => '${text.replaceAll('\n', ' ')}\n',
        _ => raw,
      });
      return;
    }
    if (text.isEmpty) {
      if (raw.isNotEmpty && !raw.contains('\n')) parent.write(' ');
      return;
    }
    final style = element.style;
    String block(String value) => '\n$value\n\n';
    String wrap(String value) =>
        '${raw.startsWith(' ') ? ' ' : ''}$value${raw.endsWith(' ') ? ' ' : ''}';
    String code() {
      var size = name == 'pre' ? 3 : 1;
      for (final run in _ticks.allMatches(raw)) {
        if (run[0]!.length >= size) size = run[0]!.length + 1;
      }
      final fence = '`' * size;
      return name == 'pre'
          ? block('$fence\n${raw.trimRight()}\n$fence')
          : raw.contains('`')
          ? '$fence $raw $fence'
          : '$fence$raw$fence';
    }

    final bold =
        _bold.hasMatch(style) ||
        (name == 'b' || name == 'strong') &&
            !style.contains('font-weight:normal') &&
            !style.contains('font-weight:400');
    final italic =
        name == 'em' || name == 'i' || style.contains('font-style:italic');
    final mark = '${bold ? '**' : ''}${italic ? '*' : ''}';
    final href = element.attributes['href']?.trim();
    final uri = name == 'a' && href != null ? Uri.tryParse(href) : null;
    String item() =>
        text.replaceFirstMapped(RegExp(r'^\[([ x])\] *'), (m) => '[${m[1]}] ');
    final marked = '$mark$text$mark';
    final value = switch (name) {
      'table' => block(text),
      'pre' || 'code' => code(),
      'h1' ||
      'h2' ||
      'h3' ||
      'h4' ||
      'h5' ||
      'h6' => block('${'#' * int.parse(name[1]).clamp(1, 3)} $text'),
      'blockquote' => block('> ${text.replaceAll('\n', '\n> ')}'),
      'ul' ||
      'ol' when inside('li') => '\n    ${text.replaceAll('\n', '\n    ')}',
      'li' => "${stack.last.name == 'ol' ? '1.' : '-'} ${item()}\n",
      'a'
          when href != null &&
              uri != null &&
              _address.hasMatch(href) &&
              (uri.scheme == 'mailto'
                  ? uri.path.contains('@')
                  : uri.host.isNotEmpty) &&
              !_invisible.hasMatch(href) &&
              !href.contains(RegExp(r'[\r\n<>]')) =>
        wrap('[$text](${_destination(href)})'),
      _ when element.strike && !stack.any((e) => e.strike) => wrap(
        '~~$marked~~',
      ),
      _ when mark.isNotEmpty => wrap(marked),
      _ => raw,
    };
    if (value != raw) structured = true;
    parent.write(switch (name) {
      'p' || 'div' || 'section' || 'article' => block(value.trim()),
      _ => value,
    });
  }

  int? hidden;
  for (final token in _token.allMatches(html)) {
    if (oversized || ++count > 12000) return null;
    final source = token[0]!;
    if (source.startsWith('<!')) continue;
    final name = token[2]?.toLowerCase();
    if (name == null) {
      if (hidden != null) continue;
      if (source == '<') return null;
      final text = _decoded(source).replaceAll(_invisible, '');
      final table = inside('table');
      if (table && !inside('td') && !inside('th') && text.trim().isEmpty) {
        continue;
      }
      final pre = stack.any((e) => e.style.contains('white-space:pre'));
      stack.last.body.write(
        !table && (inside('pre') || inside('code'))
            ? text
            : literal(pre ? text : text.replaceAll(_space, ' ')),
      );
    } else if (token[1]!.isNotEmpty) {
      final at = stack.lastIndexWhere((e) => e.name == name);
      if (at < 1) continue;
      if (hidden != null && at < hidden) return null;
      if (hidden != null && at == hidden) {
        stack.removeRange(hidden, stack.length);
        hidden = null;
      }
      while (stack.length > at) {
        close();
      }
    } else {
      if (stack.length > 48) return null;
      final element = _Element(name, _attributes(token));
      final attrs = element.attributes;
      if (hidden == null) {
        final style = element.style;
        if (style.contains('mso-list:') ||
            name == 'div' &&
                style.contains('font-family:') &&
                style.contains('white-space:pre')) {
          return null;
        }
        if (const {
              'head',
              'style',
              'title',
              'script',
              'template',
              'svg',
              'iframe',
              'noscript',
            }.contains(name) ||
            attrs.containsKey('hidden') ||
            _hidden.hasMatch(style)) {
          if (_void.contains(name) || source.endsWith('/>')) continue;
          hidden = stack.length;
        } else if (name == 'img') {
          final alt = attrs['alt']?.trim();
          if (alt != null && alt.isNotEmpty && labels.contains(alt)) {
            stack.last.body.write(literal(alt));
          }
        } else if (name == 'br') {
          stack.last.body.write('\n');
        } else if (name == 'input' &&
            attrs['type'] == 'checkbox' &&
            inside('li')) {
          stack.last.body.write(attrs.containsKey('checked') ? '[x]' : '[ ]');
        }
      }
      if (!_void.contains(name) && !source.endsWith('/>')) stack.add(element);
    }
  }
  if (hidden != null) stack.removeRange(hidden, stack.length);
  while (stack.length > 1) {
    close();
  }
  final result = stack.single.body.toString().trim();
  return !oversized &&
          structured &&
          result.length <= maxPageHtml &&
          result.isNotEmpty
      ? result
      : null;
}
