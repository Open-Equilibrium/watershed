import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../../web_linux.dart';

typedef WebAnswer = Future<Object?> Function(
  String what,
  Map<Object?, Object?>,
);

abstract final class WebEngine() {
  static const _channel = MethodChannel('liquid/web');

  static bool here = Platform.isMacOS || Platform.isLinux;

  static Widget Function(int id) view = (id) => Platform.isLinux
      ? LinuxWebView(id, key: ValueKey(id))
      : ExcludeSemantics(
          child: AppKitView(
            key: ValueKey(id),
            viewType: 'liquid/web',
            creationParams: id,
            creationParamsCodec: const StandardMessageCodec(),
          ),
        );

  static Future<void> call(String method, Map<String, Object?> args) =>
      _channel.invokeMethod<void>(method, args);

  static void listen(WebAnswer answer) => _channel.setMethodCallHandler(
    (call) => answer(call.method, call.arguments as Map<Object?, Object?>),
  );
}
