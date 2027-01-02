import 'dart:convert';

import '../rust/api/replica.dart';
import 'row_pages.dart';
import 'workspace_state.dart' show query;

const _most = 100;

Map<String, Object?> keptJson(String? text) {
  if (text == null) return const {};
  try {
    return switch (jsonDecode(text)) {
      final Map<String, Object?> json => json,
      _ => const {},
    };
  } on FormatException {
    return const {};
  }
}

class KeptTabs(final LiquidWorkspace _workspace, final RowPages _rows) {
  static const _valueBytes = 4096;

  final _saved = <String, String>{};
  List<String>? _next;
  var _saving = Future<void>.value();
  var _busy = false;

  var tabs = const <Map<String, Object?>>[];
  var selected = 0;

  Future<void> load() async {
    try {
      final index = keptJson(await _workspace.remembered(key: 'tabs'));
      final count = index['count'];
      if (count is! int) return;
      final kept = await Future.wait([
        for (var at = 0; at < count && at < _most; at++)
          _workspace.remembered(key: 'tab/$at'),
      ]);
      for (final (at, value) in kept.indexed) {
        if (value != null) _saved['tab/$at'] = value;
      }
      tabs = [for (final value in kept) keptJson(value)];
      _rows.show(this, [
        for (final tab in tabs)
          if (tab['page'] case final String page) page,
      ]);
      selected = switch (index['selected']) {
        final int at when at >= 0 && at < tabs.length => at,
        _ => 0,
      };
      while (tabs.isNotEmpty && !await readable(tabs[selected])) {
        tabs.removeAt(selected);
        if (selected > 0 && selected == tabs.length) selected--;
      }
      await Future.wait([
        for (final (at, tab) in tabs.indexed)
          if (at != selected && tab['row'] != null && tab['page'] is String)
            _rows.find(tab['page'] as String).catchError((Object _) => null),
      ]);
    } on Object {
      tabs = const [];
    }
  }

  Future<bool> readable(Map<String, Object?> tab) async {
    final page = tab['page'] as String?;
    if (page == null) return tab.isNotEmpty;
    try {
      await _workspace.query(query: query(.views, page: page, limit: 1));
      if (tab['app'] != null) return true;
      if (tab['table'] != null) {
        return await _rows.refresh(page) != null;
      }
      final found = await _workspace.query(
        query: query(.pages, area: tab['area'] as String, page: page),
      );
      return found.pages.isNotEmpty;
    } on Object {
      return false;
    }
  }

  Future<void> save(List<Map<String, Object?>> tabs, int selected) {
    if (selected >= _most) {
      tabs = [...tabs.take(_most - 1), tabs[selected]];
      selected = _most - 1;
    }
    final values = [
      for (final tab in tabs.take(_most))
        switch (jsonEncode(tab)) {
          final value when utf8.encode(value).length <= _valueBytes => value,
          _ => '{}',
        },
    ];
    _next = [
      jsonEncode({'count': values.length, 'selected': selected}),
      ...values,
    ];
    if (_busy) return _saving;
    _busy = true;
    return _saving = _save();
  }

  Future<void> _save() async {
    for (var next = _next; next != null; next = _next) {
      _next = null;
      final values = {
        for (final (at, value) in next.skip(1).indexed) 'tab/$at': value,
        'tabs': next.first,
      };
      for (final MapEntry(:key, :value) in values.entries) {
        if (_saved[key] != value) await _remember(key, value);
      }
      for (final key in [..._saved.keys]) {
        if (!values.containsKey(key)) await _remember(key, null);
      }
    }
    _busy = false;
  }

  Future<void> _remember(String key, String? value) async {
    try {
      await _workspace.remember(key: key, value: value);
      value == null ? _saved.remove(key) : _saved[key] = value;
    } on Object {
      _saved.remove(key);
    }
  }
}
