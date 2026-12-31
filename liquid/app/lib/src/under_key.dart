T? underKey<K, T>(
  K key, {
  required K Function() now,
  required T Function() write,
}) => now() == key ? write() : null;
