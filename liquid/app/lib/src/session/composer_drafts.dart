import 'dart:typed_data';

import 'package:flutter/foundation.dart' show listEquals;
import 'package:flutter/widgets.dart';

import '../agent/composer_attachments.dart';
import '../editing/line_history.dart';
import '../pasted_keys/pasted_keys.dart';
import '../random_hex.dart';
import '../rust/api/attachments.dart';
import '../rust/api/events.dart';
import '../rust/api/session.dart';
import '../text.dart';
import 'assistant_citation.dart';
import 'outgoing_message.dart';
import 'send_intent.dart';

export 'outgoing_message.dart';

const _historiesKept = 20;

const DraftKey newAgentDraft = (
  environment: null,
  thread: null,
  newAgent: true,
);

typedef DraftPreview = ({String text, int attachments, int keys});

typedef DraftContent = ({
  TextEditingValue value,
  ComposerAttachments files,
  OutgoingMessage message,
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
  final parked = <DraftKey, Map<int, (String, TextEditingValue)>>{};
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
  AgentCreation? creation;
  final unconfirmed = <DraftKey, OutgoingMessage>{};
  final sending = <OutgoingMessage, ComposerAttachments?>{};
  final waiting = <OutgoingMessage>{};
  final planned = <DraftKey, OutgoingMessage>{};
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
  DraftKey _key;
  DraftPreview? _arrived;
  late var _files = _newFiles();
  final _histories = <DraftKey, LineHistory>{};

  TextEditingController get composer => _composer;

  ComposerAttachments get attachments => _files;

  DraftKey get key => _key;

  AgentCreation? get creation => _kept.creation;

  void setCreation(OutgoingMessage message, AgentCreation? value) {
    _kept.creation = message.creation = value;
    _kept.tell();
  }

  void checkedCreation(SendAttempt? at, {required bool listed}) {
    if (at == null) return;
    _kept.waiting.removeWhere((pending) {
      if (pending.creation?.at != at) return false;
      if (listed && pending.unknown) return true;
      pending.creation = null;
      pending.unknown = false;
      return false;
    });
    _kept.tell();
  }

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

  bool get idle => _files.idle && _available(_key) && pending(_key).isEmpty;

  bool _available(DraftKey key) =>
      !_kept.edits.containsKey(key) &&
      _replies[key] == null &&
      _preview(key) == null;

  ComposerAttachments? _filesAt(DraftKey key) =>
      _liveAt(key)?._files ?? _storedFiles[key];

  Iterable<OutgoingMessage> pending(DraftKey key) =>
      _kept.sending.keys.followedBy(_kept.waiting).where((m) => m.key == key);

  Iterable<OutgoingMessage> get waiting =>
      _kept.waiting.where((m) => m.key == _key);

  bool get canRecover => _available(_key);

  void recover(OutgoingMessage message) {
    if (message.key != _key || !canRecover || !_kept.waiting.remove(message)) {
      return;
    }
    restoreUnsent(message);
  }

  ComposerDrafts? _besideAt(DraftKey key) => _kept.live
      .where((other) => !identical(other, this) && other._key == key)
      .firstOrNull;

  set onChanged(VoidCallback changed) => _kept.changed = changed;

  Map<DraftKey, OutgoingMessage> get unsent => {
    for (final key in {
      for (final drafts in _kept.live) drafts._key,
      ..._kept.parked.keys,
      ..._kept.edits.keys,
      ..._stored.keys,
      ..._storedFiles.keys,
      for (final entry in _reviews.entries)
        if (entry.value.value.isNotEmpty) entry.key,
      for (final entry in _kept.intents.entries)
        if (entry.value.threads.value.isNotEmpty) entry.key,
      for (final message in _kept.sending.keys.followedBy(_kept.waiting))
        message.key,
    })
      if (!_dropped.contains(key))
        if (_unsentAt(key) case final unsent
            when !unsent.empty ||
                pending(key).isNotEmpty ||
                revisions(key).isNotEmpty)
          key: unsent,
  };

  OutgoingMessage _unsentAt(DraftKey key) {
    final value = _kept.edits[key]?.aside ?? _valueOf(key);
    final intent = _kept.intents[key];
    final message = OutgoingMessage(
      key,
      value.text,
      reply: _replies[key],
      files: [
        for (final item
            in _filesAt(key)?.unsent ?? const <ComposerAttachment>[])
          item.name,
      ],
      reviewComments: _reviews[key]?.value ?? const [],
      threads: intent?.threads.value ?? const [],
      fresh: intent?.fresh ?? false,
      keepHistory: intent?.keepHistory ?? false,
    );
    if (!message.empty) {
      _identify(message);
      _kept.planned[key] = message;
    }
    return message;
  }

  void restoreUnsent(
    OutgoingMessage message, {
    DraftKey? owner,
    bool wait = false,
  }) {
    final key = message.key;
    if (_dropped.contains(key) || message.empty) return;
    _kept.creation ??= message.creation;
    if (wait || !_available(key)) {
      if (message.attachments.isNotEmpty) {
        _filesAt(key)?.waitForDraft(message.attachments);
      }
      _kept.waiting.add(message);
    } else {
      if (message.reattach case final reattach?) {
        reattach();
      } else if (message.attachments.isNotEmpty) {
        _filesAt(key)?.release(message.attachments, delivered: false);
      } else if (message.files.isNotEmpty) {
        (_filesAt(key) ?? _storedFiles.putIfAbsent(key, _newFiles)).addLost(
          message.files,
          key.environment,
        );
      }
      if (message.text.isNotEmpty) {
        final live = _liveAt(key);
        final value = textAtEnd(message.text);
        live == null ? _keep(key, value) : live._write(value);
      }
      _context(key, message, owner);
    }
    _kept.tell();
    _changed();
  }

  void _context(DraftKey key, OutgoingMessage message, DraftKey? owner) {
    if (message.reviewComments.isNotEmpty) {
      reviewsOf(owner ?? key).value = message.reviewComments;
    }
    if (message.threads.isNotEmpty) {
      intentOf(owner ?? key).threads.value = message.threads;
    }
    if (message.fresh) intentOf(key).startFresh();
    if (message.keepHistory) intentOf(key).keepHistory = true;
    if (message.reply case final reply?) _replies[key] = reply;
    if (message.id != null) _kept.unconfirmed[key] = message;
  }

  void _mirror() {
    _kept.tell();
    if (editing == null && _preview(_key) == null) {
      _kept.unconfirmed.remove(_key);
      _kept.planned.remove(_key);
      if (_arrived != null) notifyListeners();
    }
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
      _reviews.putIfAbsent(
        key,
        () =>
            ValueNotifier<List<BridgeReviewComment>>(const [])
              ..addListener(_kept.tell),
      );

  SendIntent intentOf(DraftKey key) => _kept.intents.putIfAbsent(
    key,
    () => SendIntent()
      ..addListener(_kept.tell)
      ..threads.addListener(_kept.tell),
  );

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

  TextEditingValue _valueOf(DraftKey key) =>
      _liveAt(key)?._composer.value ?? _stored[key] ?? .empty;

  String _textOf(DraftKey key) => _valueOf(key).text;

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
    _kept.tell();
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

  DraftPreview? previewOf(DraftKey key) {
    final preview = _preview(key);
    return key == _key && preview != null ? _arrived : preview;
  }

  void setAside() {
    _arrived = null;
    notifyListeners();
  }

  bool holds(DraftKey key) => _preview(key) != null || pending(key).isNotEmpty;

  DraftPreview? _preview(DraftKey key) {
    final text = _textOf(key);
    final attachments =
        (_filesAt(key)?.unsent.length ?? 0) +
        (_reviews[key]?.value.length ?? 0) +
        (_kept.intents[key]?.threads.value.length ?? 0);
    final keys = _kept.keys[key]?.items.length ?? 0;
    return text.trim().isEmpty && attachments == 0 && keys == 0
        ? null
        : (text: text, attachments: attachments, keys: keys);
  }

  DraftContent take(DraftKey key) {
    final keys = keysOf(key);
    final DraftContent taken = (
      value: _valueOf(key),
      files: _filesAt(key) ?? _newFiles(),
      message: _unsentAt(key),
      keys: keys.items,
    );
    if (key.newAgent) _kept.creation = null;
    _kept.unconfirmed.remove(key);
    _kept.planned.remove(key);
    _replies.remove(key);
    reviewsOf(key).value = const [];
    intentOf(key).threads.value = const [];
    if (key == _key) {
      _files = _newFiles();
      _arrived = null;
      writeText(_composer, .empty);
    } else {
      _stored.remove(key);
      _storedFiles.remove(key);
    }
    keys.clear();
    _kept.tell();
    notifyListeners();
    return taken;
  }

  bool restore(DraftKey key, DraftContent content) {
    if (_preview(key) != null) return false;
    _kept.creation ??= content.message.creation;
    _context(key, content.message, key);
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
    _kept.planned.remove(key);
    _kept.waiting.removeWhere((m) => m.key == key);
    if (key.newAgent) _kept.creation = null;
    _kept.unconfirmed.remove(key);
    if (_liveAt(key) case final live?) {
      live._files.clear();
      live._write(.empty);
    }
    _kept.parked.remove(key);
    _kept.edits.remove(key);
    _kept.answers.remove(key);
    _stored.remove(key);
    _storedFiles.remove(key)?.clear();
    _reviews.remove(key);
    _kept.keys.remove(key)?.clear();
    _replies.remove(key);
    _kept.intents.remove(key);
  }

  void handoff(DraftKey from, DraftKey to) {
    if (from == to || _dropped.contains(to)) return;
    final waiting = _kept.waiting.where((m) => m.key == from).toList();
    final edits = revisions(from).toList();
    final source = _liveAt(from) ?? this;
    final content = source.take(from);
    _kept.edits.remove(from);
    _kept.parked.remove(from);
    if (content.keys.isNotEmpty) keysOf(from).add(content.keys);
    for (final message in _kept.sending.keys) {
      if (message.key != from) continue;
      message.key = to;
      _kept.sending[message] ??= content.files;
    }
    content.files.clear();
    restoreUnsent(content.message..key = to);
    for (final message in waiting) {
      _kept.waiting.remove(message);
      restoreUnsent(OutgoingMessage.restore(to, message.toJson()));
    }
    restoreRevisions(to, edits);
  }

  void rekey(DraftKey from, DraftKey to) {
    if (from == to) return;
    _kept.tell();
    for (final message in pending(from).toList()) {
      message.key = to;
    }
    if (_kept.unconfirmed.remove(from) case final message?) {
      _kept.unconfirmed[to] = message..key = to;
    }
    if (_kept.planned.remove(from) case final planned?) {
      _kept.planned[to] = planned..key = to;
    }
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
  String? get originalPrompt => _kept.edits[_key]?.original;
  bool get savingEdit => _kept.edits[_key]?.saving ?? false;

  Iterable<List<Object>> revisions(DraftKey key) sync* {
    if (_kept.parked[key] case final parked?) {
      for (final MapEntry(key: turn, value: (original, value))
          in parked.entries) {
        yield [turn, original, value.text];
      }
    }
    final edit = _kept.edits[key];
    if (edit != null && edit.original != _textOf(key)) {
      yield [edit.turn, edit.original, _textOf(key)];
    }
  }

  void restoreRevisions(DraftKey key, List saved) {
    final parked = _kept.parked[key] ??= {};
    for (final item in saved) {
      if (item case [int turn, String original, String text]) {
        if (parked.containsKey(turn) || _kept.edits[key]?.turn == turn) {
          restoreUnsent(OutgoingMessage(key, text));
        } else {
          parked[turn] = (original, textAtEnd(text));
        }
      }
    }
  }

  void editQueued(int turn, String prompt) {
    if (savingEdit || editing == turn) return;
    final current = _kept.edits[_key];
    if (current != null && current.original != _composer.text) {
      (_kept.parked[_key] ??= {})[current.turn] = (
        current.original,
        _composer.value,
      );
    }
    final (original, value) =
        _kept.parked[_key]?.remove(turn) ?? (prompt, textAtEnd(prompt));
    _kept.edits[_key] = _QueueEdit(
      turn,
      original,
      current?.aside ?? _composer.value,
    );
    _write(value);
    _changed();
  }

  void cancelEdit() {
    if (!savingEdit) _finishEdit(_key);
  }

  void queuedTurns(DraftKey target, Iterable<int> turns) {
    final parked = _kept.parked[target];
    if (parked != null) {
      for (final turn
          in parked.keys.where((n) => !turns.contains(n)).toList()) {
        final text = parked.remove(turn)!.$2.text;
        if (text.isNotEmpty) restoreUnsent(OutgoingMessage(target, text));
      }
      if (parked.isEmpty) _kept.parked.remove(target);
    }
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
    final text = _textOf(target);
    final live = _liveAt(target);
    live == null ? _keep(target, edit.aside) : live._write(edit.aside);
    if (recover && text.isNotEmpty && text != edit.original) {
      restoreUnsent(OutgoingMessage(target, text));
    }
    _changed();
  }

  void Function(String?, List<Uint8List>) reserveRewind(
    DraftKey target,
    List<BridgeAttachment> files,
  ) {
    ValueChanged<List<Uint8List>?> reserve() =>
        (_filesAt(target) ?? _storedFiles.putIfAbsent(target, _newFiles))
            .reserve(files, target.environment);
    var finish = files.isEmpty ? null : reserve();
    return (text, bytes) {
      if (text == null || _dropped.contains(target) || !_available(target)) {
        finish?.call(null);
        finish = null;
      }
      if (text == null || _dropped.contains(target)) return;
      restoreUnsent(
        OutgoingMessage(
          target,
          text == attachmentOnlyPrompt ? '' : text,
          files: [for (final file in files) file.name],
          reattach: files.isEmpty ? null : () => (finish ?? reserve())(bytes),
        ),
      );
    };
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

  void takeSent() {
    if (reply != null) replyTo(null);
    _write(.empty);
  }

  void _identify(OutgoingMessage message) {
    final key = message.key;
    final prior = _kept.unconfirmed[key];
    if (key.newAgent) message.creation = creation;
    message.retryIfUnchanged(prior);
    if (message.id == null) message.retryIfUnchanged(_kept.planned[key]);
    if (message.id == null && prior != null) {
      message.targets.addEntries(
        prior.targets.entries.where((e) => e.value.sent != null),
      );
    }
    message.id ??= 'msg-${randomHex(12)}';
  }

  void sending(OutgoingMessage message) {
    _identify(message);
    _kept.planned.remove(message.key);
    final prior = _kept.unconfirmed.remove(message.key);
    if (message.key.newAgent &&
        prior != null &&
        prior.unknown &&
        _stored[message.key]?.text == prior.text) {
      _stored.remove(message.key);
    }
    _kept.sending[message] = null;
    _kept.tell();
  }

  void finished(
    OutgoingMessage message,
    bool sent, {
    DraftKey? owner,
    bool wait = false,
  }) {
    if (!_kept.sending.containsKey(message)) return;
    final moved = _kept.sending.remove(message);
    message.dispatching = false;
    if (moved != null) {
      moved.release(message.attachments, delivered: sent);
      if (!sent) {
        restoreUnsent(OutgoingMessage.restore(message.key, message.toJson()));
      }
    } else if (sent || _dropped.contains(message.key)) {
      if (message.attachments.isNotEmpty) {
        _filesAt(message.key)?.release(message.attachments, delivered: sent);
      }
    } else if (owner != null) {
      restoreUnsent(message, owner: owner, wait: wait);
    } else if (message.unknown || message.targets.isNotEmpty) {
      _kept.unconfirmed[message.key] = message;
    }
    _kept.tell();
  }

  void cancelPending() {
    for (final message in _kept.sending.keys) {
      message.cancelled = true;
    }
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
