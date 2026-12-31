import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';

import '../theme/tokens.g.dart';
import '../workspace/pdf_notes.dart';
import '../workspace/pdf_pages.dart';
import 'drawn_images.dart';

class DocumentPages {
  DocumentPages.pdf(this.attachment, this.sheets, {required this.onDrawn})
    : _image = null;

  DocumentPages.image(ui.Image image, {required this.onDrawn})
    : attachment = null,
      _image = image,
      sheets = [
        .fromLTWH(0, 0, image.width.toDouble(), image.height.toDouble()),
      ];

  final String? attachment;
  PdfPages? _pdf;
  final ui.Image? _image;

  final VoidCallback onDrawn;
  VoidCallback? _onFailed;
  final _failed = <int>{};

  final List<Rect> sheets;

  List<Rect> marks = const [];
  int current = 0;

  List<Rect> selected = const [];
  String selectedText = '';
  var _selection = 0;

  bool get hasText => _pdf?.pageByPage == false;

  static const gap = 16.0;

  static List<Rect> layout(List<Size> sizes) {
    var top = 0.0;
    return [
      for (final size in sizes)
        () {
          final sheet = Rect.fromLTWH(
            -size.width / 2,
            top,
            size.width,
            size.height,
          );
          top += size.height + gap;
          return sheet;
        }(),
    ];
  }

  late final _drawn = DrawnImages<int>(
    draw: (index, width) => _pdf!.render(index, width),
    onDrawn: onDrawn,
    onFailed: (index) {
      _failed.add(index);
      _onFailed?.call();
      onDrawn();
    },
  );
  var _closed = false;

  void attach(PdfPages pdf, VoidCallback onFailed) {
    if (_pdf != null) pause();
    _pdf = pdf;
    _onFailed = onFailed;
    onDrawn();
  }

  void pause() {
    _drawn.pause();
    _pdf?.close().ignore();
    _pdf = null;
    _onFailed = null;
    _failed.clear();
    _selection++;
    selected = marks = const [];
    selectedText = '';
  }

  int keepPictures(int limit) => _drawn.trim(limit);

  void retry() {
    _failed.forEach(_drawn.retry);
    _failed.clear();
    onDrawn();
  }

  void paint(Canvas canvas, Rect view, double pixelsPerPoint) {
    final paper = Paint()..color = const Color(0xFFFFFFFF);
    final edge = Paint()
      ..color = const Color(0x22000000)
      ..style = .stroke
      ..strokeWidth = 1 / pixelsPerPoint;
    _drawn.beginFrame();
    for (final (index, sheet) in sheets.indexed) {
      if (sheet.isEmpty || !sheet.overlaps(view)) continue;
      if (_image case final image?) {
        canvas.drawImageRect(
          image,
          .fromLTWH(0, 0, image.width.toDouble(), image.height.toDouble()),
          sheet,
          Paint()..filterQuality = .medium,
        );
        continue;
      }
      canvas
        ..drawRect(sheet, paper)
        ..drawRect(sheet, edge);
      if (_failed.contains(index)) {
        final message = TextPainter(
          text: TextSpan(
            text: 'Could not draw this page.',
            style: TextStyle(
              color: const Color(0xFF333333),
              fontSize: sheet.width / 24,
            ),
          ),
          textDirection: TextDirection.ltr,
        )..layout();
        message.paint(canvas, sheet.center - message.size.center(Offset.zero));
        message.dispose();
        continue;
      }
      final tallest = (4096 * sheet.width / sheet.height).floor();
      final wanted = math.max(
        1,
        math.min(
          ((sheet.width * pixelsPerPoint / 256).ceil() * 256).clamp(256, 4096),
          tallest,
        ),
      );
      if (_drawn.shown(index, _pdf == null ? null : wanted) case final image?) {
        canvas.drawImageRect(
          image,
          .fromLTWH(0, 0, image.width.toDouble(), image.height.toDouble()),
          sheet,
          Paint()..filterQuality = .medium,
        );
      }
    }
    for (final (index, mark) in marks.indexed) {
      if (!mark.overlaps(view)) continue;
      canvas.drawRect(
        mark,
        Paint()
          ..color = index == current
              ? WsPalette.light.selected
              : WsPalette.light.tag4.withValues(alpha: 0.5),
      );
    }
    for (final rect in selected) {
      if (!rect.overlaps(view)) continue;
      canvas.drawRect(
        rect,
        Paint()
          ..color = WsPalette.light.selected
          ..blendMode = .multiply,
      );
    }
  }

  Future<void> select(Offset from, Offset to) async {
    final pdf = _pdf;
    if (pdf == null || !hasText || sheets.isEmpty) return;
    final token = ++_selection;
    final index = nearest(sheets, from);
    final sheet = sheets[index];
    final box = pdf.boxes[index];
    final PdfText text;
    try {
      text = await pdf.select(
        index,
        box.toPdf(from - sheet.topLeft),
        box.toPdf(to - sheet.topLeft),
      );
    } on PdfUnreadable {
      if (!_closed && token == _selection) clearSelection();
      return;
    }
    if (_closed || token != _selection) return;
    selected = [
      for (final rect in text.rects) shownRect(box, rect).shift(sheet.topLeft),
    ];
    selectedText = text.text;
    onDrawn();
  }

  void clearSelection() {
    _selection++;
    if (selected.isEmpty && selectedText.isEmpty) return;
    selected = const [];
    selectedText = '';
    onDrawn();
  }

  int pageNear(Offset at) => nearest(sheets, at);

  static int nearest(List<Rect> sheets, Offset at) {
    var best = 0;
    var distance = double.infinity;
    for (final (index, sheet) in sheets.indexed) {
      final away = math.max(
        0.0,
        math.max(sheet.top - at.dy, at.dy - sheet.bottom),
      );
      if (away < distance) (best, distance) = (index, away);
    }
    return best;
  }

  void close() {
    _closed = true;
    _drawn.close();
    _image?.dispose();
    if (_pdf case final pdf?) pdf.close().ignore();
  }
}
