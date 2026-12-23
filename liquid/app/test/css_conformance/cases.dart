import 'dart:io';
import 'dart:ui';

const folder = 'test/css_conformance';

typedef Drawn = ({String name, Rect? box, List<Rect> lines});

typedef Snapshot = ({
  String head,
  List<Drawn> elements,
  List<List<int?>>? paint,
});

final class Case(final String topic, String block) {
  this {
    final lines = block.split('\n');
    final words = lines.first.split(' ');
    final parts = lines.skip(1).join('\n').split(_line);
    name = words.first;
    css = parts[0];
    view = parts[1].trim();
    script = parts.elementAtOrNull(3)?.trim() ?? '';
    options = {
      for (final word in words.skip(1))
        word.split('=').first: word.split('=').skip(1).join('='),
    };
  }

  late final String name;
  late final String css;
  late final String view;
  late final String script;
  late final Map<String, String> options;

  static final _line = RegExp(r'^---$', multiLine: true);

  List<({double width, double scale, bool dark})> get screens => [
    for (final scale in const [1.0, 2.0])
      for (final width in (options['widths'] ?? '400').split(','))
        for (final dark in [false, if (options.containsKey('dark')) true])
          (width: double.parse(width), scale: scale, dark: dark),
  ];

  List<double?> get times => [
    for (final time in options['at']?.split(',') ?? const <String?>[null])
      time == null ? null : double.parse(time),
  ];

  double? get step => switch (options['paint']) {
    final step? => double.parse(step),
    null => null,
  };
}

Map<String, String> _blocks(String path) => {
  for (final block in File(
    path,
  ).readAsStringSync().split(RegExp('^=== ', multiLine: true)).skip(1))
    block.split(RegExp(r'[ \n]')).first: block,
};

List<Case> casesOf(String topic) => casesIn('$folder/cases/$topic.txt', topic);

List<Case> casesIn(String path, String topic) => [
  for (final block in _blocks(path).values) Case(topic, block),
];

Map<String, List<Snapshot>> expectedOf(String topic) => {
  for (final MapEntry(:key, :value) in _blocks(
    '$folder/expected/$topic.txt',
  ).entries)
    key: [
      for (final part in value.split(RegExp('^# ', multiLine: true)).skip(1))
        snapshotOf(part.trimRight().split('\n')),
    ],
};

Map<String, String> knownDifferences() => {
  if (!Platform.environment.containsKey('CSS_DIFFERENCES'))
    for (final line in File('$folder/known.txt').readAsLinesSync())
      if (line.split(': ') case [final name, ...final reason]
          when reason.isNotEmpty)
        name: reason.join(': '),
};

Snapshot snapshotOf(List<String> lines) {
  final at = lines.indexOf(':');
  return (
    head: lines.first,
    elements: [
      for (final line in lines.sublist(1, at < 0 ? null : at))
        _element(line.trim()),
    ],
    paint: at < 0
        ? null
        : [for (final line in lines.skip(at + 1)) ..._rows(line)],
  );
}

Drawn _element(String line) {
  final [head, ...rest] = line.split(' | ');
  final name = head.split(' ').first;
  final box = head.substring(name.length + 1);
  return (
    name: name,
    box: box == '-' ? null : _rect(box),
    lines: [
      for (final text in rest)
        for (final line in text.split(', ')) _rect(line),
    ],
  );
}

Rect _rect(String text) {
  final [x, y, w, h] = [for (final part in text.split(' ')) double.parse(part)];
  return .fromLTWH(x, y, w, h);
}

List<List<int?>> _rows(String line) {
  final at = line.indexOf('x ');
  final row = [
    for (final run in line.substring(at + 2).split(' '))
      for (
        var i = 0;
        i < int.parse(run.split('*').elementAtOrNull(1) ?? '1');
        i++
      )
        _colour(run.split('*').first),
  ];
  return .filled(int.parse(line.substring(0, at)), row);
}

int? _colour(String text) {
  if (text == '-') return null;
  final whole = text.length == 3
      ? text.split('').map((digit) => digit * 2).join()
      : text;
  return int.parse(whole, radix: 16);
}
