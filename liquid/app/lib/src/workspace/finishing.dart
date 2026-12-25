import 'package:flutter/foundation.dart';

class Finishing() {
  final _held = <Object, VoidCallback>{};

  @visibleForTesting
  int get length => _held.length;

  VoidCallback add(VoidCallback finish) {
    final place = Object();
    _held[place] = finish;
    return () => _held.remove(place);
  }

  void run() {
    for (final finish in [..._held.values]) {
      finish();
    }
  }
}
