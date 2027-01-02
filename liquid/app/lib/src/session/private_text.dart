import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';

import '../comment_draft.dart';
import '../format.dart';
import '../reveal_file.dart';
import '../rust/api/private_text.dart';
import '../settings_file.dart';
import 'panel_memory.dart';
import 'prompt_stash.dart';
import 'recent_searches.dart';
import 'review_drafts.dart';
import 'unsent_drafts.dart';

typedef _Json = Map<String, Object?>;

class PrivateText(
  final Future<LiquidPrivateText?> Function() _openStore, {
  final Future<LiquidPrivateText?> Function()? startEmpty,
  final File? plainComments,
}) {
  this {
    searches.clear = _saveSearches;
    drafts.retry = _retry;
  }

  late final stash = PromptStash(_opened);
  final comments = ReviewDrafts();
  final searches = RecentSearches();
  final panels = PanelMemory();
  final drafts = UnsentDrafts();
  late final PageDrafts pageDrafts = PageDrafts(
    _pagesReady,
    () => _keep(_pageComments, pageDrafts.toJson(), most: mostBytes),
  );

  var _pagesRead = false;

  Future<void> _pagesReady() async {
    await _opened();
    if (!_pagesRead) {
      throw StateError('Could not read the unsent Page comments.');
    }
  }

  late final _savedComments = SavedSettings<_Json>(
    const {},
    _keepComments,
    'the unsent line comments',
  );
  late final _savedSearches = SavedSettings<_Json>(
    const {},
    _keepSearches,
    'the recent searches',
  );
  late final _savedPanels = SavedSettings<_Json>(
    const {},
    _keepPanels,
    'the open panel tabs',
  );
  late final _savedDrafts = SavedSettings<_Json>(
    const {},
    (json) => _keep(_drafts, json, most: mostBytes),
    'the unsent messages',
  );

  List<SavedSettings<Object?>> get settings => [
    _savedComments,
    _savedSearches,
    _savedPanels,
    _savedDrafts,
  ];

  static const mostBytes = 4 * 1024 * 1024;
  static const _comments = 'pull-request-comments';
  static const _searches = 'recent-searches';
  static const _panels = 'panel-tabs';
  static const _drafts = 'composer-drafts';
  static const _pageComments = 'page-comments';

  final _aside = <String, List<String>>{};
  Future<LiquidPrivateText>? _opening;
  LiquidPrivateText? _store;
  Object? _unkept;
  _Json? _keptComments;
  var _movesPlain = false;

  void Function(String, VoidCallback, Future<void>)? missingKey;

  Future<void> load() async {
    _keepsNoComments('the $keyStoreName has not answered yet');
    try {
      await _opened();
    } on Object catch (error) {
      comments.saveTo = (_) => _retry();
      searches.save = () => unawaited(_retry());
      panels.saveTo = (_) => unawaited(_retry());
      if (error is! _MissingKey || missingKey == null) {
        _savedComments.problem(
          'Could not read the stashed prompts, unsent comments, recent '
          'searches and open panel tabs: $error',
        );
      }
      _keepsNoComments(error);
    }
  }

  Future<void> _retry() async {
    try {
      await _opened();
    } on Object catch (_) {}
  }

  Future<void> _startEmpty() async {
    try {
      if (_opening != null) await _retry();
      await _opened(reset: true);
    } on Object catch (error) {
      _savedComments.problem('Start empty: $error');
    }
  }

  Future<LiquidPrivateText> _opened({bool reset = false}) async {
    final opening = _opening ??= _open(reset);
    try {
      return await opening;
    } on Object {
      if (identical(_opening, opening)) _opening = null;
      rethrow;
    }
  }

  Completer<void>? _offered;

  Future<LiquidPrivateText> _open(bool reset) async {
    final store = await (reset ? startEmpty! : _openStore)();
    if (store == null) {
      if (_offered == null && startEmpty != null && missingKey != null) {
        final offer = _offered = Completer<void>();
        missingKey!(
          'The $keyStoreName did not return the key for private texts. '
          'Unlock it and save again. If the key is lost, Start empty keeps '
          'the old files separate and uses a new key.',
          () {
            if (offer.isCompleted) return;
            offer.complete();
            _offered = null;
            unawaited(_startEmpty());
          },
          offer.future,
        );
      }
      throw const _MissingKey();
    }
    final List<String> names;
    try {
      names = await store.names();
    } on Object {
      store.dispose();
      rethrow;
    }
    _offered?.complete();
    _offered = null;
    _store = store;
    comments.saveTo = null;
    searches.save = null;
    panels.saveTo = null;
    drafts.retry = null;
    final unread = await _part('the unsent line comments', () async {
      final saved = await _read(
        store,
        _comments,
        'the unsent line comments',
        _object,
      );
      _restoreComments(saved, await _plain());
    });
    if (unread != null) _keepsNoComments(unread);
    await _part('the unsent Page comments', () async {
      const what = 'the unsent Page comments';
      final saved = await _read(store, _pageComments, what, _object);
      if (_aside.containsKey(what)) return;
      pageDrafts.restore(saved);
      _pagesRead = true;
    });
    await _part('the recent searches', () async {
      final saved = await _read(
        store,
        _searches,
        'the recent searches',
        _object,
      );
      _restoreSearches(saved);
    });
    await _part('the open panel tabs', () async {
      final saved = await _read(store, _panels, 'the open panel tabs', _object);
      final written = !panels.isEmpty;
      panels
        ..restore(saved)
        ..saveTo = _savedPanels.change
        ..prune();
      if (written) panels.save();
    });
    await _part('the unsent messages', () async {
      drafts.open(
        await _read(store, _drafts, 'the unsent messages', _object),
        _savedDrafts.change,
      );
    });
    final stashed = <StashedPrompt, String>{};
    for (final name in names) {
      if (!name.startsWith(PromptStash.prefix)) continue;
      await _part('a stashed prompt', () async {
        final prompt = await _read(
          store,
          name,
          'stashed prompt',
          StashedPrompt.decode,
        );
        if (prompt != null) stashed[prompt] = name;
      });
    }
    stash.restore(stashed);
    _tellAside();
    return store;
  }

  void _restoreComments(_Json? saved, _Json? plain) {
    final written = comments.value.isNotEmpty;
    _movesPlain = plain != null;
    _keptComments = saved;
    comments
      ..removeListener(_warn)
      ..restore(saved)
      ..restore(plain)
      ..saveTo = _savedComments.change;
    if (written || _movesPlain) comments.save();
  }

  void _restoreSearches(_Json? saved) {
    final kept = [...?(saved?['searches'] as List<Object?>?)?.cast<String>()];
    searches
      ..restore(kept)
      ..save = _saveSearches;
    if (!listEquals(searches.value, kept)) _saveSearches();
  }

  void _saveSearches() =>
      unawaited(_savedSearches.change({'searches': searches.value}));

  Future<Object?> _part(String what, Future<void> Function() load) async {
    try {
      await load();
      return null;
    } on Object catch (error) {
      _savedComments.problem('Could not read $what: $error');
      return error;
    }
  }

  Future<T?> _read<T>(
    LiquidPrivateText store,
    String name,
    String what,
    T? Function(Uint8List text) decode,
  ) async {
    final BridgePrivateText(:text, :setAside) = await store.read(name: name);
    if (text == null && setAside == null) return null;
    final read = text == null ? null : decode(text);
    if (read == null) {
      final path = setAside ?? await store.setAside(name: name);
      (_aside[what] ??= []).add(path);
    }
    return read;
  }

  void _tellAside() {
    if (_aside.isEmpty) return;
    final folder = File(_aside.values.first.first).parent.path;
    final what = [
      for (final MapEntry(:key, :value) in _aside.entries)
        key == 'stashed prompt' ? plural(value.length, key) : key,
    ];
    final last = what.removeLast();
    _savedComments.problem(
      'Could not read ${what.isEmpty ? '' : '${what.join(', ')} and '}$last: '
      'they were changed or belong to another key. Their encrypted files are '
      'kept aside in $folder.',
    );
  }

  Future<_Json?> _plain() async {
    final file = plainComments;
    if (file == null || !await file.exists()) return null;
    final json = await SettingsFile(file).load();
    if (json?['pullRequests'] is List) return json;
    _savedComments.problem(
      'Could not read the unsent line comments an earlier version left '
      'unencrypted in ${file.path}. Delete the file once you do not need it.',
    );
    return null;
  }

  void _keepsNoComments(Object error) {
    _unkept = error;
    comments
      ..removeListener(_warn)
      ..addListener(_warn);
    _warn();
  }

  void _warn() {
    if (comments.value.isEmpty) return;
    comments.removeListener(_warn);
    _savedComments.problem(
      'Unsent line comments last only until Liquid quits: $_unkept',
    );
  }

  Future<void> _keep(String name, _Json json, {int? most}) async {
    final store = _store ?? await _opened();
    if (json.values.single case List(isEmpty: true)) {
      return store.remove(name: name);
    }
    final text = utf8.encode(jsonEncode(json));
    if (most != null && text.length > most) throw const _TooLarge();
    await store.write(name: name, text: text);
  }

  Future<void> _keepSearches(_Json json) async {
    try {
      await _keep(_searches, json);
    } on Object catch (error) {
      if (searches.value.isNotEmpty) rethrow;
      throw 'the cleared ones may come back after a restart ($error)';
    }
  }

  Future<void> _keepPanels(_Json json) {
    final kept = <Object?>[];
    var left = mostBytes - utf8.encode(jsonEncode({'panels': kept})).length;
    for (final panel in (json['panels']! as List<Object?>).reversed) {
      left -= utf8.encode(jsonEncode(panel)).length + 1;
      if (left < 0) break;
      kept.add(panel);
    }
    return _keep(_panels, {'panels': kept.reversed.toList()});
  }

  Future<void> _keepComments(_Json json) async {
    try {
      await _keep(_comments, json, most: mostBytes);
      _keptComments = json;
    } on _TooLarge {
      final left = ReviewDrafts()
        ..restore(_keptComments)
        ..retain(ReviewDrafts()..restore(json));
      await _keep(_comments, _keptComments = left.toJson());
      rethrow;
    }
    final plain = plainComments;
    if (!_movesPlain || plain == null) return;
    await for (final file in plain.parent.list()) {
      if (file.path.startsWith('${plain.path}.') &&
          file.path.endsWith('.pending')) {
        await file.delete();
      }
    }
    await plain.delete();
    _movesPlain = false;
  }
}

class const _MissingKey() implements Exception {
  @override
  String toString() => 'the $keyStoreName did not return the private text key';
}

class const _TooLarge() implements Exception {
  @override
  String toString() =>
      'they are larger than ${PrivateText.mostBytes ~/ (1024 * 1024)} '
      'MB together, so the newest last only until Liquid quits';
}

_Json? _object(Uint8List text) {
  try {
    final json = jsonDecode(utf8.decode(text));
    return json is _Json ? json : null;
  } on FormatException catch (_) {
    return null;
  }
}
