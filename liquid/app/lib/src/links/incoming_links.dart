import 'package:flutter/services.dart';

import 'thread_link.dart';

const _channel = MethodChannel('liquid/links');

Future<void> followIncomingLinks() async {
  _channel.setMethodCallHandler((call) async {
    if (call.method == 'open') _ask(call.arguments);
  });
  _ask(await _channel.invokeMethod<Object>('listen'));
}

void _ask(Object? link) {
  if (link is String) askedLink.value = link;
}
