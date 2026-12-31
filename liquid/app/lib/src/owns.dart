import 'dart:async';

import 'package:flutter/widgets.dart';

abstract interface class Owned() {
  void dispose();
}

mixin Owns<T extends StatefulWidget> on State<T> {
  final _ends = <VoidCallback>[];

  O own<O extends Object>(O owned) {
    _ends.add(switch (owned) {
      final Owned owned => owned.dispose,
      final ChangeNotifier owned => owned.dispose,
      final AnimationController owned => owned.dispose,
      final StreamSubscription<Object?> owned => owned.cancel,
      _ => throw ArgumentError.value(owned, 'owned', 'has no known end'),
    });
    return owned;
  }

  void listen(Listenable? listenable, VoidCallback listener) {
    if (listenable == null) return;
    listenable.addListener(listener);
    _ends.add(() => listenable.removeListener(listener));
  }

  @override
  void dispose() {
    for (final end in _ends.reversed) {
      end();
    }
    super.dispose();
  }
}
