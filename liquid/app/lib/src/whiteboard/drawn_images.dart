import 'dart:math' as math;
import 'dart:ui' as ui;

class DrawnImages<K>({
  required final Future<ui.Image?> Function(K key, int width) _draw,
  required final ui.VoidCallback _onDrawn,
}) {
  static const kept = 12;

  final _drawn = <K, (int, ui.Image)>{};
  final _asked = <K, int>{};
  final _inView = <K>{};
  var _closed = false;

  var _count = 0;

  int get drawn => _count;

  int get bytes => _drawn.values.fold(
    0,
    (sum, drawn) => sum + drawn.$2.width * drawn.$2.height * 4,
  );

  void beginFrame() => _inView.clear();

  ui.Image? shown(K key, int width) {
    _inView.add(key);
    final drawn = _drawn.remove(key);
    if (drawn != null) _drawn[key] = drawn;
    if (drawn == null || drawn.$1 < width) _ask(key, width);
    return drawn?.$2;
  }

  void _ask(K key, int width) {
    if ((_asked[key] ?? 0) >= width) return;
    _asked[key] = width;
    _draw(key, width).then((image) {
      if (image == null) return;
      if (_closed || _asked[key] != width) {
        image.dispose();
        return;
      }
      _drawn.remove(key)?.$2.dispose();
      _drawn[key] = (width, image);
      final unseen = [
        for (final key in _drawn.keys)
          if (!_inView.contains(key)) key,
      ];
      for (final key in unseen.take(math.max(0, _drawn.length - kept))) {
        _drawn.remove(key)?.$2.dispose();
        _asked.remove(key);
      }
      _count++;
      _onDrawn();
    }, onError: (Object _) {});
  }

  void close() {
    _closed = true;
    for (final (_, image) in _drawn.values) {
      image.dispose();
    }
    _drawn.clear();
  }
}
