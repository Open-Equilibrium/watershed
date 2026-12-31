import 'dart:async';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import 'attachment_parts.dart';
import 'pdf_notes.dart';
import 'sealed_pdf.dart';

class const PdfMatch(final int index, final ui.Rect rect);

class const PdfText(final List<ui.Rect> rects, final String text);

class PdfOpening() {
  VoidCallback? _cancel;

  void cancel() => _cancel?.call();

  Future<PdfPages> open(FutureOr<Uint8List> Function() read) async {
    final opener = PdfPages.opener;
    if (opener != null || defaultTargetPlatform != TargetPlatform.linux) {
      return (opener ?? _openThroughChannel)(await read());
    }
    try {
      return await openSealedPdf(read, (cancel) => _cancel = cancel);
    } finally {
      _cancel = null;
    }
  }
}

class PdfPages(
  final List<ui.Size> sizes,
  final Future<ui.Image> Function(int index, int width) _renderPage,
  final Future<void> Function() _closeDocument, {
  List<PdfBox>? boxes,
  Future<void> Function(String path, List<Map<String, Object?>> notes)?
  saveCopy,
  Future<List<PdfMatch>> Function(String query)? find,
  Future<PdfText> Function(int index, ui.Offset from, ui.Offset to)? select,
  final bool pageByPage = false,
  final bool inSealedPage = false,
  final VoidCallback? cancelFind,
}) {
  this
    : boxes = boxes ?? _unrotated(sizes),
      _saveCopy = saveCopy ?? _noCopy,
      _find = find ?? _noMatches,
      _select = select ?? _noText;

  static Future<PdfPages> open(Uint8List bytes) =>
      PdfOpening().open(() => bytes);

  static Future<PdfPages> Function(Uint8List bytes)? opener;

  static Future<PdfPages> openRanged(int size, AttachmentRead read) =>
      rangedOpener(size, read);

  static Future<PdfPages> Function(int size, AttachmentRead read) rangedOpener =
      (size, read) async {
        if (defaultTargetPlatform == TargetPlatform.linux) throw largePdf;
        return _openRangedThroughChannel(size, read);
      };

  ValueChanged<PdfUnreadable>? onFailure;
  var incomplete = false;

  final List<PdfBox> boxes;

  final Future<void> Function(String path, List<Map<String, Object?>> notes)
  _saveCopy;
  final Future<List<PdfMatch>> Function(String query) _find;
  final Future<PdfText> Function(int index, ui.Offset from, ui.Offset to)
  _select;

  Future<List<PdfMatch>> search(String query) => _find(query);

  Future<PdfText> select(int index, ui.Offset from, ui.Offset to) =>
      _select(index, from, to);

  Future<ui.Image> render(int index, int width) => _renderPage(index, width);

  Future<void> saveWithNotes(String path, List<Map<String, Object?>> notes) =>
      _saveCopy(path, notes);

  Future<void> close() => _closeDocument();

  static List<PdfBox> _unrotated(List<ui.Size> sizes) => [
    for (final size in sizes)
      PdfBox(
        left: 0,
        bottom: 0,
        width: size.width,
        height: size.height,
        rotation: 0,
      ),
  ];

  static Future<void> _noCopy(String path, List<Map<String, Object?>> notes) =>
      throw StateError('this PDF has no channel to save through');

  static Future<List<PdfMatch>> _noMatches(String query) async => const [];

  static Future<PdfText> _noText(
    int index,
    ui.Offset from,
    ui.Offset to,
  ) async => const PdfText([], '');
}

class const PdfUnreadable([
  final String message = 'Liquid could not read this PDF.',
]) implements Exception {
  @override
  String toString() => message;
}

class const PdfUnsupported() extends PdfUnreadable;

const _pdfChannel = MethodChannel('liquid/pdf');

final _readers = <int, AttachmentParts>{};

var _nextReader = 1;

Future<Map<String, Object?>> _ask(
  String method,
  Map<String, Object?> arguments,
) async =>
    await _pdfChannel.invokeMapMethod<String, Object?>(method, arguments) ??
    const {};

