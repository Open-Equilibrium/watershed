import 'package:flutter/services.dart';

import 'notification_gate.dart';

typedef NotifiedThread = ({String environment, String thread});

abstract interface class SystemNotifications() {
  set onOpen(void Function(NotifiedThread thread)? open);

  Future<bool> askPermission();

  Future<void> show(
    NotifiedThread thread, {
    required String title,
    required String body,
  });

  void withdraw(Iterable<NotifiedThread> threads);

  void badge(int count);

  void play(NotificationKind kind);
}

class ChannelNotifications() implements SystemNotifications {
  static const _channel = MethodChannel('liquid/notifications');

  @override
  set onOpen(void Function(NotifiedThread thread)? open) =>
      _channel.setMethodCallHandler(
        open == null
            ? null
            : (call) async {
                if (call.arguments
                    case {
                      'environment': final String environment,
                      'thread': final String thread,
                    }
                    when call.method == 'open') {
                  open((environment: environment, thread: thread));
                }
              },
      );

  @override
  Future<bool> askPermission() async =>
      await _channel.invokeMethod<bool>('ask') ?? false;

  @override
  Future<void> show(
    NotifiedThread thread, {
    required String title,
    required String body,
  }) => _channel.invokeMethod<void>('show', {
    ..._arguments(thread),
    'title': title,
    'body': body,
  });

  @override
  void withdraw(Iterable<NotifiedThread> threads) =>
      _send('withdraw', [for (final thread in threads) _arguments(thread)]);

  @override
  void badge(int count) => _send('badge', count);

  @override
  void play(NotificationKind kind) => _send('play', kind.name);

  static Map<String, String> _arguments(NotifiedThread thread) => {
    'environment': thread.environment,
    'thread': thread.thread,
  };

  void _send(String method, Object arguments) =>
      _channel.invokeMethod<void>(method, arguments).ignore();
}
