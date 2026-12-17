const _maxLength = 60;

String issueBranch(String displayKey, String title, Set<String> taken) {
  final base = _slug('${displayKey.replaceFirst('#', '')} $title');
  var name = _cut(base, _maxLength);
  for (var next = 2; taken.contains(name); next++) {
    final suffix = '-$next';
    name = '${_cut(base, _maxLength - suffix.length)}$suffix';
  }
  return name;
}

String _slug(String text) => text
    .toLowerCase()
    .replaceAll(RegExp('[^a-z0-9]+'), '-')
    .replaceAll(RegExp(r'^-+|-+$'), '');

String _cut(String slug, int length) {
  if (slug.length <= length) return slug;
  final cut = slug.substring(0, length);
  final at = cut.lastIndexOf('-');
  final word = slug[length] == '-' || at < 0 ? cut : cut.substring(0, at);
  return word.replaceAll(RegExp(r'-+$'), '');
}
