import 'dart:ui' as ui;

import 'package:flutter/services.dart';

final class WithoutClipboard(final BinaryMessenger _real)
    extends BinaryMessenger {
  static final _platform = SystemChannels.platform;

  @override
  Future<ByteData?>? send(String channel, ByteData? message) {
    if (channel == _platform.name && message != null) {
      final call = _platform.codec.decodeMethodCall(message);
      if (call.method.startsWith('Clipboard.')) {
        return Future.value(_platform.codec.encodeSuccessEnvelope(null));
      }
    }
    return _real.send(channel, message);
  }

  @override
  void setMessageHandler(String channel, MessageHandler? handler) =>
      _real.setMessageHandler(channel, handler);

  @override
  Future<void> handlePlatformMessage(
    String channel,
    ByteData? data,
    ui.PlatformMessageResponseCallback? callback,
  ) async => ui.channelBuffers.push(channel, data, callback ?? (_) {});
}
