import 'dart:convert';

import 'package:flutter/foundation.dart';

import 'session_state.dart' show ThreadKey;

typedef SavedPanel = Map<String, Object?>;

class PanelMemory() extends ChangeNotifier {
  final _panels = <ThreadKey, SavedPanel>{};
  final _unread = <ThreadKey>{};
  final _listed = <String, Set<String>>{};
  final _forgotten = <String>{};
  final _addresses = <String, String>{};
  void Function(Map<String, Object?> json)? saveTo;

  bool get isEmpty => _panels.isEmpty;

  SavedPanel? of(ThreadKey thread) {
    _unread.remove(thread);
    return _panels[thread];
  }

  void keep(ThreadKey thread, SavedPanel? panel) {
    final kept = _panels[thread];
    if (thread.environment == null ||
        forgot(thread.environment) ||
        jsonEncode(kept) == jsonEncode(panel)) {
      return;
    }
    _unread.remove(thread);
    _panels.remove(thread);
    if (panel != null) _panels[thread] = panel;
    save();
  }

  bool forgot(String? environment) => _forgotten.contains(environment);

  void forget(String environment) {
    _forgotten.add(environment);
    _listed.remove(environment);
    _unread.removeWhere((key) => key.environment == environment);
    final before = _panels.length;
    _panels.removeWhere((key, _) => key.environment == environment);
    if (_panels.length < before) save();
    notifyListeners();
  }

  Iterable<String> environmentsAt(String? address) => [
    for (final MapEntry(:key, :value) in _addresses.entries)
      if (value == address) key,
  ];

  void retain(String environment, Set<String> threads, {String? address}) {
    if (address != null) _addresses[environment] = address;
    _forgotten.remove(environment);
    _listed[environment] = threads;
    prune();
  }

  bool _isGone(ThreadKey key) =>
      _listed[key.environment]?.contains(key.thread) == false;

  void restore(Map<String, Object?>? saved) {
    for (final entry in [...?(saved?['panels'] as List<Object?>?)]) {
      if (entry case {
        'environment': final String environment,
        'thread': final String thread,
        'panel': final SavedPanel panel,
      }) {
        final key = (environment: environment, thread: thread);
        if (entry case {'address': final String address}) {
          _addresses.putIfAbsent(environment, () => address);
        }
        if (_panels.containsKey(key) || forgot(environment)) continue;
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
        {
          'environment': key.environment,
          'address': ?_addresses[key.environment],
          'thread': key.thread,
          'panel': value,
        },
    ],
  });
}
