typedef DelimitedText = ({List<List<String>> rows, bool columnsCut});

const maxTableColumns = 1024;

String? tableDelimiter(String path) {
  final lower = path.toLowerCase();
  return lower.endsWith('.csv')
      ? ','
      : lower.endsWith('.tsv')
      ? '\t'
      : null;
}

final _separatorLine = RegExp(r'^(?:sep=;|"sep=;")[\r\n]');

String _withoutMark(String text) =>
    text.startsWith('\u{FEFF}') ? text.substring(1) : text;

String _csvDelimiter(String text) {
  if (_separatorLine.hasMatch(text)) return ';';
  ({int commas, int semicolons})? header;
  var commas = 0, semicolons = 0, records = 0;
  var quoted = false, content = false;
  String? decided() {
    final count = (commas: commas, semicolons: semicolons);
    commas = semicolons = 0;
    content = false;
    final first = header;
    if (first == null) {
      header = count;
      return count.semicolons == 0 ? ',' : null;
    }
    records++;
    if (count.semicolons != first.semicolons) return ',';
    return first.commas == 0 || count.commas != first.commas ? ';' : null;
  }

  for (var at = 0; at < text.length; at++) {
    final char = text[at];
    if (char == '"') quoted = !quoted;
    if (!quoted && (char == '\n' || char == '\r')) {
      if (!content) continue;
      if (decided() case final delimiter?) return delimiter;
      continue;
    }
    content = true;
    if (quoted) continue;
    if (char == ',') commas++;
    if (char == ';') semicolons++;
  }
  if (content && !quoted) {
    if (decided() case final delimiter?) return delimiter;
  }
  final first = header;
  if (records > 0 || first == null) return ',';
  return first.semicolons > first.commas ? ';' : ',';
}

DelimitedText readDelimited(String source, String delimiter) {
  final text = _withoutMark(source);
  final between = delimiter == ',' ? _csvDelimiter(text) : delimiter;
  final boundary = RegExp('["\\r\\n$between]');
  final rows = <List<String>>[];
  final cell = StringBuffer();
  var row = <String>[];
  var quoted = false, columnsCut = false, open = false;
  void endCell() {
    row.length < maxTableColumns ? row.add('$cell') : columnsCut = true;
    cell.clear();
  }

  void endRow() {
    endCell();
    rows.add(row);
    row = [];
    open = false;
  }

  var at = 0;
  while (at < text.length && (text[at] == '\r' || text[at] == '\n')) {
    at++;
  }
  while (at < text.length) {
    final char = text[at];
    open = true;
    if (char == '"' && quoted && text.startsWith('"', at + 1)) {
      cell.write('"');
      at += 2;
    } else if (char == '"' && (quoted || cell.isEmpty)) {
      quoted = !quoted;
      at++;
    } else if (!quoted && char == between) {
      endCell();
      at++;
    } else if (!quoted && (char == '\n' || char == '\r')) {
      endRow();
      at += text.startsWith('\r\n', at) ? 2 : 1;
    } else {
      final next = text.indexOf(boundary, at + 1);
      final end = next < 0 ? text.length : next;
      cell.write(text.substring(at, end));
      at = end;
    }
  }
  if (open) endRow();
  return (rows: rows, columnsCut: columnsCut);
}
