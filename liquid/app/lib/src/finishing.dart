import 'package:flutter/foundation.dart';

class Finishing() {
  final _held = <Object, bool Function()>{};

  @visibleForTesting
  int get length => _held.length;

  VoidCallback add(VoidCallback finish) => addFitting(() {
    finish();
    return true;
  });

  VoidCallback addFitting(bool Function() finish) {
    final place = Object();
    _held[place] = finish;
    return () => _held.remove(place);
  }

  bool run() => [
    for (final finish in [..._held.values]) finish(),
  ].every((fits) => fits);
}
