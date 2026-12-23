import 'composer_trigger.dart' show scriptPunctuation;

final _mention = RegExp(
  '(^|\\s|$scriptPunctuation)'
  r'@(?:"((?:\\.|[^"\\])*)"|([^\s@"]+))(?=\s)',
  unicode: true,
);
final _package = RegExp(
  r'^[a-z0-9][a-z0-9._-]*\/[a-z0-9][a-z0-9._-]*(?:\/[^\s@"]+)*$',
);
final _decorator = RegExp(
  r'^[\p{ID_Start}_$][\p{ID_Continue}.$\u200c\u200d]*\(',
  unicode: true,
);
final _trailing = RegExp('[.,!?;:…’”»›]|$scriptPunctuation', unicode: true);

final _agentName = RegExp(r'^[a-z][a-z0-9-]*$');
final _escaped = RegExp(r'["\\]');

String fileMention(String path) {
  final bare = '@$path';
  final reads = fileMentionsIn('$bare ');
  final plain =
      reads.length == 1 &&
      reads.single.path == path &&
      !path.contains(r'$') &&
      !_agentName.hasMatch(path);
  return plain
      ? bare
      : '@"${path.replaceAllMapped(_escaped, (at) => '\\${at[0]}')}"';
}

List<({int start, int end, String path, bool quoted})> fileMentionsIn(
  String text,
) => [
  if (text.contains('@'))
    for (final match in _mention.allMatches(text))
      if (_pathOf(match) case final path? when path.isNotEmpty)
        (
          start: match.start + match[1]!.length,
          end: match[3] == null
              ? match.end
              : match.end - match[3]!.length + path.length,
          path: path,
          quoted: match[2] != null,
        ),
];

String? _pathOf(Match match) {
  if (match[2] case final quoted?) {
    return quoted.replaceAllMapped(RegExp(r'\\(["\\])'), (at) => at[1]!);
  }
  final path = _withoutEnd(match[3]!);
  return _package.hasMatch(path) || _decorator.hasMatch(path) ? null : path;
}

String _withoutEnd(String path) {
  int extra(String open, String close) =>
      close.allMatches(path).length - open.allMatches(path).length;
  final spare = {')': extra('(', ')'), '）': extra('（', '）')};
  var end = path.length;
  while (end > 0) {
    final char = path[end - 1];
    if (spare[char] case final count?) {
      if (count <= 0) break;
      spare[char] = count - 1;
    } else if (char == '（' || !_trailing.hasMatch(char)) {
      break;
    }
    end--;
  }
  return path.substring(0, end);
}
