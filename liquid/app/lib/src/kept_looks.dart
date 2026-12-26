import 'package:flutter/widgets.dart';

class KeptLooks<K extends Object>({final int most = 400}) {
  final _kept = <K, (Object, Widget)>{};

  Widget call(K key, Object look, WidgetBuilder build) {
    if (_kept[key] case (final had, final shown) when had == look) return shown;
    _kept.remove(key);
    if (_kept.length >= most) _kept.remove(_kept.keys.first);
    final shown = Builder(builder: build);
    _kept[key] = (look, shown);
    return shown;
  }

  void clear() => _kept.clear();
}
