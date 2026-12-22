import '../../workspace/inline_math.dart' show inlineMath;
import '../citation_text.dart';
import '../composer_trigger.dart' show scriptPunctuation;

enum PromptChipKind { citation, key, file, skill }

typedef PromptChip = ({int start, int end, PromptChipKind kind, String value});

const _amount = r'[0-9][0-9_]*(?:[kK]|[mMbBtT]n?|[eE][0-9]+)?';
const _skillEnd = '\\s|\$|$scriptPunctuation';
final _skill = RegExp(
  '((?:^|\\s|$scriptPunctuation)[*~]*)\\p{Sc}'
  '(?!$_amount(?:-$_amount)?(?![a-zA-Z0-9_-]|:[a-zA-Z0-9_-]))'
  '(?=[a-zA-Z0-9:_-]*[a-zA-Z])'
  '([a-zA-Z0-9][a-zA-Z0-9_-]*(?::[a-zA-Z0-9_-]+)*)(?!:?\$)'
  '(?=$_skillEnd|[*~.,;:!?…)\\]}"\'’”»]+(?=$_skillEnd))',
  unicode: true,
);
final _mention = RegExp(r'(^|\s)@(?:"((?:\\.|[^"\\])*)"|([^\s@"]+))(?=\s)');
final _fileLink = RegExp(
  '((?:^|\\s|$scriptPunctuation)[(*~"\'“‘«»„‚‹›]*)'
  r'\[((?:\\.|[^\[\]\\]){0,512})\]\(([^)\s]+)\)'
  '(?=[*~)"\'«“‘‹.,!?;:…’”»›]*(?:\\s|$scriptPunctuation))',
  unicode: true,
);
final _scheme = RegExp(r'^[A-Za-z][A-Za-z0-9+.-]*:');
final _drive = RegExp(r'^[A-Za-z]:[\\/]');
final _package = RegExp(
  r'^[a-z0-9][a-z0-9._-]*\/[a-z0-9][a-z0-9._-]*(?:\/[^\s@"]+)*$',
);
final _decorator = RegExp(
  r'^[\p{ID_Start}_$][\p{ID_Continue}.$\u200c\u200d]*\(',
  unicode: true,
);
final _trailing = RegExp('[.,!?;:…’”»›]|$scriptPunctuation', unicode: true);

List<PromptChip> promptChips(
  String line, {
  required bool last,
  required bool Function(String name) isSkill,
}) {
  final chips = <PromptChip>[
    for (final (:start, :end, :citation, :secured) in promptTokensIn(line))
      (
        start: start,
        end: end,
        kind: citation == null ? PromptChipKind.key : PromptChipKind.citation,
        value: secured ?? '',
      ),
  ];
  final text = last ? line : '$line\n';
  final math = [if (line.contains(r'$')) ...inlineMath.allMatches(line)];
  void put(int start, int end, PromptChipKind kind, String value) {
    bool touches(int from, int to) => start < to && end > from;
    if (chips.any((chip) => touches(chip.start, chip.end)) ||
        math.any((formula) => touches(formula.start, formula.end))) {
      return;
    }
    chips.add((start: start, end: end, kind: kind, value: value));
  }

  if (text.contains('](')) {
    for (final match in _fileLink.allMatches(text)) {
      final path = _filePath(match[2]!, match[3]!);
      if (path == null) continue;
      put(match.start + match[1]!.length, match.end, PromptChipKind.file, path);
    }
  }
  if (text.contains('@')) {
    for (final match in _mention.allMatches(text)) {
      final quoted = match[2];
      final path =
          quoted?.replaceAllMapped(RegExp(r'\\(["\\])'), (at) => at[1]!) ??
          _withoutEnd(match[3]!);
      if (path.isEmpty ||
          quoted == null &&
              (_package.hasMatch(path) || _decorator.hasMatch(path))) {
        continue;
      }
      put(
        match.start + match[1]!.length,
        quoted == null ? match.end - match[3]!.length + path.length : match.end,
        PromptChipKind.file,
        path,
      );
    }
  }
  if (_currency.hasMatch(text)) {
    for (final match in _skill.allMatches(text)) {
      if (!isSkill(match[2]!)) continue;
      put(
        match.start + match[1]!.length,
        match.end,
        PromptChipKind.skill,
        match[2]!,
      );
    }
  }
  return chips..sort((a, b) => a.start.compareTo(b.start));
}

final _currency = RegExp(r'\p{Sc}', unicode: true);

bool namesSkill(String text) => _currency.hasMatch(text);

String? _filePath(String label, String link) {
  if (link.startsWith('//')) return null;
  var path = link;
  try {
    path = Uri.decodeComponent(link);
  } on ArgumentError catch (_) {}
  if (_scheme.hasMatch(path) && !_drive.hasMatch(path)) return null;
  final name = label.replaceAllMapped(RegExp(r'\\(.)'), (at) => at[1]!);
  return name == path.split(RegExp(r'[/\\]')).last && name.isNotEmpty
      ? path
      : null;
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
