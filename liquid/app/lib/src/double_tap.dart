import 'dart:async';

import 'package:flutter/gestures.dart';

import 'owns.dart';

class DoubleTap() implements Owned {
  Timer? _again;
  Object? _last;

  bool follows(Object target) {
    final second = _last == target && (_again?.isActive ?? false);
    _again?.cancel();
    _last = target;
    _again = second ? null : Timer(kDoubleTapTimeout, () {});
    return second;
  }

  @override
  void dispose() => _again?.cancel();
}
