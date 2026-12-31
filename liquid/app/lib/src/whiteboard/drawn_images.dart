import 'dart:math' as math;
import 'dart:ui' as ui;

class DrawnImages<K>({
  required final Future<ui.Image?> Function(K key, int width) _draw,
  required final ui.VoidCallback _onDrawn,
  final void Function(K)? onFailed,
}) {
  static const kept = 12;

  final _drawn = <K, (int, ui.Image)>{};
  final _asked = <K, int>{};
  final _inView = <K>{};
  var _closed = false;
  var _generation = 0;

  var _count = 0;

  int get drawn => _count;

  int get bytes => _drawn.values.fold(
    0,
    (sum, drawn) => sum + drawn.$2.width * drawn.$2.height * 4,
  );

  void beginFrame() => _inView.clear();

  ui.Image? shown(K key, int? width) {
    _inView.add(key);
    final drawn = _drawn.remove(key);
    if (drawn != null) _drawn[key] = drawn;
    if (width != null && (drawn == null || drawn.$1 < width)) _ask(key, width);
    return drawn?.$2;
  }

  void _ask(K key, int width) {
    if ((_asked[key] ?? 0) >= width) return;
    final generation = _generation;
    _asked[key] = width;
    _draw(key, width).then(
      (image) {
        if (image == null) return;
        if (_closed || generation != _generation || _asked[key] != width) {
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
      },
      onError: (Object _) {
        if (!_closed && generation == _generation && _asked[key] == width) {
          onFailed?.call(key);
        }
      },
    );
  }

  void retry(K key) => _asked.remove(key);

  void pause() {
    _generation++;
    _asked.clear();
  }

  int trim(int limit) {
    while (_drawn.length > limit) {
      _drawn.remove(_drawn.keys.first)!.$2.dispose();
    }
    return _drawn.length;
  }

  void close() {
    _closed = true;
    trim(0);
  }
}
