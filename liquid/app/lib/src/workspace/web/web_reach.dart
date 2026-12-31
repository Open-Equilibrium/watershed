import 'dart:io';

enum WebReach() {
  internet,
  own,
  never,
}

Future<List<InternetAddress>> Function(String host) lookUp = (host) =>
    InternetAddress.lookup(host).timeout(const Duration(seconds: 10));

Future<WebReach?> reachOf(String host) async {
  final name = host.toLowerCase().replaceFirst(RegExp(r'\.$'), '');
  if (name == 'localhost' || name.endsWith('.localhost')) return .never;
  final List<InternetAddress> found;
  try {
    found = await lookUp(name);
  } on Exception {
    return null;
  }
  if (found.isEmpty) return null;
  final reached = {for (final address in found) _reach(address.rawAddress)};
  return reached.reduce((a, b) => a.index > b.index ? a : b);
}

WebReach _reach(List<int> address) => switch (address) {
  [0 || 127 || >= 224, _, _, _] || [169, 254, _, _] => .never,
  [10, _, _, _] ||
  [172, >= 16 && < 32, _, _] ||
  [192, 168, _, _] ||
  [100, >= 64 && < 128, _, _] => .own,
  [_, _, _, _] => .internet,
  [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff, ...final inner] ||
  [0, 0x64, 0xff, 0x9b, 0, 0, 0, 0, 0, 0, 0, 0, ...final inner] ||
  [
    0x20,
    0x02,
    ...final inner && [_, _, _, _, ...],
  ] => _reach(inner.sublist(0, 4)),
  [0xfc || 0xfd, ...] => .own,
  [>= 0x20 && < 0x40, ...] => .internet,
  _ => .never,
};
