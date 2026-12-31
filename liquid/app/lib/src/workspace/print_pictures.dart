import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:isolate';
import 'dart:math' as maths;
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:intl/intl.dart';

import '../agent/diagram_page.dart';
import '../agent/diagram_picture.dart';
import '../agent/formula_picture.dart';
import '../rust/api/chart.dart';
import '../rust/api/drawing.dart';
import '../rust/api/media.dart';
import '../rust/api/replica.dart';
import '../rust/api/workspace.dart';
import '../theme/look.dart';
import '../theme/tokens.g.dart';
import '../whiteboard/board.dart';
import '../whiteboard/board_controller.dart';
import '../whiteboard/board_painter.dart';
import 'chart_painter.dart';
import 'media_block.dart';
import 'page_views.dart';
import 'print_html.dart';
import 'time_chart.dart';
import 'workspace_state.dart';

const _ink = WsPalette.light;

Future<String> _paint(
  CustomPainter painter,
  Size size, [
  ui.Image? background,
]) async {
  final recorder = ui.PictureRecorder();
  final canvas = Canvas(recorder);
  if (background != null) canvas.drawImage(background, Offset.zero, Paint());
  painter.paint(canvas..scale(2), size);
  final picture = recorder.endRecording();
  try {
    final image = await picture.toImage(
      (size.width * 2).ceil(),
      (size.height * 2).ceil(),
    );
    try {
      final png = await image.toByteData(format: .png);
      return base64Encode(png!.buffer.asUint8List());
    } finally {
      image.dispose();
    }
  } finally {
    picture.dispose();
  }
}

Future<String> _data(ui.Image image, bool jpeg) async {
  Uint8List? bytes;
  if (jpeg && (Platform.isLinux || Platform.isMacOS)) {
    const channel = OptionalMethodChannel('liquid/image');
    final rgba = await image.toByteData();
    bytes = await channel.invokeMethod<Uint8List>('printJpeg', {
      'width': image.width,
      'height': image.height,
      'bytes': rgba!.buffer.asUint8List(),
    });
  }
  final type = bytes == null ? 'png' : 'jpeg';
  final data =
      bytes ?? (await image.toByteData(format: .png))!.buffer.asUint8List();
  return Isolate.run(() => 'data:image/$type;base64,${base64Encode(data)}');
}

Future<T> _decode<T>(
  LiquidWorkspace workspace,
  BridgeMedia file,
  PrintSettings settings,
  Future<T> Function(ui.Image, int) use,
) async {
  if (file.size > maxShown) throw const FormatException();
  final bytes = await workspace.readAttachment(attachment: file.attachment);
  late int original;
  final codec = await ui.instantiateImageCodecWithSize(
    await ui.ImmutableBuffer.fromUint8List(bytes),
    getTargetSize: (w, h) {
      original = w;
      final (width, height) = settings.pixels(w, h);
      return ui.TargetImageSize(width: width, height: height);
    },
  );
  try {
    final image = (await codec.getNextFrame()).image;
    try {
      return await use(image, original);
    } finally {
      image.dispose();
    }
  } finally {
    codec.dispose();
  }
}

extension PrintPictures on PrintHtml {
  Future<void> chart(
    BridgeChart? chart,
    NumberFormat numbers,
    String locale,
  ) async {
    if (chart == null || chart.problem != null || chart.points.isEmpty) {
      box(chart?.problem ?? 'Chart · No data');
      return;
    }
    const size = Size(620, 248);
    final text = TextStyle(
      fontFamily: WsMetrics.fontUi.first,
      fontFamilyFallback: WsMetrics.fontUi,
      fontSize: WsMetrics.fsCompact,
      color: _ink.text,
    );
    final kind = chart.setup.kind;
    final painter = switch (chart.axis) {
      final axis? when kind != .pie => TimeChartPainter(
        plot: TimePlot(TimeScale(chart, axis, numbers, locale), size, text),
        kind: kind,
        hover: null,
        color: _ink.data1,
        strong: _ink.text,
        faint: _ink.textMuted,
        grid: _ink.borderStrong,
      ),
      _ => ChartPainter(
        points: chart.points,
        kind: kind,
        colors: [_ink.data1, _ink.data2, _ink.data3],
        text: text,
        line: _ink.borderStrong,
        numbers: numbers,
      ),
    };
    picture('Chart', await _paint(painter, size));
  }

