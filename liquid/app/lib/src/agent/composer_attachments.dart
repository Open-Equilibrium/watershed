import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';

import '../rust/api/attachments.dart';
import '../workspace/media_block.dart';

/// T3's limits for one message (T3 Code's attachment contract); Meta-Harness refuses the same.
const _maxFiles = 100;
const _maxImageBytes = 10 * 1024 * 1024;
const _maxFileBytes = 50 * 1024 * 1024;
const _maxImageTotalBytes = 80 * 1024 * 1024;
const _imageTypes = {'image/gif', 'image/jpeg', 'image/png', 'image/webp'};

/// What T3 sends in place of an empty message when files alone are attached.
const attachmentOnlyPrompt =
    '[User attached one or more files without additional text. '
    'Respond using the conversation context and the attached files.]';

enum ComposerAttachmentState { uploading, ready, failed }

/// A file the next message will send, as the composer shows it.
class ComposerAttachment {
  const ComposerAttachment({
    required this.key,
    required this.name,
    required this.mimeType,
    required this.size,
    required this.kind,
    required this.address,
    required this.state,
    this.uploaded,
    this.reason,
  });

  final int key;
  final String name;
  final String mimeType;
  final int size;
  final BridgeAttachmentKind kind;

  /// The agent host the bytes went to; a message sends only to that host.
  final String? address;
  final ComposerAttachmentState state;
  final BridgeAttachment? uploaded;
  final String? reason;

  String get id => uploaded!.id;

  ComposerAttachment _moved({
    ComposerAttachmentState? state,
    BridgeAttachment? uploaded,
    String? reason,
  }) => ComposerAttachment(
    key: key,
    name: name,
    mimeType: mimeType,
    size: size,
    kind: kind,
    address: address,
    state: state ?? this.state,
    uploaded: uploaded ?? this.uploaded,
    reason: reason,
  );
}

typedef AttachmentUpload = Future<BridgeAttachment> Function(
  String? address,
  BridgeAttachmentKind kind,
  String name,
  String mimeType,
  Uint8List bytes,
);
typedef AttachmentDiscard = Future<void> Function(String? address, String id);

/// The files a composer holds for its next message, uploaded as they are added (T3 Code's composer
/// attachments). Bytes are kept only until their upload succeeds or the file is removed.
class ComposerAttachments extends ChangeNotifier {
  ComposerAttachments({required this.upload, required this.discard});

  final AttachmentUpload upload;
  final AttachmentDiscard discard;
  final List<ComposerAttachment> _items = [];
  final Map<int, Uint8List> _bytes = {};
  var _keys = 0;
  var _closed = false;

  @override
  void dispose() {
    _closed = true;
    super.dispose();
  }

  List<ComposerAttachment> get items => List.unmodifiable(_items);

  List<BridgeAttachment> get ready => [
    for (final item in _items)
      if (item.state == ComposerAttachmentState.ready) item.uploaded!,
  ];

  bool get uploading =>
      _items.any((item) => item.state == ComposerAttachmentState.uploading);

  bool get failed =>
      _items.any((item) => item.state == ComposerAttachmentState.failed);

  /// A message may go only when every file is uploaded; a failed one must be retried or removed.
  bool get canSend => !uploading && !failed;

  /// Whether a file was uploaded to an agent host other than [address], which T3 cannot send from.
  bool elsewhere(String? address) =>
      _items.any((item) => item.address != address);

  /// Adds the files and starts their uploads; returns why each refused file was not added.
  Future<List<String>> add(List<MediaSource> sources, String? address) async {
    final refused = <String>[];
    for (final source in sources) {
      final mimeType = _mimeTypeOf(source.name);
      final kind = _imageTypes.contains(mimeType)
          ? BridgeAttachmentKind.image
          : BridgeAttachmentKind.file;
      final reason = _refusal(source.name, kind, source.size);
      if (reason != null) {
        refused.add(reason);
        continue;
      }
      final bytes = source.bytes ?? await File(source.path!).readAsBytes();
      final key = _keys++;
      _bytes[key] = bytes;
      _items.add(
        ComposerAttachment(
          key: key,
          name: source.name,
          mimeType: mimeType,
          size: bytes.length,
          kind: kind,
          address: address,
          state: ComposerAttachmentState.uploading,
        ),
      );
      notifyListeners();
      unawaited(_upload(key));
    }
    return refused;
  }

  Future<void> retry(int key) async {
    _replace(key, state: ComposerAttachmentState.uploading, reason: '');
    await _upload(key);
  }

  Future<void> remove(int key) async {
    final item = _find(key);
    if (item == null) return;
    _items.remove(item);
    _bytes.remove(key);
    notifyListeners();
    if (item.uploaded case final uploaded?) {
      // T3 sweeps stale uploads itself, so a failed discard only leaves the file there a while.
      try {
        await discard(item.address, uploaded.id);
      } on Object {
        // Best effort, as the comment above says.
      }
    }
  }

  /// Drops every file without discarding it; a sent message has taken them.
  void clear() {
    _items.clear();
    _bytes.clear();
    notifyListeners();
  }

  Future<void> _upload(int key) async {
    final item = _find(key);
    final bytes = _bytes[key];
    if (item == null || bytes == null) return;
    try {
      final uploaded = await upload(
        item.address,
        item.kind,
        item.name,
        item.mimeType,
        bytes,
      );
      if (_find(key) == null) {
        // Removed while it uploaded: T3 must not keep the bytes.
        unawaited(discard(item.address, uploaded.id).catchError((_) {}));
        return;
      }
      _bytes.remove(key);
      _replace(
        key,
        state: ComposerAttachmentState.ready,
        uploaded: uploaded,
        reason: null,
      );
    } on Object {
      if (_find(key) == null) return;
      _replace(
        key,
        state: ComposerAttachmentState.failed,
        reason: 'Upload failed',
      );
    }
  }

  String? _refusal(String name, BridgeAttachmentKind kind, int size) {
    if (_items.length >= _maxFiles) {
      return 'You can attach up to $_maxFiles files per message.';
    }
    if (size == 0) return "'$name' is empty or could not be read.";
    final limit = kind == BridgeAttachmentKind.image
        ? _maxImageBytes
        : _maxFileBytes;
    if (size > limit) {
      return "'$name' exceeds the ${limit ~/ (1024 * 1024)} MB attachment limit.";
    }
    if (kind == BridgeAttachmentKind.image) {
      final images = _items.where((i) => i.kind == BridgeAttachmentKind.image);
      final total = images.fold<int>(size, (sum, i) => sum + i.size);
      if (total > _maxImageTotalBytes) {
        return 'Images can total up to 80 MiB per message or question response. '
            'Use smaller images or send fewer at once.';
      }
    }
    return null;
  }

  ComposerAttachment? _find(int key) {
    for (final item in _items) {
      if (item.key == key) return item;
    }
    return null;
  }

  void _replace(
    int key, {
    required ComposerAttachmentState state,
    BridgeAttachment? uploaded,
    String? reason,
  }) {
    final item = _find(key);
    // An upload can finish after its composer is gone.
    if (item == null || _closed) return;
    _items[_items.indexOf(item)] = item._moved(
      state: state,
      uploaded: uploaded,
      reason: reason,
    );
    notifyListeners();
  }
}

String _mimeTypeOf(String name) {
  final mime = mediaTypeOf(name);
  return mime.isEmpty ? 'application/octet-stream' : mime;
}
