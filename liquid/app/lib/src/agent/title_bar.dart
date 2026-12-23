import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

class const TitleBar({super.key}) extends StatelessWidget {
  static const _window = MethodChannel('liquid/window');

  static void _call(String method) =>
      unawaited(_window.invokeMethod<void>(method).catchError((Object _) {}));

  static void closeWindow() => _call('close');

  @override
  Widget build(BuildContext context) => GestureDetector(
    behavior: .translucent,
    onPanStart: (_) => _call('drag'),
    onDoubleTap: () => _call('doubleClick'),
  );
}
