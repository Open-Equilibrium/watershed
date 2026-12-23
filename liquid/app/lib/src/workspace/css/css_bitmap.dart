import 'dart:ui';

import 'css_canvas.dart';
import 'css_ink.dart';
import 'css_limits.dart';

final class CanvasBitmap() {
  final _waiting = <List<Object?>>[];
  Replay? _replay;
  Image? image;
  Size _size = .zero;

  double get pixels => _size.width * _size.height;

  bool draw(Size size, List<Object?> commands, AppInk ink) {
    _size = size;
    _waiting.add(commands);
    return flush(ink);
  }

  bool flush(AppInk ink) {
    var drawn = false;
    while (_waiting.isNotEmpty &&
        (_waiting.length > maxWaitingDraws || _ready(_waiting.first, ink))) {
      _drawn(_waiting.removeAt(0), ink);
      drawn = true;
    }
    return drawn;
  }

  bool _ready(List<Object?> commands, AppInk ink) =>
      picturesOf(commands).every(ink.settled);

  void _drawn(List<Object?> commands, AppInk ink) {
    if (_size.isEmpty) return clear();
    var from = 0;
    for (var at = 0; at < commands.length; at = after(commands, at)) {
      if (commands[at] == resetCommand) from = after(commands, at);
    }
    if (from > 0) clear();
    final recorder = PictureRecorder();
    final canvas = Canvas(recorder, Offset.zero & _size);
    if (image case final held?) canvas.drawImage(held, .zero, Paint());
    ink.inCanvas(
      () => ink.onto(canvas, (canvas) {
        (_replay ??= Replay(ink)).run(commands.sublist(from), canvas, ink);
      }),
    );
    final picture = recorder.endRecording();
    final next = picture.toImageSync(_size.width.toInt(), _size.height.toInt());
    picture.dispose();
    image?.dispose();
    image = next;
  }

  void dispose() {
    clear();
    _waiting.clear();
  }

  void clear() {
    image?.dispose();
    image = null;
    _replay = null;
  }
}
