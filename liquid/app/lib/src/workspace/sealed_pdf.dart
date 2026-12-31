import 'dart:async';
import 'dart:convert';
import 'dart:math' as math;
import 'dart:ui';

import 'package:flutter/services.dart';

import '../agent/preview_failure.dart';
import '../agent/sealed_engine.dart';
import 'pdf_notes.dart';
import 'pdf_pages.dart';

const pdfLimit = 50 << 20;
const largePdf = PdfUnreadable(
  'Linux can preview PDFs up to 50 MB. Larger files are not supported yet.',
);
const _pack = 'previews/pdf.pack';
const _failed = PdfUnreadable();
const _limit = PdfUnreadable('This PDF is too complex to preview.');

Future<PdfPages> openSealedPdf(
  FutureOr<Uint8List> Function() read,
  void Function(VoidCallback) register,
) async {
  if (!SealedEngine.draws) throw const PdfUnsupported();
  final pdf = _Pdf(read);
  register(pdf.close);
  return pdf.open();
}

List _list(Object? data, int max) {
  if (data is! List || data.length > max) throw _failed;
  return data;
}

PdfBox _box(Object? values) {
  if (values case [num x, num y, num w, num h, int angle]
      when x.abs() <= 1000000 &&
          y.abs() <= 1000000 &&
          w >= 1 &&
          h >= 1 &&
          w <= 14400 &&
          h <= 14400 &&
          w <= h * 20 &&
          h <= w * 20 &&
          const {0, 90, 180, 270}.contains(angle)) {
    return PdfBox(
      left: x.toDouble(),
      bottom: y.toDouble(),
      width: w.toDouble(),
      height: h.toDouble(),
      rotation: angle,
    );
  }
  throw _failed;
}

Rect _rect(PdfBox box, Object? values) {
  if (values case [num x, num y, num right, num top]
      when x >= box.left &&
          y >= box.bottom &&
          right > x &&
          top > y &&
          right <= box.left + box.width + 1e-8 &&
          top <= box.bottom + box.height + 1e-8) {
    return Rect.fromLTRB(
      x.toDouble(),
      y.toDouble(),
      right.toDouble(),
      top.toDouble(),
    );
  }
  throw _failed;
}

class _Pdf(final FutureOr<Uint8List> Function() _load) {
  static final _live = <_Pdf>{};
  static var _changed = Completer<void>();
  SealedEngine? _engine;
  PdfPages? _pages;
  var _requested = false;
  var _closed = false;
  var _busy = false;
  var _finding = false;
  late Completer<EngineMessage> _waiting;
  var _tail = Future<void>.value();
  var _query = 0;
  var _selection = 0;

  static void _wake() {
    _changed.complete();
    _changed = Completer();
  }

  Future<T> _using<T>(Future<T> Function() work) async {
    while (!_closed && !_live.contains(this) && _live.length >= 6) {
      final idle = _live.where((pdf) => !pdf._busy).firstOrNull;
      if (idle != null) {
        idle._stop();
      } else {
        await _changed.future;
      }
    }
    if (_closed) throw _failed;
    _live
      ..remove(this)
      ..add(this);
    _busy = true;
    try {
      if (_engine == null) await _start();
      if (_closed) throw _failed;
      return await work();
    } on PdfUnreadable {
      rethrow;
    } on Object {
      _stop();
      throw _failed;
    } finally {
      _busy = false;
      if (_engine == null) _live.remove(this);
      _wake();
    }
  }

  void close() {
    _closed = true;
    _stop();
  }

  void _stop([PdfUnreadable? error]) {
    _live.remove(this);
    _wake();
    final engine = _engine;
    if (engine == null) return;
    _engine = null;
    engine.close();
    if (!_waiting.isCompleted) _waiting.completeError(error ?? _failed);
    if (error != null) {
      _closed = true;
      _pages?.onFailure?.call(error);
    }
  }

  void _hear(EngineMessage message) {
    if (_engine == null) return;
    if (!_requested && message['type'] == 'part' && message['path'] == _pack) {
      _requested = true;
      unawaited(answerPart(_engine, _pack, 'assets/$_pack'));
    } else if (!_requested || _waiting.isCompleted) {
      _stop(_failed);
    } else {
      _waiting.complete(message);
    }
  }

  Future<T> _read<T>(String type, T Function(EngineMessage) decode) async {
    final EngineMessage result;
    try {
      result = await _waiting.future.timeout(const Duration(seconds: 30));
    } on TimeoutException {
      _stop();
      throw _limit;
    }
    if (result['type'] == 'failed') {
      if (type == 'opened') _stop(_failed);
      throw switch (result['code']) {
        'locked' => const PdfUnreadable(
          'This PDF needs a password. Open it in another app.',
        ),
        'limit' => _limit,
        _ => _failed,
      };
    }
    try {
      if (_engine == null || result['type'] != type) throw _failed;
      return decode(result);
    } on Object {
      _stop(_failed);
      throw _failed;
    }
  }

