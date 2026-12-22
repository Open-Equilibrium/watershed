import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

class TitleBar extends StatelessWidget {
  const TitleBar({super.key});

  static const _window = MethodChannel('liquid/window');

  static void _call(String method) =>
      unawaited(_window.invokeMethod<void>(method).catchError((Object _) {}));

  static void closeWindow() => _call('close');

  @override
  Widget build(BuildContext context) => GestureDetector(
    behavior: HitTestBehavior.translucent,
    onPanStart: (_) => _call('drag'),
    onDoubleTap: () => _call('doubleClick'),
  );
}
