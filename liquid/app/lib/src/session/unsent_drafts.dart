import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';

typedef SavedDraft = Map<String, Object?>;

class UnsentDrafts() {
  ValueGetter<List<SavedDraft>>? _read;
  ValueChanged<List<SavedDraft>>? _restore;
  Future<bool> Function(Map<String, Object?> json)? _saveTo;
  List<SavedDraft> _arrived = const [];
  String? _last = '[]';
  var _owed = false;
  int _revision = 0;
  int get revision => _revision;
  Future<void> _saving = Future.value();

  Completer<void>? _pending;
  Future<void> get saved => _pending?.future ?? Future.value();
  Future<void> get tried => _saving;
  bool get unsaved => _pending != null;
  Future<void> Function()? retry;

  void leave() {
    _pending?.complete();
    _pending = null;
  }

  bool remembers(SavedDraft outgoing) {
    final rows = jsonDecode(_last ?? '[]') as List;
    for (final row in rows.whereType<SavedDraft>()) {
      for (final message in [
        row,
        ...?(row['pending'] as List?)?.whereType<SavedDraft>(),
      ]) {
        if (message['retry'] != outgoing['retry']) continue;
        if (outgoing['recipient'] case final String id) {
          return message['recipient'] == id && message['planned'] != true;
        }
        if (outgoing['attempt'] case final List attempt) {
          return message['agentSet'] == outgoing['agentSet'] &&
              listEquals(message['attempt'] as List?, attempt) &&
              message['planned'] != true;
        }
        return outgoing['tried'] != null &&
            jsonEncode(message['tried']) == jsonEncode(outgoing['tried']);
      }
    }
    return false;
  }

  void follow(
    ValueGetter<List<SavedDraft>> read,
    ValueChanged<List<SavedDraft>> restore,
  ) {
    _read = read;
    _restore = restore;
    if (_arrived.isNotEmpty) restore(_arrived);
    _arrived = const [];
    changed();
  }

  void open(
    Map<String, Object?>? saved,
    Future<bool> Function(Map<String, Object?> json) saveTo,
  ) {
    final drafts = [
      ...?(saved?['drafts'] as List<Object?>?)?.whereType<SavedDraft>(),
    ];
    final restore = _restore;
    restore == null ? _arrived = drafts : restore(drafts);
    _last = jsonEncode(drafts);
    _saveTo = saveTo;
    changed();
  }

  void changed() {
    _revision++;
    if (_owed || _read == null) return;
    _pending ??= Completer<void>();
    _owed = true;
    _saving = _saving.then((_) async {
      if (_saveTo == null && _read!().isNotEmpty) await retry?.call();
      _owed = false;
      final drafts = _read!();
      final next = jsonEncode(drafts);
      if (next != _last) {
        final write = _saveTo;
        if (write == null) return;
        _last = await write({'drafts': drafts}) ? next : null;
        if (_last == null) return;
      }
      if (!_owed) leave();
    });
  }
}
