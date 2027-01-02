import 'dart:convert';

import 'package:flutter/foundation.dart';

import 'session_state.dart' show ThreadKey;

typedef SavedPanel = Map<String, Object?>;

class PanelMemory() extends ChangeNotifier {
  final _panels = <ThreadKey, SavedPanel>{};
  final _unread = <ThreadKey, SavedPanel>{};
  final _listed = <String, Set<String>>{};
  final _forgotten = <String>{};
  final _addresses = <String, String>{};
  void Function(Map<String, Object?> json)? saveTo;

  bool get isEmpty => _panels.isEmpty;

  SavedPanel? of(ThreadKey thread, {bool unreadOnly = false}) {
    final arriving = _unread.remove(thread);
    return unreadOnly ? arriving : _panels[thread];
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
    _unread.removeWhere((key, _) => key.environment == environment);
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

  static SavedPanel? _withoutOwnBrowser(SavedPanel panel) {
    final tabs = panel['tabs'];
    if (tabs is! List<Object?>) return panel;
    bool own(Object? tab) =>
        tab is Map && tab['kind'] == 'browser' && tab['server'] == null;
    if (!tabs.any(own)) return panel;
    final kept = [
      for (final tab in tabs)
        if (!own(tab)) tab,
    ];
    if (kept.isEmpty) return null;
    final active = panel['active'];
    return {
      ...panel,
      'active': active is int && active >= 0 && active < tabs.length
          ? kept.indexWhere((tab) => identical(tab, tabs[active]))
          : -1,
      'tabs': kept,
    };
  }

  void restore(Map<String, Object?>? saved) {
    var dropped = false;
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
        if (forgot(environment)) continue;
        final kept = _withoutOwnBrowser(panel);
        if (!identical(kept, panel)) dropped = true;
        if (kept == null) continue;
        _panels.putIfAbsent(key, () => kept);
        _unread[key] = kept;
      }
    }
    if (dropped) save();
    notifyListeners();
  }

  void prune() {
    final gone = _unread.keys.where(_isGone).toList();
    if (gone.isEmpty) return;
    gone.forEach(_panels.remove);
    gone.forEach(_unread.remove);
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
