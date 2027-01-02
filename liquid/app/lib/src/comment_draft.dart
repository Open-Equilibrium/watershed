import 'package:flutter/foundation.dart';

class CommentDraft(var String _text) extends ChangeNotifier {
  String get text => _text;
  int _revision = 0;
  int get revision => _revision;

  void write(String text) {
    if (text == _text) return;
    _text = text;
    _revision++;
    notifyListeners();
  }
}

class PageDrafts([final Future<void> Function()? _write]) {
  final _drafts = <String, Map<String, CommentDraft>>{};
  var _stored = false;
  Future<void> _writing = Future.value();

  Map<String, CommentDraft> of(String workspace) =>
      _drafts.putIfAbsent(workspace, () => {});

  List<Object> get revisions => [
    for (final workspace in _drafts.entries)
      for (final draft in workspace.value.entries)
        (workspace.key, draft.key, draft.value, draft.value.revision),
  ];

  void forget(String workspace) => _drafts.remove(workspace);

  Map<String, Object?> toJson() => {
    'drafts': [
      for (final MapEntry(key: workspace, value: drafts) in _drafts.entries)
        for (final MapEntry(:key, :value) in drafts.entries)
          [workspace, key, value.text],
    ],
  };

  void restore(Map<String, Object?>? json) {
    if (json?['drafts'] case final List<Object?> kept) {
      _stored = kept.isNotEmpty;
      for (final draft in kept) {
        if (draft case [
          final String workspace,
          final String key,
          final String text,
        ]) {
          of(workspace).putIfAbsent(key, () => CommentDraft(text));
        }
      }
    }
  }

  Future<void> keep() {
    final write = _write;
    final empty = _drafts.values.every((drafts) => drafts.isEmpty);
    if (write == null || empty && !_stored) return Future.value();
    _stored = true;
    return _writing = _writing.then(
      (_) => write(),
      onError: (Object _) => write(),
    );
  }
}
