import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';

import '../rust/api/attachments.dart';
import '../workspace/media_block.dart';

const _maxFiles = 100;
const _maxImageBytes = 10 * 1024 * 1024;
const _maxFileBytes = 50 * 1024 * 1024;
const _maxImageTotalBytes = 80 * 1024 * 1024;
const _imageTypes = {'image/gif', 'image/jpeg', 'image/png', 'image/webp'};

const attachmentOnlyPrompt =
    '[User attached one or more files without additional text. '
    'Respond using the conversation context and the attached files.]';

enum ComposerAttachmentState { uploading, ready, failed }

class ComposerAttachment {
  const ComposerAttachment({
    required this.key,
    required this.name,
    required this.mimeType,
    required this.size,
    required this.kind,
    required this.environment,
    required this.state,
    this.uploaded,
    this.reason,
  });

  final int key;
  final String name;
  final String mimeType;
  final int size;
  final BridgeAttachmentKind kind;

  final String? environment;
  final ComposerAttachmentState state;
  final BridgeAttachment? uploaded;
  final String? reason;

  String get id => uploaded!.id;

  bool get image => kind == BridgeAttachmentKind.image;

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
    environment: environment,
    state: state ?? this.state,
    uploaded: uploaded ?? this.uploaded,
    reason: reason,
  );
}

typedef AttachmentUpload = Future<BridgeAttachment> Function(
  String? environment,
  BridgeAttachmentKind kind,
  String name,
  String mimeType,
  Uint8List bytes,
);
typedef AttachmentDiscard = Future<void> Function(
  String? environment,
  String id,
);

class ComposerAttachments extends ChangeNotifier {
  ComposerAttachments({required this.upload, required this.discard});

  final AttachmentUpload upload;
  final AttachmentDiscard discard;
  final List<ComposerAttachment> _items = [];
  final Map<int, Uint8List> _bytes = {};
  final _paths = <int, String>{};
  var _keys = 0;
  var _adding = 0;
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

  bool get canSend => !uploading && !failed;

  bool get settled => canSend && _adding == 0;

  bool get idle => _items.isEmpty && _adding == 0;

  bool elsewhere(String? environment) =>
      _items.any((item) => item.environment != environment);

  Future<List<String>> add(
    Future<List<MediaSource>> sources,
    String? environment,
  ) {
    _adding++;
    return _add(sources, environment).whenComplete(() => _adding--);
  }

  Future<List<String>> _add(
    Future<List<MediaSource>> sources,
    String? environment,
  ) async {
    final refused = <String>[];
    for (final source in await sources) {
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
      if (kind == BridgeAttachmentKind.file && source.path != null) {
        _paths[key] = source.path!;
      }
      _items.add(
        ComposerAttachment(
          key: key,
          name: source.name,
          mimeType: mimeType,
          size: bytes.length,
          kind: kind,
          environment: environment,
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
    _release(key);
    notifyListeners();
    if (item.uploaded case final uploaded?) {
      await discard(
        item.environment,
        uploaded.id,
      ).then((_) {}, onError: (Object _) {});
    }
  }

  void clear() {
    for (final item in items) {
      unawaited(remove(item.key));
    }
  }

  void forget(List<BridgeAttachment> sent) {
    final ids = {for (final attachment in sent) attachment.id};
    _items.removeWhere((item) {
      final gone = ids.contains(item.uploaded?.id);
      if (gone) _release(item.key);
      return gone;
    });
    notifyListeners();
  }

  Future<Uint8List> contentOf(int key) async =>
      _bytes[key] ?? await File(_paths[key]!).readAsBytes();

  Uint8List? imageOf(ComposerAttachment item) =>
      item.image ? _bytes[item.key] : null;

  Future<void> redraw(int key, String name, Uint8List bytes) async {
    final item = _find(key);
    if (item == null || bytes.length > _maxImageBytes) {
      throw StateError('The drawing does not fit.');
    }
    final mimeType = _mimeTypeOf(name);
    final uploaded = await upload(
      item.environment,
      item.kind,
      name,
      mimeType,
      bytes,
    );
    final now = _find(key);
    if (now == null || _closed) {
      unawaited(discard(item.environment, uploaded.id).catchError((_) {}));
      return;
    }
    _bytes[key] = bytes;
    _items[_items.indexOf(now)] = ComposerAttachment(
      key: key,
      name: name,
      mimeType: mimeType,
      size: bytes.length,
      kind: item.kind,
      environment: item.environment,
      state: ComposerAttachmentState.ready,
      uploaded: uploaded,
    );
    notifyListeners();
    if (now.uploaded case final before?) {
      unawaited(discard(item.environment, before.id).catchError((_) {}));
    }
  }

  void _release(int key) {
    _bytes.remove(key);
    _paths.remove(key);
  }

  Future<void> _upload(int key) async {
    final item = _find(key);
    final bytes = _bytes[key];
    if (item == null || bytes == null) return;
    try {
      final uploaded = await upload(
        item.environment,
        item.kind,
        item.name,
        item.mimeType,
        bytes,
      );
      if (_find(key) == null) {
        unawaited(discard(item.environment, uploaded.id).catchError((_) {}));
        return;
      }
      if (_paths.containsKey(key)) _bytes.remove(key);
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
