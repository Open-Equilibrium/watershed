import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../after_build.dart';

mixin ReadDelay<T extends StatefulWidget> on State<T> {
  bool get needsDelay => true;
  bool get armed => _armed;
  bool _armed = false;
  Timer? _arming;

  late final AppLifecycleListener _front;

  final Set<PhysicalKeyboardKey> _held = {
    ...HardwareKeyboard.instance.physicalKeysPressed,
  };

  void decided(VoidCallback decision) {
    if (_armed) decision();
  }

  KeyEventResult skipHeld(FocusNode node, KeyEvent event) {
    if (!_held.contains(event.physicalKey)) return .ignored;
    if (event is KeyUpEvent) _held.remove(event.physicalKey);
    return .handled;
  }

  @override
  void initState() {
    super.initState();
    if (!needsDelay) {
      _armed = true;
      return;
    }
    _front = AppLifecycleListener(onStateChange: (_) => arm());
    afterBuild(arm);
  }

  void arm() {
    _armed = false;
    _arming?.cancel();
    if (WidgetsBinding.instance.lifecycleState
        case null || AppLifecycleState.resumed) {
      _arming = Timer(const Duration(milliseconds: 500), () => _armed = true);
    }
  }

  @override
  void dispose() {
    _arming?.cancel();
    if (needsDelay) _front.dispose();
    super.dispose();
  }
}
