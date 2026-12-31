import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart' show FocusNode;

class SaveOnBlur({
  super.debugLabel,
  super.onKeyEvent,
  required final Finishing finishing,
  required final VoidCallback save,
}) extends FocusNode {
  this {
    addListener(() {
      if (hasFocus) {
        finishing._active = this;
      } else {
        _forget();
        save();
      }
    });
  }

  void _forget() {
    if (finishing._active == this) finishing._active = null;
  }

  @override
  void dispose() {
    _forget();
    super.dispose();
  }
}

class Finishing() {
  SaveOnBlur? _active;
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

  bool run() {
    final results = [
      for (final finish in [..._held.values]) finish(),
    ];
    _active?.save();
    return results.every((fits) => fits);
  }
}
