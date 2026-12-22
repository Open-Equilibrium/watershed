import 'package:flutter/widgets.dart';

import '../agent/citation_text.dart';
import '../agent/composer_attachments.dart';
import '../rust/api/session.dart';
import '../text.dart';
import 'assistant_citation.dart';

typedef TakenDraft = ({DraftKey key, String text, AssistantCitation? reply});

typedef DraftKey = ({String? environment, String? thread, bool newAgent});

const DraftKey newAgentDraft = (
  environment: null,
  thread: null,
  newAgent: true,
);

class _KeptDrafts {
  final stored = <DraftKey, TextEditingValue>{};
  final files = <DraftKey, ComposerAttachments>{};
  final reviews = <DraftKey, ValueNotifier<List<BridgeReviewComment>>>{};
  final replies = <DraftKey, AssistantCitation>{};
  final dropped = <DraftKey>{};
  final live = <ComposerDrafts>{};
}

class ComposerDrafts extends ChangeNotifier {
  ComposerDrafts({
    required this.upload,
    required this.discard,
    this.resizeImages,
    DraftKey start = const (environment: null, thread: null, newAgent: false),
    ComposerDrafts? beside,
  }) : _key = start,
       _kept = beside?._kept ?? _KeptDrafts() {
    _kept.live.add(this);
    _composer.addListener(_mirror);
  }

  final AttachmentUpload upload;
  final AttachmentDiscard discard;
  final ValueGetter<bool>? resizeImages;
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
  late var _files = _newFiles();

  TextEditingController get composer => _composer;

  ComposerAttachments get attachments => _files;

  DraftKey get key => _key;

  bool get idle => _composer.text.isEmpty && _files.idle;

  ComposerDrafts? _besideAt(DraftKey key) => _kept.live
      .where((other) => !identical(other, this) && other._key == key)
      .firstOrNull;

  void _mirror() {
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

  void close() {
    _leave();
    _kept.live.remove(this);
    _composer.removeListener(_mirror);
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

  void moveTo(DraftKey next) {
    if (next == _key) return;
    _leave();
    _key = next;
    final beside = _besideAt(next);
    _files = beside?._files ?? _storedFiles.remove(next) ?? _newFiles();
    _composer = adoptController(
      _composer,
      listener: _mirror,
      create: (_) => _create(
        beside == null
            ? _stored.remove(next) ?? TextEditingValue.empty
            : textAtEnd(beside._composer.text),
      ),
    );
    notifyListeners();
  }

  ComposerAttachments _newFiles() => ComposerAttachments(
    upload: upload,
    discard: discard,
    resizeImages: resizeImages,
  );

  void _keepFiles(DraftKey target, ComposerAttachments files) {
    if (files.idle || _dropped.contains(target)) {
      _storedFiles.remove(target);
    } else {
      _storedFiles[target] = files;
    }
  }

  void drop(DraftKey key) {
    _dropped.add(key);
    _stored.remove(key);
    _storedFiles.remove(key)?.clear();
    _reviews.remove(key);
    _replies.remove(key);
  }

  void rekey(DraftKey from, DraftKey to) {
    if (from == to) return;
    if (_replies.remove(from) case final reply?) _replies[to] = reply;
    if (_reviews.remove(from) case final reviews?) _reviews[to] = reviews;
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

  void merge(DraftKey target, String draft) {
    final live = _kept.live
        .where((drafts) => drafts._key == target)
        .firstOrNull;
    if (live != null) {
      live._write(_merged(live._composer.value, draft));
    } else {
      _keep(target, _merged(_stored[target] ?? TextEditingValue.empty, draft));
    }
  }

  void write(TextEditingValue value) => _write(value);

  void replace(String text) => _write(textAtEnd(text));

  TakenDraft takeSent({bool withReply = true}) {
    final taken = (
      key: _key,
      text: _composer.text,
      reply: withReply ? reply : null,
    );
    if (taken.reply != null) replyTo(null);
    _write(TextEditingValue.empty);
    return taken;
  }

  void giveBack(TakenDraft taken, DraftKey target) {
    if (taken.reply case final reply? when !_replies.containsKey(target)) {
      replyTo(reply, draft: target);
    }
    merge(target, taken.text);
  }

  void _keep(DraftKey target, TextEditingValue value) {
    if (value.text.isEmpty || _dropped.contains(target)) {
      _stored.remove(target);
    } else {
      _stored[target] = value;
    }
  }

  void _write(TextEditingValue value) {
    if (!replaceDraft(_composer, value)) return;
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
