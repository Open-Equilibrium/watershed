import 'package:flutter/foundation.dart';

typedef _KeyShape = ({String name, RegExp pattern, _Body body});

enum _Body { any, letters, alphanumeric }

_KeyShape _shape(
  String name,
  String pattern, [
  _Body body = _Body.alphanumeric,
]) => (name: name, pattern: RegExp('^$pattern\$'), body: body);

final _shapes = [
  _shape('OPENROUTER_API_KEY', '(sk-or-v1-)[0-9a-f]{64}', _Body.any),
  _shape(
    'ANTHROPIC_API_KEY',
    '(sk-ant-(?:api03|admin01)-)([A-Za-z0-9_-]{93})AA',
  ),
  _shape('CLAUDE_CODE_OAUTH_TOKEN', '(sk-ant-oat01-)[A-Za-z0-9_-]{80,120}'),
  _shape(
    'OPENAI_API_KEY',
    '(sk-(?:proj|svcacct|admin)-)'
        '(?:[A-Za-z0-9_-]{74}|[A-Za-z0-9_-]{58})T3BlbkFJ'
        '(?:[A-Za-z0-9_-]{74}|[A-Za-z0-9_-]{58})',
  ),
  _shape('OPENAI_API_KEY', '(sk-)[A-Za-z0-9]{20}T3BlbkFJ[A-Za-z0-9]{20}'),
  _shape('GITHUB_TOKEN', '(gh[pousr]_)[A-Za-z0-9]{36}'),
  _shape('GITHUB_TOKEN', '(github_pat_)[A-Za-z0-9]{22}_[A-Za-z0-9]{59}'),
  _shape('GOOGLE_API_KEY', '(AIza)[0-9A-Za-z_-]{35}'),
  _shape('GROQ_API_KEY', '(gsk_)[A-Za-z0-9]{52}'),
  _shape('XAI_API_KEY', '(xai-)[A-Za-z0-9]{80}'),
  _shape('HF_TOKEN', '(hf_)[A-Za-z]{34}', _Body.letters),
  _shape('PERPLEXITY_API_KEY', '(pplx-)[A-Za-z0-9]{48}'),
  _shape('REPLICATE_API_TOKEN', '(r8_)[A-Za-z0-9]{37}'),
  _shape('STRIPE_SECRET_KEY', '((?:sk|rk)_(?:live|test)_)[A-Za-z0-9]{24,247}'),
  _shape('NPM_TOKEN', '(npm_)[A-Za-z0-9]{36}'),
  _shape('LINEAR_API_KEY', '(lin_api_)[A-Za-z0-9]{40}'),
  _shape('SENDGRID_API_KEY', r'(SG\.)[A-Za-z0-9_-]{22}\.[A-Za-z0-9_-]{43}'),
  _shape(
    'SLACK_TOKEN',
    r'(xox[bp]-)\d{6,}-\d{6,}(?:-\d{6,})?-[A-Za-z0-9]{24,64}',
    _Body.any,
  ),
];

const _publicPrefixes = [
  'NEXT_PUBLIC_',
  'NUXT_PUBLIC_',
  'EXPO_PUBLIC_',
  'PUBLIC_',
  'VITE_',
  'REACT_APP_',
  'VUE_APP_',
  'GATSBY_',
  'STORYBOOK_',
];

final _assignment = RegExp(
  r'^(?:export[ \t]+)?([A-Za-z_][A-Za-z0-9_]{0,63})[ \t]*=[ \t]*'
  r'''(["']?)([^\s"'#]+)\2(?:[ \t]*#.*)?$''',
);
final _line = RegExp(r'([^\r\n]*)(\r\n?|\n|$)');
final _keyName = RegExp(r'^[A-Za-z_][A-Za-z0-9_]{0,63}$');
final _lower = RegExp('[a-z]');
final _capitals = RegExp('[A-Z]{2}');
final _digit = RegExp(r'\d');
const _longestLine = 512;

const keysOnAnotherHost =
    'These keys are saved on another agent host. Remove them to send.';

class PastedKey {
  PastedKey({
    required this.name,
    required this.value,
    required this.text,
    Object? id,
  }) : id = id ?? Object();

  final Object id;
  final String name;
  final String value;
  final String text;

  String get ending => value.substring(value.length - 4);

  PastedKey named(String name) =>
      PastedKey(name: name, value: value, text: text, id: id);
}

bool _random(String body, _Body kind) =>
    kind == _Body.any ||
    body.contains(_lower) &&
        body.contains(_capitals) &&
        (kind == _Body.letters || body.contains(_digit));

String? _nameOf(String value) {
  for (final (:name, :pattern, :body) in _shapes) {
    final match = pattern.firstMatch(value);
    if (match == null) continue;
    final random = match.groupCount > 1
        ? match[2]!
        : value.substring(match[1]!.length);
    return _random(random, body) ? name : null;
  }
  return null;
}