  Future<PdfPages> open() => _using(() async => _pages!);

  Future<void> _start() async {
    final bytes = await _load();
    if (_closed) throw _failed;
    if (bytes.length > pdfLimit) throw largePdf;
    final document = await sealedEngineDocument(
      scripts: const ['unpack', 'office', 'pdf'],
      start: 'startPdf',
      options: const {},
      bytes: bytes,
      scriptSources: viewerScripts,
      policy: viewerPolicy,
    );
    if (_closed) throw _failed;
    _requested = false;
    _waiting = Completer();
    late final SealedEngine engine;
    _engine = engine = SealedEngine.start(
      document,
      onMessage: (data) {
        if (_engine == engine) _hear(data);
      },
      onGone: (code) {
        if (_engine == engine) _stop(PdfUnreadable(previewFailure(code)));
      },
    );
    await _read('opened', (data) {
      final boxes = _list(data['boxes'], 2000).map(_box).toList();
      if (boxes.isEmpty) throw _failed;
      if (_pages case final pdf?) {
        if (pdf.boxes.length != boxes.length) throw _failed;
        for (final (i, box) in boxes.indexed) {
          final old = pdf.boxes[i];
          if (old.left != box.left ||
              old.bottom != box.bottom ||
              old.width != box.width ||
              old.height != box.height ||
              old.rotation != box.rotation) {
            throw _failed;
          }
        }
        return;
      }
      _pages = PdfPages(
        [
          for (final box in boxes)
            box.rotation % 180 == 0
                ? Size(box.width, box.height)
                : Size(box.height, box.width),
        ],
        _draw,
        () async => close(),
        boxes: boxes,
        find: _find,
        select: _select,
        inSealedPage: true,
        cancelFind: () {
          _query++;
          if (_finding) _stop();
        },
      );
    });
  }

  Future<T> _request<T>(
    String name,
    List<Object?> args,
    String type,
    T Function(EngineMessage) decode, {
    T? Function()? stale,
  }) {
    final result = _tail.then<T>((_) async {
      if (stale?.call() case final value?) return value;
      return _using(() async {
        if (stale?.call() case final value?) return value;
        _waiting = Completer();
        _finding = name == 'find';
        try {
          _engine!.call(name, args);
          return await _read(type, decode);
        } finally {
          _finding = false;
        }
      });
    });
    _tail = result.then<void>((_) {}, onError: (Object _) {});
    return result;
  }

  Future<Image> _draw(int index, int requested) async {
    final size = _pages!.sizes[index];
    final ratio = size.height / size.width;
    final width = math
        .min(
          requested,
          math.min(4096, math.min(4096 / ratio, math.sqrt(2800000 / ratio))),
        )
        .floor()
        .clamp(1, 4096);
    final height = (width * ratio).ceil();
    final count = width * height * 4;
    final bytes = await _request('draw', [index, width, height], 'drawn', (
      result,
    ) {
      final pixels = result['pixels'];
      if (pixels is! String || pixels.length != 4 * ((count + 2) ~/ 3)) {
        throw _failed;
      }
      final data = base64Decode(pixels);
      if (data.length != count) throw _failed;
      return data;
    });
    final decoded = Completer<Image>();
    decodeImageFromPixels(
      bytes,
      width,
      height,
      PixelFormat.rgba8888,
      decoded.complete,
    );
    return decoded.future;
  }

  Future<List<PdfMatch>> _find(String query) {
    final token = ++_query;
    _pages!.incomplete = query.length > 1024;
    if (query.isEmpty || query.length > 1024) return Future.value(const []);
    final boxes = _pages!.boxes;
    return _request<List<PdfMatch>>('find', [query], 'found', (data) {
      if (data['incomplete'] case final bool incomplete) {
        _pages!.incomplete = incomplete;
      } else {
        throw _failed;
      }
      return [
        for (final match in _list(data['matches'], 2000))
          switch (match) {
            [int index, ...final rect]
                when index >= 0 && index < boxes.length =>
              PdfMatch(index, _rect(boxes[index], rect)),
            _ => throw _failed,
          },
      ];
    }, stale: () => token == _query ? null : const []);
  }

  Future<PdfText> _select(int index, Offset from, Offset to) {
    final token = ++_selection;
    final box = _pages!.boxes[index];
    return _request(
      'select',
      [
        index,
        [from.dx, from.dy],
        [to.dx, to.dy],
      ],
      'selected',
      (data) {
        final text = data['text'];
        if (text is! String || text.length > 100000) throw _failed;
        return PdfText([
          for (final values in _list(data['rects'], 2000)) _rect(box, values),
        ], text);
      },
      stale: () => token == _selection ? null : const PdfText([], ''),
    );
  }
}
