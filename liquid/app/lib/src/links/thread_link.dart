import 'package:flutter/foundation.dart';

const threadLink = 'liquid://thread/';
const threadLinkLimit = 1024;

typedef ThreadLink = ({String environment, String thread, String? message});

final _id = RegExp(r'^[A-Za-z0-9](?:[A-Za-z0-9._:-]{0,198}[A-Za-z0-9])?$');
final _escapedColon = RegExp('%3A', caseSensitive: false);

String? threadLinkOf(ThreadLink link) {
  final ids = [link.environment, link.thread, ?link.message];
  if (!ids.every(_id.hasMatch)) return null;
  final text = '$threadLink${ids.map(Uri.encodeComponent).join('/')}';
  return text.length > threadLinkLimit ? null : text;
}

ThreadLink? parseThreadLink(String text) {
  if (text.length > threadLinkLimit || !text.startsWith(threadLink)) {
    return null;
  }
  final ids = [
    for (final part in text.substring(threadLink.length).split('/'))
      part.replaceAll(_escapedColon, ':'),
  ];
  if (!ids.every(_id.hasMatch)) return null;
  return switch (ids) {
    [final environment, final thread] => (
      environment: environment,
      thread: thread,
      message: null,
    ),
    [final environment, final thread, final message] => (
      environment: environment,
      thread: thread,
      message: message,
    ),
    _ => null,
  };
}

final askedLink = ValueNotifier<String?>(null);
