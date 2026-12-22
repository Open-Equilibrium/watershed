import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';

import '../media_type.dart';
import '../rust/api/attachments.dart';
import '../workspace/media_block.dart';
import 'image_fit.dart';

const _maxFiles = 100;
const _maxImageBytes = 10 * 1024 * 1024;
const _maxFileBytes = 50 * 1024 * 1024;
const _maxImageTotalBytes = 80 * 1024 * 1024;
const _maxImageSourceBytes = 50 * 1024 * 1024;
final _heic = RegExp(r'\.hei[cf]$', caseSensitive: false);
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
  ComposerAttachments({
    required this.upload,
    required this.discard,
    this.fit = fitImage,
    this.resizeImages,
  });

  final ImageFit fit;
  final ValueGetter<bool>? resizeImages;

  final AttachmentUpload upload;
  final AttachmentDiscard discard;
  final List<ComposerAttachment> _items = [];
  final Map<int, Uint8List> _bytes = {};
  final _paths = <int, String>{};
  final _sending = <String, String?>{};
  var _keys = 0;
  var _adding = 0;
  var _closed = false;

  @override
  void dispose() {
    _closed = true;
    super.dispose();
  }

  List<ComposerAttachment> get items => List.unmodifiable(_items);

  List<ComposerAttachment> get unsent => [
    for (final item in _items)
      if (!_sending.containsKey(item.uploaded?.id)) item,
  ];

  List<BridgeAttachment> get ready => [
    for (final item in unsent)
      if (item.state == ComposerAttachmentState.ready) item.uploaded!,
  ];

  bool get uploading =>
      _adding > 0 ||
      _items.any((item) => item.state == ComposerAttachmentState.uploading);

  bool get failed =>
      _items.any((item) => item.state == ComposerAttachmentState.failed);

  bool get canSend => !uploading && !failed;

  bool get idle => _items.isEmpty && _adding == 0;

  bool elsewhere(String? environment) =>
      _items.any((item) => item.environment != environment);

  Future<List<String>> add(
    Future<List<MediaSource>> sources,
    String? environment,
  ) {
    _countAdding(1);
    return _add(sources, environment).whenComplete(() => _countAdding(-1));
  }

  void _countAdding(int change) {
    _adding += change;
    if (!_closed) notifyListeners();
  }

  Future<List<String>> _add(
    Future<List<MediaSource>> sources,
    String? environment,
  ) async {
    final refused = <String>[];
    for (final source in await sources) {
      final fits = _fits(source);
      var reason = _refusal(_items, source.name, fits ? 1 : source.size);
      if (reason != null) {
        refused.add(reason);
        continue;
      }
      var name = source.name;
      var bytes = source.bytes ?? await File(source.path!).readAsBytes();
      if (fits) {
        try {
          (name, bytes) = await _fitted(name, bytes);
          reason = _refusal(_items, name, bytes.length);
        } on ImageRefused catch (error) {
          reason = switch (error.reason) {
            ImageRefusal.unreadable => _unreadable(name),
            ImageRefusal.tooLarge => _tooLarge(name, _maxImageBytes),
          };
        }
        if (reason != null) {
          refused.add(reason);
          continue;
        }
      }
      final item = _itemOf(name, bytes, environment);
      if (item.kind == BridgeAttachmentKind.file && source.path != null) {
        _paths[item.key] = source.path!;
      }
      _take(item, bytes);
    }
    return refused;
  }

  static bool _fits(MediaSource source) =>
      source.size > 0 &&
      source.size <= _maxImageSourceBytes &&
      (_kindOf(source.name) == BridgeAttachmentKind.image ||
          _heic.hasMatch(source.name));

  Future<(String, Uint8List)> _fitted(String name, Uint8List bytes) async {
    final fitted = await fit(
      bytes,
      resize: resizeImages?.call() ?? true,
      maxBytes: _maxImageBytes,
    );
    if (fitted == null) return (name, bytes);
    if (!fitted.jpeg || _mimeTypeOf(name) == 'image/jpeg') {
      return (name, fitted.bytes);
    }
    final dot = name.lastIndexOf('.');
    return ('${dot > 0 ? name.substring(0, dot) : name}.jpg', fitted.bytes);
  }

  List<String> addAllOrNone(
    List<({String name, Uint8List bytes})> files,
    String? environment,
  ) {
    final taken = <(ComposerAttachment, Uint8List)>[];
    final refused = <String>{};
    for (final (:name, :bytes) in files) {
      final reason = _refusal(
        [..._items, for (final (item, _) in taken) item],
        name,
        bytes.length,
      );
      if (reason != null) {
        refused.add(reason);
      } else {
        taken.add((_itemOf(name, bytes, environment), bytes));
      }
    }
    if (refused.isEmpty) {
      for (final (item, bytes) in taken) {
        _take(item, bytes);
      }
    }
    return [...refused];
  }

  ComposerAttachment _itemOf(
    String name,
    Uint8List bytes,
    String? environment,
  ) => ComposerAttachment(
    key: _keys++,
    name: name,
    mimeType: _mimeTypeOf(name),
    size: bytes.length,
    kind: _kindOf(name),
    environment: environment,
    state: ComposerAttachmentState.uploading,
  );

  void _take(ComposerAttachment item, Uint8List bytes) {
    _bytes[item.key] = bytes;
    _items.add(item);
    notifyListeners();
    unawaited(_upload(item.key));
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
    await _discardUpload(item);
  }

  void clear() {
    for (final item in items) {
      unawaited(remove(item.key));
    }
  }

  Future<void> _discardUpload(ComposerAttachment item) async {
    final id = item.uploaded?.id;
    if (id == null || _sending.containsKey(id)) return;
    await _discard(item.environment, id);
  }

  Future<void> _discard(String? environment, String id) =>
      discard(environment, id).then((_) {}, onError: (Object _) {});

  void hold(List<BridgeAttachment> files) {
    final ids = {for (final file in files) file.id};
    for (final item in _items) {
      final id = item.uploaded?.id;
      if (ids.contains(id)) _sending[id!] = item.environment;
    }
  }

  void release(List<BridgeAttachment> files, {required bool delivered}) {
    for (final BridgeAttachment(:id) in files) {
      final held = _sending.containsKey(id);
      final environment = _sending.remove(id);
      final item = _items.where((item) => item.uploaded?.id == id).firstOrNull;
      if (item == null) {
        if (held && !delivered) unawaited(_discard(environment, id));
      } else if (delivered) {
        _items.remove(item);
        _release(item.key);
      }
    }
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
      unawaited(_discard(item.environment, uploaded.id));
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
    unawaited(_discardUpload(now));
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
        unawaited(_discard(item.environment, uploaded.id));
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

  static String _unreadable(String name) =>
      "'$name' is empty or could not be read.";

  static String _tooLarge(String name, int limit) =>
      "'$name' exceeds the ${limit ~/ (1024 * 1024)} MB attachment limit.";

  static String? _refusal(
    List<ComposerAttachment> held,
    String name,
    int size,
  ) {
    final kind = _kindOf(name);
    if (held.length >= _maxFiles) {
      return 'You can attach up to $_maxFiles files per message.';
    }
    if (size == 0) return _unreadable(name);
    final limit = kind == BridgeAttachmentKind.image
        ? _maxImageBytes
        : _maxFileBytes;
    if (size > limit) {
      return _tooLarge(name, limit);
    }
    if (kind == BridgeAttachmentKind.image) {
      final images = held.where((i) => i.kind == BridgeAttachmentKind.image);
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

BridgeAttachmentKind _kindOf(String name) =>
    _imageTypes.contains(_mimeTypeOf(name))
    ? BridgeAttachmentKind.image
    : BridgeAttachmentKind.file;

String _mimeTypeOf(String name) {
  final mime = mediaTypeOf(name);
  return mime.isEmpty ? 'application/octet-stream' : mime;
}
