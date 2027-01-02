import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';

import '../media_type.dart';
import '../rust/api/attachments.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../workspace/media_block.dart';
import 'image_fit.dart';

const _maxFiles = 100;
const _maxImageBytes = 10 * 1024 * 1024;
const _maxFileBytes = 50 * 1024 * 1024;
const _maxImageTotalBytes = 80 * 1024 * 1024;
const _maxImageSourceBytes = 50 * 1024 * 1024;
final _heic = RegExp(r'\.hei[cf]$', caseSensitive: false);

const attachmentOnlyPrompt =
    '[User attached one or more files without additional text. '
    'Respond using the conversation context and the attached files.]';

class const _OriginalChanged(final String name) implements Exception {
  @override
  String toString() => 'The file “$name” changed or is gone. Attach it again.';
}

typedef _Written = ({int size, DateTime at});

Future<_Written> _writtenOf(String path) async {
  final stat = await File(path).stat();
  return (size: stat.size, at: stat.modified);
}

enum ComposerAttachmentState() {
  uploading,
  ready,
  failed,
  lost,
}

class const ComposerAttachment({
  required final int key,
  required final String name,
  required final String mimeType,
  required final int size,
  required final AttachmentKind kind,
  required final String? environment,
  required final ComposerAttachmentState state,
  final BridgeAttachment? uploaded,
  final String? reason,
}) {
  String get id => uploaded!.id;

  bool get image => kind == .image;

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
  AttachmentKind kind,
  String name,
  String mimeType,
  Uint8List bytes,
);
typedef AttachmentDiscard = Future<void> Function(
  String? environment,
  String id,
);

