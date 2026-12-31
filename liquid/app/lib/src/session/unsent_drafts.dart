import 'dart:convert';

import 'package:flutter/foundation.dart';

typedef SavedDraft = Map<String, Object?>;

class UnsentDrafts() {
  ValueGetter<List<SavedDraft>>? _read;
  ValueChanged<List<SavedDraft>>? _restore;
  Future<void> Function(Map<String, Object?> json)? _saveTo;
  List<SavedDraft> _arrived = const [];
  String? _last;
  var _owed = false;
  Future<void> _saving = Future.value();

  Future<void> get saved => _saving;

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
    Future<void> Function(Map<String, Object?> json) saveTo,
  ) {
    final drafts = [
      ...?(saved?['drafts'] as List<Object?>?)?.whereType<SavedDraft>(),
    ];
    _last = jsonEncode(drafts);
    _saveTo = saveTo;
    final restore = _restore;
    restore == null ? _arrived = drafts : restore(drafts);
    changed();
  }

  void changed() {
    if (_owed || _saveTo == null || _read == null) return;
    _owed = true;
    _saving = _saving.then((_) async {
      _owed = false;
      final drafts = _read!();
      final next = jsonEncode(drafts);
      if (next == _last) return;
      _last = next;
      await _saveTo!({'drafts': drafts});
    });
  }
}
