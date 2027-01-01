import 'dart:typed_data';

import 'package:flutter/foundation.dart' show listEquals;
import 'package:flutter/widgets.dart';

import '../agent/composer_attachments.dart';
import '../editing/line_history.dart';
import '../pasted_keys/pasted_keys.dart';
import '../rust/api/attachments.dart';
import '../rust/api/events.dart';
import '../rust/api/session.dart';
import '../text.dart';
import 'assistant_citation.dart';
import 'send_intent.dart';

const _historiesKept = 20;

typedef TakenDraft = ({DraftKey key, String text, AssistantCitation? reply});

typedef DraftKey = ({String? environment, String? thread, bool newAgent});

const DraftKey newAgentDraft = (
  environment: null,
  thread: null,
  newAgent: true,
);

typedef DraftPreview = ({String text, int attachments, int keys});

typedef DraftContent = ({
  TextEditingValue value,
  ComposerAttachments files,
  List<BridgeReviewComment> reviews,
  List<PastedKey> keys,
});

class QuestionDraft(final BridgeRequest request) {
  bool sending = false;
  bool pending = true;

  bool matches(BridgeRequest? other) {
    if (other == request) return true;
    if (other == null ||
        request.turn != other.turn ||
        request.questions.length != other.questions.length) {
      return false;
    }
    for (final (i, q) in request.questions.indexed) {
      final next = other.questions[i];
      if (q.id != next.id ||
          q.header != next.header ||
          q.question != next.question ||
          q.custom != next.custom ||
          q.multiSelect != next.multiSelect ||
          !listEquals(q.options, next.options) ||
          !listEquals(q.descriptions, next.descriptions)) {
        return false;
      }
    }
    return true;
  }

  int index = 0;
  final chosen = <String, List<String>>{};
  final typed = <String, String>{};
}

class _QueueEdit(
  final int turn,
  final String original,
  var TextEditingValue aside,
) {
  bool saving = false;
  bool queued = true;
}

class _KeptDrafts() {
  final edits = <DraftKey, _QueueEdit>{};
  final answers = <DraftKey, Map<String, QuestionDraft>>{};
  final stored = <DraftKey, TextEditingValue>{};
  final files = <DraftKey, ComposerAttachments>{};
  final reviews = <DraftKey, ValueNotifier<List<BridgeReviewComment>>>{};
  final replies = <DraftKey, AssistantCitation>{};
  final intents = <DraftKey, SendIntent>{};
  final dropped = <DraftKey>{};
  final keys = <DraftKey, PastedKeys>{};
  final keyHosts = <String, String?>{};
  final live = <ComposerDrafts>{};
  final unconfirmed = <DraftKey, ({List<Object> content, String id})>{};
  VoidCallback? changed;

  void tell() => changed?.call();
}

