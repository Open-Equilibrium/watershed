import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';

typedef SavedDraft = Map<String, Object?>;

class UnsentDrafts() {
  ValueGetter<List<SavedDraft>>? _read;
  ValueChanged<List<SavedDraft>>? _restore;
  Future<bool> Function(Map<String, Object?> json)? _saveTo;
  List<SavedDraft> _arrived = const [];
  var _attempted = '[]';
  var _failed = false;
  var _owed = false;
  Future<void> _saving = Future.value();

  Completer<void>? _pending;
  Future<void> get saved => _pending?.future ?? Future.value();
  bool get unsaved => _pending != null;
  Future<void> Function()? retry;

  void leave() {
    _pending?.complete();
    _pending = null;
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
    _attempted = jsonEncode(drafts);
    _saveTo = saveTo;
    changed();
  }

  void changed() {
    if (_owed || _read == null) return;
    _pending ??= Completer<void>();
    _owed = true;
    _saving = _saving.then((_) async {
      if (_saveTo == null && _read!().isNotEmpty) await retry?.call();
      _owed = false;
      final drafts = _read!();
      final next = jsonEncode(drafts);
      if (_failed || next != _attempted) {
        final write = _saveTo;
        if (write == null) return;
        _attempted = next;
        _failed = !await write({'drafts': drafts});
        if (_failed) return;
      }
      if (!_owed) leave();
    });
  }
}