PastedKey? pastedKeyIn(String line) {
  final trimmed = line.trim();
  if (trimmed.isEmpty || trimmed.length > _longestLine) return null;
  final assignment = _assignment.firstMatch(trimmed);
  final assigned = assignment?[1];
  if (assigned != null &&
      _publicPrefixes.any(assigned.toUpperCase().startsWith)) {
    return null;
  }
  final value = assignment?[3] ?? trimmed;
  final name = _nameOf(value);
  return name == null
      ? null
      : PastedKey(name: assigned ?? name, value: value, text: line);
}

({List<PastedKey> keys, String text})? splitPastedKeys(String pasted) {
  final keys = <PastedKey>[];
  final text = pasted.replaceAllMapped(_line, (match) {
    final key = pastedKeyIn(match[1]!);
    if (key == null) return match[0]!;
    keys.add(key);
    return '';
  });
  return keys.isEmpty
      ? null
      : (keys: keys, text: text.trim().isEmpty ? '' : text);
}

String securedKeyReference(String name, String file) =>
    '$name (saved in `$file`; read it inside commands and never print it)';

final _reference = RegExp(
  r'\b([A-Za-z_][A-Za-z0-9_]{0,63}) \(saved in `'
  r'([^`\r\n]+[\\/]secrets[\\/]files[\\/][0-9a-f]{32})`; '
  r'read it inside commands and never print it\)',
);

typedef SecuredKey = ({String name, String file, int start, int end});

List<SecuredKey> securedKeysIn(String text) => !text.contains('never print it)')
    ? const []
    : [
        for (final match in _reference.allMatches(text))
          (
            name: match[1]!,
            file: match[2]!,
            start: match.start,
            end: match.end,
          ),
      ];

String withSecuredKeyNames(String text) {
  for (final (:name, file: _, :start, :end) in securedKeysIn(text).reversed) {
    text = text.replaceRange(start, end, name);
  }
  return text;
}

String withAppended(String text, String added) =>
    text.isEmpty || text.endsWith(' ') || text.endsWith('\n')
    ? '$text$added'
    : '$text $added';

class PastedKeys extends ChangeNotifier {
  var _items = const <PastedKey>[];
  var _saving = false;

  List<PastedKey> get items => _items;

  bool get isEmpty => _items.isEmpty;

  bool get isNotEmpty => _items.isNotEmpty;

  bool get saving => _saving;

  set saving(bool saving) {
    if (saving == _saving) return;
    _saving = saving;
    notifyListeners();
  }

  void _set(Iterable<PastedKey> items) {
    _items = List.unmodifiable(items);
    notifyListeners();
  }

  void add(Iterable<PastedKey> pasted) => _set([..._items, ...pasted]);

  void removeAll(Iterable<PastedKey> gone) => _set([
    for (final key in _items)
      if (!gone.any((other) => identical(other, key))) key,
  ]);

  void clear() {
    if (_items.isNotEmpty) _set(const []);
  }

  String secure(Map<PastedKey, String> files, String draft) {
    final names = {for (final secured in securedKeysIn(draft)) secured.name};
    final ready = [
      for (final key in _items)
        if (files.containsKey(key) && !names.contains(key.name)) key,
    ];
    if (ready.isEmpty) return '';
    removeAll(ready);
    return '${ready.map((key) => securedKeyReference(key.name, files[key]!)).join(' ')} ';
  }

  bool canRename(PastedKey key, String name, String draft) =>
      name != key.name &&
      _keyName.hasMatch(name) &&
      pastedKeyIn(name) == null &&
      !_items.any((other) => other.name == name) &&
      !securedKeysIn(draft).any((secured) => secured.name == name);

  void rename(PastedKey key, String name) => _set([
    for (final item in _items) identical(item, key) ? key.named(name) : item,
  ]);

  String? sendRefusal(String draft) => _items.isEmpty
      ? null
      : duplicates(draft).isNotEmpty
      ? 'Resolve duplicate key names before sending.'
      : 'Secure or remove pending keys before sending.';

  Set<PastedKey> duplicates(String draft) {
    final seen = {for (final secured in securedKeysIn(draft)) secured.name};
    return {
      for (final key in _items)
        if (!seen.add(key.name)) key,
    };
  }

  String replaceExisting(PastedKey key, String draft) {
    final secured = securedKeysIn(draft)
        .where((secured) => secured.name == key.name)
        .firstOrNull;
    if (secured != null) {
      return draft.replaceRange(secured.start, secured.end, '');
    }
    final first = _items.firstWhere((other) => other.name == key.name);
    if (!identical(first, key)) removeAll([first]);
    return draft;
  }
}
