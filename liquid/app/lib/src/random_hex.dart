import 'dart:math';

String randomHex(int bytes) {
  final random = Random.secure();
  return List.generate(
    bytes,
    (_) => random.nextInt(256).toRadixString(16).padLeft(2, '0'),
  ).join();
}

String randomUuid() {
  final hex = randomHex(16);
  return [
    for (final (from, to) in [(0, 8), (8, 12), (12, 16), (16, 20), (20, 32)])
      hex.substring(from, to),
  ].join('-');
}