class ComposerAttachments({
  required final AttachmentUpload upload,
  required final AttachmentDiscard discard,
  final ImageFit fit = fitImage,
  final ValueGetter<bool>? resizeImages,
}) extends ChangeNotifier {
  final List<ComposerAttachment> _items = [];
  List<ComposerAttachment> _reserved = const [];
  final Map<int, Uint8List> _bytes = {};
  final _paths = <int, (String, _Written)>{};
  final _sending = <String, String?>{};
  final _waiting = <String>{};
  var _keys = 0;
  var _adding = 0;
  var _closed = false;

  @override
  void dispose() {
    _closed = true;
    super.dispose();
  }

  List<ComposerAttachment> get items => .unmodifiable(
    _items.where((item) => !_waiting.contains(item.uploaded?.id)),
  );

  void waitForDraft(List<BridgeAttachment> files) {
    _waiting.addAll(files.map((file) => file.id));
    notifyListeners();
  }

  List<ComposerAttachment> get unsent => [
    for (final item in _items)
      if (!_sending.containsKey(item.uploaded?.id)) item,
  ];

  List<BridgeAttachment> get ready => [
    for (final item in unsent)
      if (item.state == .ready) item.uploaded!,
  ];

  bool get uploading =>
      _adding > 0 || _items.any((item) => item.state == .uploading);

  bool get failed => _items.any((item) => item.state == .failed);

  bool get lost => _items.any((item) => item.state == .lost);

  bool get canSend => !uploading && !failed && !lost;

  bool get idle => _items.isEmpty && _adding == 0;

  bool elsewhere(String? environment) => _items.any(
    (item) => item.state != .lost && item.environment != environment,
  );

  void addLost(List<String> names, String? environment) {
    for (final name in names) {
      _items.add(
        ComposerAttachment(
          key: _keys++,
          name: name,
          mimeType: _mimeTypeOf(name),
          size: 0,
          kind: _kindOf(name),
          environment: environment,
          state: .lost,
        ),
      );
    }
    notifyListeners();
  }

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
      final path = source.path;
      final written = path == null ? null : await _writtenOf(path);
      Uint8List bytes;
      try {
        bytes = source.bytes ?? await File(path!).readAsBytes();
      } on FileSystemException {
        refused.add(_unreadable(name));
        continue;
      }
      if (fits) {
        try {
          (name, bytes) = await _fitted(name, bytes);
          reason = _refusal(_items, name, bytes.length);
        } on ImageRefused catch (error) {
          reason = switch (error.reason) {
            .unreadable => _unreadable(name),
            .tooLarge => _tooLarge(name, _maxImageBytes),
          };
        }
        if (reason != null) {
          refused.add(reason);
          continue;
        }
      }
      final item = _itemOf(name, bytes, environment);
      if (item.kind == .file && path != null) {
        _paths[item.key] = (path, written!);
      }
      _take(item, bytes);
    }
    return refused;
  }

  static bool _fits(MediaSource source) =>
      source.size > 0 &&
      source.size <= _maxImageSourceBytes &&
      (_kindOf(source.name) == .image || _heic.hasMatch(source.name));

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

  ValueChanged<List<Uint8List>?> reserve(
    List<BridgeAttachment> files,
    String? environment,
  ) {
    if (uploading) throw StateError('Wait for attachments before rewinding.');
    final prepared = <ComposerAttachment>[];
    for (final file in files) {
      final reason = _refusal(
        [..._items, ...prepared],
        file.name,
        file.sizeBytes,
        kind: file.kind,
      );
      if (reason != null) throw StateError(reason);
      prepared.add(
        ComposerAttachment(
          key: _keys++,
          name: file.name,
          mimeType: file.mimeType,
          size: file.sizeBytes,
          kind: file.kind,
          environment: environment,
          state: .uploading,
        ),
      );
    }
    _reserved = prepared;
    _countAdding(1);
    return (bytes) {
      _reserved = const [];
      if (bytes != null && !_closed) {
        for (final (index, item) in prepared.indexed) {
          _take(item, bytes[index]);
        }
      }
      _countAdding(-1);
    };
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
    state: .uploading,
  );

  void _take(ComposerAttachment item, Uint8List bytes) {
    _bytes[item.key] = bytes;
    _items.add(item);
    notifyListeners();
    unawaited(_upload(item.key));
  }

  Future<void> retry(int key) async {
    _replace(key, state: .uploading, reason: '');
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
    for (final id in _waiting) {
      _sending.remove(id);
    }
    _waiting.clear();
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
      _waiting.remove(id);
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

  Future<Uint8List> contentOf(int key) async {
    if (_bytes[key] case final bytes?) return bytes;
    final (path, written) = _paths[key]!;
    try {
      if (await _writtenOf(path) == written) {
        final bytes = await File(path).readAsBytes();
        if (await _writtenOf(path) == written) return bytes;
      }
    } on FileSystemException catch (_) {}
    throw _OriginalChanged(_find(key)!.name);
  }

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
      state: .ready,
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
      _replace(key, state: .ready, uploaded: uploaded, reason: null);
    } on Object catch (error) {
      _replace(key, state: .failed, reason: _uploadReason(error));
    }
  }

  static String _uploadReason(Object error) {
    final message = '$error'.toLowerCase();
    if (message.contains('413 ') ||
        message.contains('too large') ||
        message.contains('attachment limit')) {
      return 'Too large. Attach a smaller file.';
    }
    if (error is SocketException ||
        error is TimeoutException ||
        message.contains('not connected') ||
        message.contains('offline') ||
        message.startsWith('the attachment upload to t3 failed:')) {
      return 'Reconnect and retry.';
    }
    if (message.contains('try again later')) return 'Host busy. Retry later.';
    if (message.contains('refused') ||
        message.contains('unsupported') ||
        message.contains('not a supported') ||
        message.contains('denied')) {
      return 'Host refused the file. Remove it.';
    }
    return 'Upload failed. Retry or remove the file.';
  }

  static String _unreadable(String name) =>
      "'$name' is empty or could not be read.";

  static String _tooLarge(String name, int limit) =>
      "'$name' exceeds the ${limit ~/ (1024 * 1024)} MB attachment limit.";

  String? _refusal(
    List<ComposerAttachment> current,
    String name,
    int size, {
    AttachmentKind? kind,
  }) {
    final held = _reserved.isEmpty ? current : [...current, ..._reserved];
    kind ??= _kindOf(name);
    if (held.length >= _maxFiles) {
      return 'You can attach up to $_maxFiles files per message.';
    }
    if (size == 0) return _unreadable(name);
    final limit = kind == .image ? _maxImageBytes : _maxFileBytes;
    if (size > limit) {
      return _tooLarge(name, limit);
    }
    if (kind == .image) {
      final images = held.where((i) => i.kind == .image);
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

AttachmentKind _kindOf(String name) =>
    pictureTypes.contains(_mimeTypeOf(name)) ? .image : .file;

String _mimeTypeOf(String name) {
  final mime = mediaTypeOf(name);
  return mime.isEmpty ? 'application/octet-stream' : mime;
}
