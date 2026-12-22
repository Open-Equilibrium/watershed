import 'package:flutter/widgets.dart';

import '../agent/citation_text.dart';
import '../agent/composer_attachments.dart';
import '../rust/api/session.dart';
import '../text.dart';

typedef DraftKey = ({String? environment, String? thread, bool newAgent});

const DraftKey newAgentDraft = (
  environment: null,
  thread: null,
  newAgent: true,
);

typedef DraftPreview = ({String text, int attachments});

typedef DraftContent = ({
  TextEditingValue value,
  ComposerAttachments files,
  List<BridgeReviewComment> reviews,
});

class ComposerDrafts extends ChangeNotifier {
  ComposerDrafts({
    required this.upload,
    required this.discard,
    DraftKey start = const (environment: null, thread: null, newAgent: false),
  }) : _key = start;

  final AttachmentUpload upload;
  final AttachmentDiscard discard;
  TextEditingController Function(TextEditingValue value) _create =
      TextEditingController.fromValue;
  var _composer = TextEditingController();
  final _stored = <DraftKey, TextEditingValue>{};
  final _storedFiles = <DraftKey, ComposerAttachments>{};
  final _reviews = <DraftKey, ValueNotifier<List<BridgeReviewComment>>>{};
  final _dropped = <DraftKey>{};
  DraftKey _key;
  DraftPreview? _arrived;
  late var _files = _newFiles();

  TextEditingController get composer => _composer;

  ComposerAttachments get attachments => _files;

  DraftKey get key => _key;

  ValueNotifier<List<BridgeReviewComment>> reviewsOf(DraftKey key) =>
      _reviews.putIfAbsent(key, () => ValueNotifier(const []));

  void createWith(
    TextEditingController Function(TextEditingValue value) create,
  ) {
    _create = create;
    _composer = adoptController(_composer, create: create);
    notifyListeners();
  }

  DraftPreview? previewOf(DraftKey key) =>
      key == _key ? _arrived : _preview(key);

  DraftPreview? _preview(DraftKey key) {
    final open = key == _key;
    final text = (open ? _composer.value : _stored[key])?.text ?? '';
    final files = open ? _files : _storedFiles[key];
    final attachments =
        (files?.items.length ?? 0) + (_reviews[key]?.value.length ?? 0);
    return text.trim().isEmpty && attachments == 0
        ? null
        : (text: text, attachments: attachments);
  }

  DraftContent take(DraftKey key) {
    final reviews = reviewsOf(key);
    final DraftContent taken;
    if (key == _key) {
      taken = (value: _composer.value, files: _files, reviews: reviews.value);
      _files = _newFiles();
      _arrived = null;
      replaceDraft(_composer, TextEditingValue.empty);
    } else {
      taken = (
        value: _stored.remove(key) ?? TextEditingValue.empty,
        files: _storedFiles.remove(key) ?? _newFiles(),
        reviews: reviews.value,
      );
    }
    reviews.value = const [];
    notifyListeners();
    return taken;
  }

  bool restore(DraftKey key, DraftContent content) {
    if (_preview(key) != null) return false;
    reviewsOf(key).value = content.reviews;
    if (key == _key) {
      _files = content.files;
      replaceDraft(_composer, content.value);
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
    final arrived = _preview(next);
    _keep(_key, _composer.value);
    _keepFiles(_key, _files);
    _key = next;
    _arrived = arrived;
    _files = _storedFiles.remove(next) ?? _newFiles();
    _composer = adoptController(
      _composer,
      create: (_) => _create(_stored.remove(next) ?? TextEditingValue.empty),
    );
    notifyListeners();
  }

  ComposerAttachments _newFiles() =>
      ComposerAttachments(upload: upload, discard: discard);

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
  }

  void rekey(DraftKey from, DraftKey to) {
    if (from == to) return;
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
    if (target == _key) {
      _write(_merged(_composer.value, draft));
    } else {
      _keep(target, _merged(_stored[target] ?? TextEditingValue.empty, draft));
    }
  }

  void write(TextEditingValue value) => _write(value);

  void replace(String text) => _write(textAtEnd(text));

  ({DraftKey key, String text}) takeSent() {
    final taken = (key: _key, text: _composer.text);
    _write(TextEditingValue.empty);
    return taken;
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
