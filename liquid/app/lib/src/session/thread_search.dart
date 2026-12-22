import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/git.dart';
import '../rust/api/session.dart';
import 'projects.dart';
import 'session_state.dart';

const _pause = Duration(milliseconds: 120);
const _queryLimit = 200;
const _messageWordLength = 3;

const _folds = {
  'a': 'àáâãäåāăą',
  'c': 'çćĉċč',
  'd': 'ďđ',
  'e': 'èéêëēĕėęě',
  'g': 'ĝğġģ',
  'h': 'ĥħ',
  'i': 'ìíîïĩīĭįı',
  'j': 'ĵ',
  'k': 'ķ',
  'l': 'ĺļľŀł',
  'n': 'ñńņňŉ',
  'o': 'òóôõöøōŏő',
  'r': 'ŕŗř',
  's': 'śŝşš',
  't': 'ţťŧ',
  'u': 'ùúûüũūŭůűų',
  'w': 'ŵ',
  'y': 'ýÿŷ',
  'z': 'źżž',
};

final _folded = {
  for (final MapEntry(:key, :value) in _folds.entries)
    for (final accented in value.split('')) accented: key,
};

String foldText(String text) => [
  for (final unit in text.split(''))
    if (unit.toLowerCase() case final lower)
      lower.length == 1 ? _folded[lower] ?? lower : unit,
].join();

List<String> searchWords(String typed) => [
  for (final word in foldText(typed).split(RegExp(r'\s+')))
    if (word.isNotEmpty) word,
];

bool holdsWords(String text, List<String> words) {
  final folded = foldText(text);
  return words.every(folded.contains);
}

List<({int start, int end})> wordRanges(String text, List<String> words) {
  final folded = foldText(text);
  final found = [
    for (final word in words)
      for (
        var at = folded.indexOf(word);
        at >= 0;
        at = folded.indexOf(word, at + word.length)
      )
        (start: at, end: at + word.length),
  ]..sort((a, b) => a.start.compareTo(b.start));
  final joined = <({int start, int end})>[];
  for (final range in found) {
    final last = joined.lastOrNull;
    if (last != null && range.start <= last.end) {
      joined.last = (
        start: last.start,
        end: range.end > last.end ? range.end : last.end,
      );
    } else {
      joined.add(range);
    }
  }
  return joined;
}

List<HostThread> threadsNamed(
  SessionState state,
  Iterable<HostThread> threads,
  List<String> words, {
  int limit = 50,
}) {
  final severalHosts = state.hostAddresses.length > 1;
  final titled = <HostThread>[];
  final others = <HostThread>[];
  for (final listed in threads) {
    final thread = listed.thread;
    if (holdsWords(thread.title, words)) {
      titled.add(listed);
      continue;
    }
    final about = [
      thread.title,
      if (!state.isNoProject(listed)) projectName(listed.root),
      ?thread.branch,
      if (thread.pullRequest case final pullRequest?) '#${pullRequest.number}',
      for (final issue in thread.issues ?? const <BridgeLinkedIssue>[]) ...[
        issue.displayKey,
        issue.title,
      ],
      if (severalHosts) state.hostNameOf(listed.address),
    ].join('\n');
    if (holdsWords(about, words)) others.add(listed);
  }
  return [...titled, ...others].take(limit).toList();
}

typedef MessageMatch = ({HostThread listed, BridgeThreadMatch match});

class MessageSearch extends ChangeNotifier {
  MessageSearch(this._state);

  final SessionState _state;

  Timer? _timer;
  Object? _asked;
  var _open = 0;
  var _failures = 0;
  final _found = <String?, List<BridgeThreadMatch>>{};

  String query = '';

  bool get pending => _timer != null || _open > 0;

  bool get failed => !pending && _failures > 0 && _found.isEmpty;

  void search(String typed) {
    final trimmed = typed.trim();
    final next = trimmed.length > _queryLimit
        ? trimmed.substring(0, _queryLimit)
        : trimmed;
    if (next == query) return;
    query = next;
    _timer?.cancel();
    _timer = null;
    _asked = null;
    _open = 0;
    _failures = 0;
    _found.clear();
    if (searchWords(next).any((word) => word.length >= _messageWordLength)) {
      _timer = Timer(_pause, _ask);
    }
    notifyListeners();
  }

  void _ask() {
    _timer = null;
    final asked = _asked = Object();
    for (final address in _state.hostAddresses) {
      final host = _state.hostOf(address);
      if (host == null) continue;
      _open++;
      unawaited(_askHost(address, host.searchThreads(query), asked));
    }
    notifyListeners();
  }

  Future<void> _askHost(
    String? address,
    Future<List<BridgeThreadMatch>> answer,
    Object asked,
  ) async {
    List<BridgeThreadMatch>? matches;
    try {
      matches = await answer;
    } on Object catch (_) {}
    if (!identical(asked, _asked)) return;
    _open--;
    if (matches == null) {
      _failures++;
    } else {
      _found[address] = matches;
    }
    notifyListeners();
  }

  List<MessageMatch> among(Iterable<HostThread> threads) {
    if (_found.isEmpty) return const [];
    final byId = {
      for (final listed in threads) (listed.address, listed.thread.id): listed,
    };
    return [
      for (final MapEntry(key: address, value: matches) in _found.entries)
        for (final match in matches)
          if (byId[(address, match.threadId)] case final listed?)
            (listed: listed, match: match),
    ];
  }

  void open(MessageMatch found) {
    final BridgeThreadMatch(:snippet, :fromPerson) = found.match;
    final folded = foldText(snippet);
    final words = searchWords(query)
      ..sort((a, b) => b.length.compareTo(a.length));
    final shown = [
      foldText(query),
      ...words,
    ].where(folded.contains).firstOrNull;
    if (shown == null) {
      return _state.findInThread(found.listed, words.first, null);
    }
    final places = shown.allMatches(folded).toList();
    bool edge(int at) =>
        at < 0 ||
        at >= folded.length ||
        !RegExp(r'[\p{L}\p{N}]', unicode: true).hasMatch(folded[at]);
    final place =
        places
            .where((place) => edge(place.start - 1) && edge(place.end))
            .firstOrNull ??
        places.where((place) => edge(place.start - 1)).firstOrNull ??
        places.first;
    _state.findInThread(
      found.listed,
      snippet.substring(place.start, place.end),
      (
        before: snippet.substring(0, place.start),
        after: snippet.substring(place.end),
        fromPerson: fromPerson,
      ),
    );
  }

  @override
  void dispose() {
    _timer?.cancel();
    _asked = null;
    super.dispose();
  }
}