  Future<BridgeDrawing?> _drawing(PageViews page, BridgeView view) async =>
      (await page.state.read(
        query(.drawing, page: page.page, block: view.block, limit: 1),
      )).drawing;

  Future<void> photo(
    PageViews page,
    BridgeView view,
    BridgeMedia file,
    PrintSettings settings,
    void Function(String)? progress,
  ) async {
    final state = page.state;
    final drawing = await _drawing(page, view);
    final missing = 'Picture unavailable · ${file.name}';
    if (drawing != null && drawing.elements.isNotEmpty) {
      try {
        await _decode(
          state.workspace,
          file,
          settings,
          (image, original) => board(page, view, drawing, image, original),
        );
      } on Object {
        box(missing);
      }
      return;
    }
    defer(() async {
      progress?.call('Writing “${file.name}”…');
      final key = file.attachment;
      if (photos[key] case final repeat?) return repeat;
      try {
        return await _decode(state.workspace, file, settings, (image, _) async {
          final id = 'photo-${photos.length}';
          final w = image.width;
          final h = image.height;
          final start =
              '<svg role="img" aria-label="Picture" width="$w" viewBox="0 0 $w $h">';
          final data = await _data(image, file.mediaType == 'image/jpeg');
          photos[key] = '$start<use href="#$id"/></svg>';
          return '$start<image id="$id" width="$w" height="$h" href="$data"/></svg>';
        });
      } on Object {
        return '<aside>${escaped(missing)}</aside>';
      }
    });
  }

  Future<void> board(
    PageViews page,
    BridgeView view, [
    BridgeDrawing? drawing,
    ui.Image? photo,
    int? original,
  ]) async {
    drawing ??= await _drawing(page, view);
    if (photo == null && (drawing == null || drawing.elements.isEmpty)) {
      box(drawing == null ? 'Whiteboard unavailable' : 'Empty Whiteboard');
      return;
    }
    final board = BoardController(page, view)
      ..style = drawing?.style ?? .clean
      ..elements = drawing?.elements ?? const [];
    try {
      final Size size;
      if (photo == null) {
        final bounds = board.elements
            .map(boundsOf)
            .reduce((a, b) => a.expandToInclude(b))
            .inflate(20);
        board.zoom = maths.min(620 / bounds.width, 600 / bounds.height);
        board.origin = bounds.topLeft;
        size = bounds.size * board.zoom;
      } else {
        size = Size(photo.width / 2, photo.height / 2);
        board
          ..origin = Offset.zero
          ..zoom = size.width / original!;
      }
      for (final element in board.elements) {
        if (element.media case final media?) {
          if (!await board.pictures.prepare(
            media,
            pictureWidth(element.w * board.zoom * 2),
          )) {
            box('Picture unavailable · ${media.name}');
          }
        }
      }
      final painter = BoardPainter(
        board: board,
        ws: _ink,
        draft: Draft.none,
        hidden: const {},
        editing: null,
        pixelRatio: 2,
      );
      picture(
        photo == null ? 'Whiteboard' : 'Picture',
        await _paint(painter, size, photo),
      );
    } finally {
      board.dispose();
    }
  }

  Future<void> math(String tex) async {
    try {
      final result = await FormulaPictures().draw(tex, 18, color: _ink.text);
      if (result != null) {
        picture(
          tex,
          result['image']! as String,
          width: result['width']! as double,
        );
        return;
      }
    } on FormulasTooLarge {
      box('Formula too large to draw');
    }
    body.write('<pre>${escaped(tex)}</pre>');
  }

  Future<void> code(String text, String? language) async {
    if (language?.toLowerCase() == 'mermaid') {
      final diagram = DiagramPage.shared.draw(
        diagramWish(text, 620, 2, _ink, const Look()),
      );
      if (diagram.value == null) {
        final ready = Completer<void>();
        diagram.addListener(ready.complete);
        await ready.future;
        diagram.removeListener(ready.complete);
      }
      if (diagram.value case DrawnDiagram(:final image)) {
        picture('Mermaid diagram', base64Encode(image));
        return;
      }
      box('Mermaid diagram unavailable · Source below');
    }
    body.write('<pre><code>${escaped(text)}</code></pre>');
  }
}
