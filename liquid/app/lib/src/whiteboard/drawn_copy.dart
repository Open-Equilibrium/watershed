import 'dart:typed_data';
import 'dart:ui';

import '../theme/tokens.g.dart';

import 'board_controller.dart';
import 'board_painter.dart';

const _mostSide = 16384;
const _mostPixels = 64 * 1000 * 1000;

Future<Uint8List?> drawnCopy(
  BoardController board,
  Uint8List bytes,
  WsPalette ws,
) async {
  final sheet = board.sheets.single;
  if (sheet.longestSide > _mostSide ||
      sheet.width * sheet.height > _mostPixels) {
    return null;
  }
  final codec = await instantiateImageCodec(bytes);
  if (codec.frameCount > 1) {
    codec.dispose();
    return null;
  }
  final picture = (await codec.getNextFrame()).image;
  codec.dispose();
  final recorder = PictureRecorder();
  final canvas = Canvas(recorder)
    ..drawImage(picture, .zero, Paint())
    ..scale(picture.width / sheet.width, picture.height / sheet.height);
  BoardPainter(
    board: board,
    ws: ws,
    draft: .none,
    hidden: const {},
    editing: null,
  ).paintElements(canvas, sheet);
  final drawn = recorder.endRecording();
  final copy = await drawn.toImage(picture.width, picture.height);
  final whole = copy.width == sheet.width && copy.height == sheet.height;
  final png = whole ? await copy.toByteData(format: .png) : null;
  drawn.dispose();
  picture.dispose();
  copy.dispose();
  return png?.buffer.asUint8List();
}
