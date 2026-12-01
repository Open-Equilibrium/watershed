import 'dart:io';
import 'dart:math' as math;
import 'dart:ui';

import 'package:flutter/services.dart';

import '../rust/api/drawing.dart';
import '../theme/tokens.g.dart';
import 'board.dart';
import 'board_controller.dart';
import 'board_painter.dart';

abstract final class InkPlatform {
  static bool macOS = Platform.isMacOS;

  static Future<String?> Function(Uint8List png) recognize = (png) =>
      const MethodChannel('liquid/ink')
          .invokeMethod<String>('recognize', {'image': png});
}

const _maxSide = 4096.0;

Future<Uint8List> _render(
  BoardController board,
  List<BridgeElement> strokes,
  Rect bounds,
) async {
  final box = bounds.inflate(16);
  final scale = math.min(2.0, _maxSide / math.max(box.width, box.height));
  final recorder = PictureRecorder();
  final canvas = Canvas(recorder, Offset.zero & (box.size * scale));
  canvas
    ..scale(scale)
    ..drawRect(Offset.zero & box.size, Paint()..color = const Color(0xFFFFFFFF))
    ..translate(-box.left, -box.top);
  final painter = BoardPainter(
    board: board,
    ws: WsPalette.light,
    draft: Draft.none,
    hidden: const {},
    editing: null,
  );
  for (final stroke in strokes) {
    painter.paintElement(canvas, copyElement(stroke, color: '#000000'));
  }
  final picture = recorder.endRecording();
  final image = await picture.toImage(
    (box.width * scale).ceil(),
    (box.height * scale).ceil(),
  );
  final bytes = await image.toByteData(format: ImageByteFormat.png);
  picture.dispose();
  image.dispose();
  return bytes!.buffer.asUint8List();
}

Future<void> convertInkToText(
  BoardController board,
  List<BridgeElement> strokes,
) async {
  final bounds = strokes.map(frameOf).reduce((a, b) => a.expandToInclude(b));
  final String? text;
  try {
    text = await InkPlatform.recognize(await _render(board, strokes, bounds));
  } on PlatformException catch (error) {
    board.views.state.report(
      'Liquid could not convert the ink: ${error.message}',
    );
    return;
  }
  final words = text?.trim() ?? '';
  if (words.isEmpty) {
    board.views.state.report('Liquid could not read any text in the ink.');
    return;
  }
  await board.edit(
    add: [
      newElement(
        BridgeElementKind.text,
        frame: bounds,
        color: InkName.text,
        width: boardTools.widthOf(BoardTool.text),
        text: words,
      ),
    ],
    remove: [for (final stroke in strokes) stroke.id!],
  );
}
