import 'dart:convert';

import 'package:flutter/foundation.dart';

import 'session_state.dart' show ThreadKey;

typedef SavedPanel = Map<String, Object?>;

class PanelMemory extends ChangeNotifier {
  final _panels = <ThreadKey, SavedPanel>{};
  final _unread = <ThreadKey>{};
  final _listed = <String, Set<String>>{};
  void Function(Map<String, Object?> json)? saveTo;

  bool get isEmpty => _panels.isEmpty;

  SavedPanel? of(ThreadKey thread) {
    _unread.remove(thread);
    return _panels[thread];
  }

  void keep(ThreadKey thread, SavedPanel? panel) {
    final kept = _panels[thread];
    if (thread.environment == null || jsonEncode(kept) == jsonEncode(panel)) {
      return;
    }
    _unread.remove(thread);
    panel == null ? _panels.remove(thread) : _panels[thread] = panel;
    save();
  }

  void retain(String environment, Set<String> threads) {
    _listed[environment] = threads;
    prune();
  }

  bool _isGone(ThreadKey key) =>
      _listed[key.environment]?.contains(key.thread) == false;

  void restore(Map<String, Object?>? saved) {
    for (final panel in [...?(saved?['panels'] as List<Object?>?)]) {
      if (panel case {
        'environment': final String environment,
        'thread': final String thread,
        'panel': final SavedPanel panel,
      }) {
        final key = (environment: environment, thread: thread);
        if (_panels.containsKey(key)) continue;
        _panels[key] = panel;
        _unread.add(key);
      }
    }
    notifyListeners();
  }

  void prune() {
    final gone = _unread.where(_isGone).toList();
    if (gone.isEmpty) return;
    gone.forEach(_panels.remove);
    _unread.removeAll(gone);
    save();
  }

  void save() => saveTo?.call({
    'panels': [
      for (final MapEntry(:key, :value) in _panels.entries)
        {'environment': key.environment, 'thread': key.thread, 'panel': value},
    ],
  });
}