class ComposerDrafts({
  required final AttachmentUpload upload,
  required final AttachmentDiscard discard,
  final ValueGetter<bool>? resizeImages,
  DraftKey start = const (environment: null, thread: null, newAgent: false),
  ComposerDrafts? beside,
}) extends ChangeNotifier {
  this : _key = start, _kept = beside?._kept ?? _KeptDrafts() {
    _kept.live.add(this);
    _composer.addListener(_mirror);
  }

  TextEditingController Function(TextEditingValue value) _create =
      TextEditingController.fromValue;
  var _composer = TextEditingController();
  final _KeptDrafts _kept;
  Map<DraftKey, TextEditingValue> get _stored => _kept.stored;
  Map<DraftKey, ComposerAttachments> get _storedFiles => _kept.files;
  Map<DraftKey, ValueNotifier<List<BridgeReviewComment>>> get _reviews =>
      _kept.reviews;
  Map<DraftKey, AssistantCitation> get _replies => _kept.replies;
  Set<DraftKey> get _dropped => _kept.dropped;
  Map<DraftKey, ({List<Object> content, String id})> get unconfirmed =>
      _kept.unconfirmed;
  DraftKey _key;
  DraftPreview? _arrived;
  late var _files = _newFiles();
  final _histories = <DraftKey, LineHistory>{};

  TextEditingController get composer => _composer;

  ComposerAttachments get attachments => _files;

  DraftKey get key => _key;

  LineHistory get history {
    final history =
        _histories.remove(_key) ??
        LineHistory(together: const Duration(seconds: 1), byKind: true);
    _histories[_key] = history;
    if (_histories.length > _historiesKept) {
      _histories.remove(_histories.keys.first)!.dispose();
    }
    return history;
  }

  bool get idle => _composer.text.isEmpty && _files.idle && keys.isEmpty;

  ComposerDrafts? _besideAt(DraftKey key) => _kept.live
      .where((other) => !identical(other, this) && other._key == key)
      .firstOrNull;

  set onChanged(VoidCallback changed) => _kept.changed = changed;

  Map<DraftKey, ({String text, List<String> files})> get unsent => {
    for (final key in {
      for (final drafts in _kept.live) drafts._key,
      ..._stored.keys,
      ..._storedFiles.keys,
    })
      if (!_dropped.contains(key))
        if (_unsentAt(key) case final unsent
            when unsent.text.trim().isNotEmpty || unsent.files.isNotEmpty)
          key: unsent,
  };

  ({String text, List<String> files}) _unsentAt(DraftKey key) {
    final edit = _kept.edits[key];
    final files = _liveAt(key)?._files ?? _storedFiles[key];
    return (
      text: edit == null ? _textOf(key) : _recovered(edit, key).text,
      files: [
        if (files != null)
          for (final file in files.unsent) file.name,
      ],
    );
  }

  void restoreUnsent(DraftKey key, String text, List<String> files) {
    if (text.isNotEmpty) merge(key, text);
    if (files.isNotEmpty) {
      final held =
          _liveAt(key)?._files ?? _storedFiles.putIfAbsent(key, _newFiles);
      held.addLost(files, key.environment);
    }
    _changed();
  }

  void _mirror() {
    _kept.tell();
    if (_preview(_key) == null) unconfirmed.remove(_key);
    final value = _composer.value;
    for (final other in [..._kept.live]) {
      if (identical(other, this) ||
          other._key != _key ||
          other._composer.text == value.text) {
        continue;
      }
      other._write(textAtEnd(value.text));
    }
  }

  void release() {
    if (!_kept.live.contains(this)) return;
    _leave();
    _kept.live.remove(this);
  }

  void close() {
    release();
    _composer.removeListener(_mirror);
    for (final history in _histories.values) {
      history.dispose();
    }
    final composer = _composer;
    WidgetsBinding.instance.addPostFrameCallback((_) => composer.dispose());
  }

  void _leave() {
    if (_besideAt(_key) != null) return;
    _keep(_key, _composer.value);
    _keepFiles(_key, _files);
  }

  ValueNotifier<List<BridgeReviewComment>> reviewsOf(DraftKey key) =>
      _reviews.putIfAbsent(key, () => ValueNotifier(const []));

  SendIntent intentOf(DraftKey key) =>
      _kept.intents.putIfAbsent(key, SendIntent.new);

  PastedKeys keysOf(DraftKey key) =>
      _kept.keys.putIfAbsent(key, () => PastedKeys()..addListener(_changed));

  void _changed() {
    for (final drafts in [..._kept.live]) {
      drafts.notifyListeners();
    }
  }

  PastedKeys get keys => keysOf(_key);

  void moveKeys(DraftKey from, DraftKey to) {
    final keys = _kept.keys.remove(from);
    if (keys == null || keys.isEmpty) return;
    final there = _kept.keys[to];
    if (there == null) {
      _kept.keys[to] = keys;
      _changed();
    } else {
      there.add(keys.items);
    }
  }

  void secured(Map<PastedKey, String> files, String? environment) {
    for (final file in files.values) {
      _kept.keyHosts[file] = environment;
    }
    for (final MapEntry(key: draft, value: keys) in [..._kept.keys.entries]) {
      append(draft, keys.secure(files, _textOf(draft)));
    }
  }

  Set<String?> hostsOfKeys(String text, String? environment) => {
    for (final key in securedKeysIn(text))
      _kept.keyHosts[key.file] ?? environment,
  };

  void keepsKeys(String text, String? environment) {
    for (final key in securedKeysIn(text)) {
      _kept.keyHosts.putIfAbsent(key.file, () => environment);
    }
  }

  String _textOf(DraftKey key) =>
      (_liveAt(key)?._composer.value ?? _stored[key])?.text ?? '';

  ComposerDrafts? _liveAt(DraftKey key) =>
      _kept.live.where((drafts) => drafts._key == key).firstOrNull;

  void append(DraftKey target, String text) {
    if (text.isEmpty) return;
    final next = textAtEnd(withAppended(_textOf(target), text));
    final live = _liveAt(target);
    live == null ? _keep(target, next) : live._write(next);
  }

  AssistantCitation? get reply => _replies[_key];

  void replyTo(AssistantCitation? citation, {DraftKey? draft}) {
    final key = draft ?? _key;
    if (citation == null) {
      _replies.remove(key);
    } else if (!_dropped.contains(key)) {
      _replies[key] = citation;
    }
    for (final drafts in [..._kept.live]) {
      if (identical(drafts, this) || drafts._key == key) {
        drafts.notifyListeners();
      }
    }
  }

  String withReply(String text) => switch (reply) {
    final reply? => '${assistantCitationLink(reply)} $text',
    null => text,
  };

  void createWith(
    TextEditingController Function(TextEditingValue value) create,
  ) {
    _create = create;
    _composer = adoptController(_composer, listener: _mirror, create: create);
    notifyListeners();
  }

  DraftPreview? previewOf(DraftKey key) =>
      key == _key ? _arrived : _preview(key);

  void setAside() {
    _arrived = null;
    notifyListeners();
  }

  bool holds(DraftKey key) => (_liveAt(key) ?? this)._preview(key) != null;

  DraftPreview? _preview(DraftKey key) {
    final open = key == _key;
    final text = (open ? _composer.value : _stored[key])?.text ?? '';
    final files = open ? _files : _storedFiles[key];
    final attachments =
        (files?.items.length ?? 0) + (_reviews[key]?.value.length ?? 0);
    final keys = _kept.keys[key]?.items.length ?? 0;
    return text.trim().isEmpty && attachments == 0 && keys == 0
        ? null
        : (text: text, attachments: attachments, keys: keys);
  }

  DraftContent take(DraftKey key) {
    final reviews = reviewsOf(key);
    final keys = keysOf(key);
    final DraftContent taken;
    if (key == _key) {
      taken = (
        value: _composer.value,
        files: _files,
        reviews: reviews.value,
        keys: keys.items,
      );
      _files = _newFiles();
      _arrived = null;
      writeText(_composer, .empty);
    } else {
      taken = (
        value: _stored.remove(key) ?? .empty,
        files: _storedFiles.remove(key) ?? _newFiles(),
        reviews: reviews.value,
        keys: keys.items,
      );
    }
    reviews.value = const [];
    keys.clear();
    _kept.tell();
    notifyListeners();
    return taken;
  }

  bool restore(DraftKey key, DraftContent content) {
    if (_preview(key) != null) return false;
    reviewsOf(key).value = content.reviews;
    keysOf(key).add(content.keys);
    if (key == _key) {
      _files = content.files;
      writeText(_composer, content.value);
      _arrived = _preview(key);
    } else {
      _keep(key, content.value);
      _keepFiles(key, content.files);
    }
    notifyListeners();
    return true;
  }

  void moveTo(DraftKey next) {
    if (next == _key) return;
    _dropped.remove(next);
    final arrived = _preview(next);
    _leave();
    _key = next;
    _arrived = arrived;
    final beside = _besideAt(next);
    _files = beside?._files ?? _storedFiles.remove(next) ?? _newFiles();
    _composer = adoptController(
      _composer,
      listener: _mirror,
      create: (_) => _create(
        beside == null
            ? _stored.remove(next) ?? .empty
            : textAtEnd(beside._composer.text),
      ),
    );
    notifyListeners();
  }

  ComposerAttachments _newFiles() => ComposerAttachments(
    upload: upload,
    discard: discard,
    resizeImages: resizeImages,
  )..addListener(_kept.tell);

  void _keepFiles(DraftKey target, ComposerAttachments files) {
    _kept.tell();
    if (files.idle || _dropped.contains(target)) {
      _storedFiles.remove(target);
    } else {
      _storedFiles[target] = files;
    }
  }

  void drop(DraftKey key) {
    _kept.tell();
    _dropped.add(key);
    unconfirmed.remove(key);
    if (_liveAt(key) case final live?) {
      live._files.clear();
      live._write(.empty);
    }
    _kept.edits.remove(key);
    _kept.answers.remove(key);
    _stored.remove(key);
    _storedFiles.remove(key)?.clear();
    _reviews.remove(key);
    _kept.keys.remove(key)?.clear();
    _replies.remove(key);
    _kept.intents.remove(key);
  }

  void rekey(DraftKey from, DraftKey to) {
    if (from == to) return;
    _kept.tell();
    if (_histories.remove(from) case final history?) {
      _histories.remove(to)?.dispose();
      _histories[to] = history;
    }
    if (_replies.remove(from) case final reply?) _replies[to] = reply;
    if (_kept.intents.remove(from) case final intent?) {
      _kept.intents[to] = intent;
    }
    if (_reviews.remove(from) case final reviews?) _reviews[to] = reviews;
    moveKeys(from, to);
    if (_key == from) {
      _stored.remove(to);
      _storedFiles.remove(to);
      _key = to;
      notifyListeners();
      return;
    }
    final typed = _stored.remove(from);
    final files = _storedFiles.remove(from);
    if (files != null) _storedFiles[to] = files;
    if (typed != null) merge(to, typed.text);
  }

  QuestionDraft answersFor(DraftKey target, BridgeRequest request) => _kept
      .answers
      .putIfAbsent(target, () => {})
      .putIfAbsent(request.id, () => QuestionDraft(request));

  void retainAnswers(DraftKey target, Map<String, BridgeRequest> pending) {
    final answers = _kept.answers[target];
    if (answers == null) return;
    answers.removeWhere((id, draft) {
      if (draft.matches(pending[id])) return false;
      draft.pending = false;
      if (!draft.sending) recoverAnswer(target, draft);
      return true;
    });
    if (answers.isEmpty) _kept.answers.remove(target);
  }

  void recoverAnswer(DraftKey target, QuestionDraft draft) {
    final typed = [
      for (final question in draft.request.questions)
        if (draft.typed[question.id]?.trim() case final text?
            when text.isNotEmpty)
          text,
    ].join('\n\n');
    if (typed.isNotEmpty) merge(target, typed);
  }

  int? get editing => _kept.edits[_key]?.turn;
  bool get savingEdit => _kept.edits[_key]?.saving ?? false;

  void editQueued(int turn, String prompt) {
    if (savingEdit || editing == turn) return;
    final aside = _kept.edits[_key]?.aside ?? _composer.value;
    _kept.edits[_key] = _QueueEdit(turn, prompt, aside);
    replace(prompt);
    _changed();
  }

  void cancelEdit() {
    if (!savingEdit) _finishEdit(_key);
  }

  void queuedTurns(DraftKey target, Iterable<int> turns) {
    final edit = _kept.edits[target];
    if (edit == null) return;
    edit.queued = turns.contains(edit.turn);
    if (!edit.queued && !edit.saving) _finishEdit(target, recover: true);
  }

  Future<void> saveEdit(Future<bool> Function() save) async {
    final target = _key;
    final edit = _kept.edits[target];
    if (edit == null || edit.saving) return;
    final text = _composer.text;
    edit.saving = true;
    _changed();
    try {
      final saved = await save();
      if (saved && _textOf(target) == text) _finishEdit(target);
    } finally {
      edit.saving = false;
      if (!edit.queued) _finishEdit(target, recover: true);
      _changed();
    }
  }

  void _finishEdit(DraftKey target, {bool recover = false}) {
    final edit = _kept.edits.remove(target);
    if (edit == null) return;
    final next = recover ? _recovered(edit, target) : edit.aside;
    final live = _liveAt(target);
    live == null ? _keep(target, next) : live._write(next);
    _changed();
  }

  TextEditingValue _recovered(_QueueEdit edit, DraftKey target) {
    final text = _textOf(target);
    return text.isNotEmpty && text != edit.original
        ? _merged(edit.aside, text)
        : edit.aside;
  }

  ValueChanged<List<Uint8List>?> reserveFiles(
    DraftKey target,
    List<BridgeAttachment> files,
  ) {
    final collection =
        _liveAt(target)?._files ?? _storedFiles.putIfAbsent(target, _newFiles);
    final finish = collection.reserve(files, target.environment);
    return (bytes) => finish(_dropped.contains(target) ? null : bytes);
  }

  void merge(DraftKey target, String draft) {
    if (_dropped.contains(target)) return;
    if (_kept.edits[target] case final edit?) {
      edit.aside = _merged(edit.aside, draft);
      return;
    }
    final live = _liveAt(target);
    if (live != null) {
      live._write(_merged(live._composer.value, draft));
    } else {
      _keep(target, _merged(_stored[target] ?? .empty, draft));
    }
  }

  void write(TextEditingValue value) => _write(value);

  void replace(String text) => _write(textAtEnd(text));

  TakenDraft takeSent() {
    final taken = (key: _key, text: _composer.text, reply: reply);
    if (taken.reply != null) replyTo(null);
    final before = unconfirmed[_key];
    _write(.empty);
    if (before != null) unconfirmed[_key] = before;
    return taken;
  }

  void giveBack(TakenDraft taken, DraftKey target) {
    if (taken.reply case final reply? when !_replies.containsKey(target)) {
      replyTo(reply, draft: target);
    }
    merge(target, taken.text);
  }

  void _keep(DraftKey target, TextEditingValue value) {
    _kept.tell();
    if (value.text.isEmpty || _dropped.contains(target)) {
      _stored.remove(target);
    } else {
      _stored[target] = value;
    }
  }

  void _write(TextEditingValue value) {
    if (!writeText(_composer, value)) return;
    notifyListeners();
  }

  TextEditingValue _merged(TextEditingValue typed, String draft) {
    final bare = typed.text.trim();
    final text = bare.isEmpty
        ? draft
        : bare == draft.trim()
        ? typed.text
        : '$draft\n\n${typed.text}';
    return textAtEnd(text);
  }
}