Future<Object?> _answerRange(MethodCall call) async {
  if (call.method != 'range') throw MissingPluginException();
  final arguments = call.arguments as Map;
  final parts = _readers[arguments['reader'] as int];
  if (parts == null) {
    throw PlatformException(code: 'closed', message: 'the PDF is closed');
  }
  return parts.bytes(arguments['start'] as int, arguments['length'] as int);
}

Future<PdfPages> _openThroughChannel(Uint8List bytes) async {
  final Map<String, Object?> opened;
  try {
    opened = await _ask('open', {'bytes': bytes});
  } on PlatformException catch (error) {
    if (error.code == 'unreadable') throw const PdfUnreadable();
    rethrow;
  } on MissingPluginException {
    throw const PdfUnsupported();
  }
  final id = opened['id'] as int;
  return PdfPages(
    _sizesOf(opened),
    (index, width) => _renderThroughChannel(id, index, width),
    () async => await _pdfChannel.invokeMethod<void>('close', {'id': id}),
    boxes: _boxesOf(opened),
    saveCopy: (path, notes) async {
      await _ask('save', {'id': id, 'path': path, 'notes': notes});
    },
    find: (query) async {
      final answer = await _pdfChannel.invokeListMethod<Map<Object?, Object?>>(
        'find',
        {'id': id, 'query': query},
      );
      return [
        for (final match in answer ?? const <Map<Object?, Object?>>[])
          PdfMatch(match['index']! as int, _rect(match['rect']! as List)),
      ];
    },
    select: (index, from, to) async {
      final answer = await _ask('select', {
        'id': id,
        'page': index,
        'from': [from.dx, from.dy],
        'to': [to.dx, to.dy],
      });
      return PdfText([
        for (final rect in answer['rects'] as List? ?? const [])
          _rect(rect as List),
      ], answer['text'] as String? ?? '');
    },
  );
}

Future<PdfPages> _openRangedThroughChannel(
  int size,
  AttachmentRead read,
) async {
  final reader = _nextReader++;
  _readers[reader] = AttachmentParts(size: size, read: read);
  _pdfChannel.setMethodCallHandler(_answerRange);
  final Map<String, Object?> opened;
  try {
    opened = await _ask('openRanged', {'reader': reader, 'size': size});
  } on PlatformException catch (error) {
    _readers.remove(reader);
    if (error.code == 'unreadable') throw const PdfUnreadable();
    rethrow;
  } on MissingPluginException {
    _readers.remove(reader);
    throw const PdfUnsupported();
  }
  final id = opened['id'] as int;
  return PdfPages(
    _sizesOf(opened),
    (index, width) => _renderThroughChannel(id, index, width),
    () async {
      _readers.remove(reader);
      await _pdfChannel.invokeMethod<void>('close', {'id': id});
    },
    boxes: _boxesOf(opened),
    pageByPage: true,
  );
}

List<ui.Size> _sizesOf(Map<String, Object?> opened) => [
  for (final size in opened['sizes'] as List)
    ui.Size((size[0] as num).toDouble(), (size[1] as num).toDouble()),
];

List<PdfBox> _boxesOf(Map<String, Object?> opened) => [
  for (final box in opened['boxes'] as List)
    PdfBox(
      left: ((box as List)[0] as num).toDouble(),
      bottom: (box[1] as num).toDouble(),
      width: (box[2] as num).toDouble(),
      height: (box[3] as num).toDouble(),
      rotation: (box[4] as num).toInt(),
    ),
];

ui.Rect _rect(List values) => .fromLTRB(
  (values[0] as num).toDouble(),
  (values[1] as num).toDouble(),
  (values[2] as num).toDouble(),
  (values[3] as num).toDouble(),
);

Future<ui.Image> _renderThroughChannel(int id, int index, int width) async {
  final answer = await _ask('render', {
    'id': id,
    'page': index,
    'width': width,
  });
  final decoded = Completer<ui.Image>();
  ui.decodeImageFromPixels(
    answer['pixels'] as Uint8List,
    answer['width'] as int,
    answer['height'] as int,
    .rgba8888,
    decoded.complete,
  );
  return decoded.future;
}
