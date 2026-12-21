import 'dart:convert';

import 'value_chips.dart';

const _command = 'command';
const _args = 'args';
const _url = 'url';

class ServerConfig {
  const ServerConfig._({required this.url, this.args = const [], this.target});

  final bool url;
  final List<String> args;
  final String? target;

  ValueSection get section => url ? ValueSection.headers : ValueSection.env;

  String get line => url
      ? target ?? ''
      : [
          if (target case final command? when command.isNotEmpty) command,
          ...args,
        ].map(_shellQuoted).join(' ');

  bool get empty => const ['', 'https://'].contains(target) && args.isEmpty;

  static ServerConfig? read(String text) {
    final Object? held;
    try {
      held = jsonDecode(text);
    } on FormatException {
      return null;
    }
    if (held is! Map<String, Object?>) return null;
    final (command, url) = (held[_command], held[_url]);
    if (url is String && command == null) {
      return _keyed(held['headers'])
          ? ServerConfig._(url: true, target: url)
          : null;
    }
    final args = held[_args] ?? const <Object?>[];
    if (command is! String ||
        url != null ||
        args is! List<Object?> ||
        !args.every((arg) => arg is String) ||
        !_keyed(held['env'])) {
      return null;
    }
    return ServerConfig._(
      url: false,
      target: command,
      args: args.cast<String>(),
    );
  }
}

bool _keyed(Object? values) => values == null || values is Map;

class _Range {
  const _Range(this.key, this.from, this.start, this.end);

  final String key;
  final int from;
  final int start;
  final int end;
}

bool _blank(String char) => ' \t\r\n'.contains(char);

int _skip(String text, int at, [String also = '']) {
  var next = at;
  while (_blank(text[next]) || also.contains(text[next])) {
    next++;
  }
  return next;
}

List<_Range> _held(String text, int open) {
  final keyed = text[open] == '{';
  final found = <_Range>[];
  var at = _skip(text, open + 1);
  while (text[at] != '}' && text[at] != ']') {
    final from = at;
    var key = '';
    if (keyed) {
      final end = jsonEnd(text, at);
      key = jsonDecode(text.substring(at, end)) as String;
      at = _skip(text, end, ':');
    }
    final end = jsonEnd(text, at);
    found.add(_Range(key, from, at, end));
    at = _skip(text, end, ',');
  }
  return found;
}

_Range? _member(String text, int open, String key) =>
    _held(text, open).where((range) => range.key == key).lastOrNull;

String _put(String text, int open, String key, String json) {
  if (_member(text, open, key) case final held?) {
    return text.replaceRange(held.start, held.end, json);
  }
  final member = '${jsonEncode(key)}: $json';
  final last = _held(text, open).lastOrNull;
  if (last != null) {
    final line = text.substring(
      text.lastIndexOf('\n', last.from) + 1,
      last.from,
    );
    final between = last.from > 0 && line.trim().isEmpty && text.contains('\n')
        ? ',\n$line'
        : ', ';
    return text.replaceRange(last.end, last.end, '$between$member');
  }
  final start = text.lastIndexOf('\n', open) + 1;
  final indent = text.substring(start, _skip(text, start));
  final close = _skip(text, open + 1);
  return text.replaceRange(open + 1, close, '\n$indent  $member\n$indent');
}

String _drop(String text, int open, String key) {
  final held = _held(text, open);
  final at = held.lastIndexWhere((range) => range.key == key);
  if (at < 0) return text;
  final next = held.elementAtOrNull(at + 1);
  return at > 0
      ? text.replaceRange(held[at - 1].end, held[at].end, '')
      : text.replaceRange(held[at].from, next?.from ?? held[at].end, '');
}

int _open(String text) => _skip(text, 0);

String _listed(List<String> args) => '[${args.map(jsonEncode).join(', ')}]';

bool _same(List<String> a, List<String> b) =>
    a.length == b.length && a.indexed.every((held) => held.$2 == b[held.$1]);

String withCommand(String text, String line) {
  final words = shellWords(line);
  final (command, args) = (words.firstOrNull ?? '', words.skip(1).toList());
  final config = ServerConfig.read(text);
  var next = text;
  if (config?.url ?? false) {
    for (final key in [_url, 'headers']) {
      next = _drop(next, _open(next), key);
    }
  }
  if (config?.url != false || config?.target != command) {
    next = _put(next, _open(next), _command, jsonEncode(command));
  }
  return config?.url == false && _same(config!.args, args)
      ? next
      : withArgs(next, args);
}

String withArgs(String text, List<String> args) {
  final open = _open(text);
  final held = _member(text, open, _args);
  if (held != null) {
    final before = _held(text, held.start);
    final config = ServerConfig.read(text);
    if (config != null && before.length == args.length) {
      var next = text;
      for (final (at, range) in before.indexed.toList().reversed) {
        if (config.args[at] == args[at]) continue;
        next = next.replaceRange(range.start, range.end, jsonEncode(args[at]));
      }
      return next;
    }
  }
  return _put(text, open, _args, _listed(args));
}

String withUrl(String text, String url) {
  var next = text;
  if (!(ServerConfig.read(text)?.url ?? false)) {
    for (final key in [_command, _args, 'env']) {
      next = _drop(next, _open(next), key);
    }
  }
  return _put(next, _open(next), _url, jsonEncode(url.trim()));
}

String withValue(String text, ValueSection section, String key) {
  final open = _open(text);
  final held = _member(text, open, section.name);
  if (held == null || text[held.start] != '{') {
    return _put(text, open, section.name, '{${jsonEncode(key)}: null}');
  }
  return _put(text, held.start, key, 'null');
}

List<String>? withVersion(
  List<String> args,
  String package,
  String from,
  String to,
) {
  for (final (at, arg) in args.indexed) {
    for (final mark in ['@', '==']) {
      final end = '$mark$from';
      if (arg.startsWith(package) && arg.endsWith(end)) {
        final kept = arg.substring(0, arg.length - from.length);
        return [...args]..[at] = '$kept$to';
      }
    }
  }
  return null;
}

final _bare = RegExp(r'^[A-Za-z0-9_@%+=:,./\-\[\]~^]+$');

String _shellQuoted(String word) =>
    _bare.hasMatch(word) ? word : "'${word.replaceAll("'", r"'\''")}'";

List<String> shellWords(String line) {
  final words = <String>[];
  StringBuffer? word;
  String? quote;
  for (var at = 0; at < line.length; at++) {
    final char = line[at];
    final escaped = char == r'\' && quote != "'" && at + 1 < line.length
        ? line[at + 1]
        : null;
    if (escaped != null &&
        (quote == null
            ? _blank(escaped) || '\'"\\'.contains(escaped)
            : '"\\'.contains(escaped))) {
      (word ??= StringBuffer()).write(escaped);
      at++;
    } else if (char == quote) {
      quote = null;
    } else if (quote == null && (char == '"' || char == "'")) {
      quote = char;
      word ??= StringBuffer();
    } else if (quote == null && _blank(char)) {
      if (word != null) words.add('$word');
      word = null;
    } else {
      (word ??= StringBuffer()).write(char);
    }
  }
  if (word != null) words.add('$word');
  return words;
}
