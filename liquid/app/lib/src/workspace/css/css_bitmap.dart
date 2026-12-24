import 'dart:ui';

import 'css_canvas.dart';
import 'css_ink.dart';
import 'css_limits.dart';

final class CanvasBitmap() {
  Replay? _replay;
  Image? image;

  int get pixels => (image?.width ?? 0) * (image?.height ?? 0);

  void draw(Size size, List<Object?> commands, AppInk ink) {
    if (size.isEmpty) return clear();
    var from = 0;
    for (var at = 0; at < commands.length; at = after(commands, at)) {
      if (commands[at] == resetCommand) from = after(commands, at);
    }
    if (from > 0) clear();
    final recorder = PictureRecorder();
    final canvas = Canvas(recorder, Offset.zero & size);
    if (image case final held?) canvas.drawImage(held, .zero, Paint());
    ink.inCanvas(
      () => ink.onto(canvas, (canvas) {
        (_replay ??= Replay(ink)).run(commands.sublist(from), canvas, ink);
      }),
    );
    final picture = recorder.endRecording();
    final next = picture.toImageSync(size.width.toInt(), size.height.toInt());
    picture.dispose();
    image?.dispose();
    image = next;
  }

  void clear() {
    image?.dispose();
    image = null;
    _replay = null;
  }
}

typedef _Draw = ({int id, Size size, List<Object?> commands, DrawParts parts});

final class CanvasDraws({required final CanvasBitmap? Function(int id) shown}) {
  final _hidden = <int, CanvasBitmap>{};
  var _waiting = <_Draw>[];

  Image? image(int id) => (id < 0 ? _hidden[id] : shown(id))?.image;

  int get hiddenPixels =>
      _hidden.values.fold(0, (sum, bitmap) => sum + bitmap.pixels);

  DrawParts add(int id, Size size, List<Object?> commands) {
    final parts = DrawParts.of(commands);
    _waiting.add((id: id, size: size, commands: commands, parts: parts));
    return parts;
  }

  Set<int> flush(AppInk ink) {
    final waiting = _waiting;
    _waiting = [];
    int over(int Function(DrawParts parts) of, int most) =>
        waiting.fold(0, (sum, draw) => sum + of(draw.parts)) - most;
    var commands = over((parts) => parts.count, maxDrawCommands);
    var bytes = over((parts) => parts.bytes, maxDrawBytes);
    final (drawn, held) = (<int>{}, <int>{});
    for (final draw in waiting) {
      final (:id, :parts, size: _, commands: _) = draw;
      final free = !held.contains(id) && !parts.canvases.any(held.contains);
      final late = commands > 0 || bytes > 0;
      if (late || free && parts.pictures.every(ink.settled)) {
        commands -= parts.count;
        bytes -= parts.bytes;
        _draw(draw, ink);
        drawn.add(id);
      } else {
        held
          ..add(id)
          ..addAll(parts.canvases);
        _waiting.add(draw);
      }
    }
    return drawn;
  }

  void _draw(_Draw draw, AppInk ink) {
    final _Draw(:id, :size, :commands) = draw;
    if (id >= 0) return shown(id)?.draw(size, commands, ink);
    if (size.isEmpty) return _hidden.remove(id)?.clear();
    (_hidden[id] ??= CanvasBitmap()).draw(size, commands, ink);
    if (_hidden.length > maxWatched) {
      throw const AppRefused('It uses more than $maxWatched canvases.');
    }
  }

  void clear() {
    for (final bitmap in _hidden.values) {
      bitmap.clear();
    }
    _hidden.clear();
    _waiting.clear();
  }
}
