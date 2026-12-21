import 'package:flutter/widgets.dart';

mixin Listening<T extends StatefulWidget> on State<T> {
  final _listened = <(Listenable, VoidCallback)>[];

  void listen(Listenable? listenable, VoidCallback listener) {
    if (listenable == null) return;
    listenable.addListener(listener);
    _listened.add((listenable, listener));
  }

  @override
  void dispose() {
    for (final (listenable, listener) in _listened) {
      listenable.removeListener(listener);
    }
    super.dispose();
  }
}
