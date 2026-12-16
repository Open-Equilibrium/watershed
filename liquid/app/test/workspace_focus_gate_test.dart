import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

const gate = 'lib/src/workspace/focus_gate.dart';

typedef Site = ({String file, String method, String reason});

const direct = <Site>[
  (
    file: 'lib/src/workspace/arranged_page.dart',
    method: '_tile',
    reason: 'tile pointer-down, synchronous',
  ),
  (
    file: 'lib/src/workspace/block_handle.dart',
    method: '_closed',
    reason: 'menu close from MenuButton.hide, synchronous click or tap-outside',
  ),
  (
    file: 'lib/src/workspace/code_block.dart',
    method: '_leave',
    reason: 'leave key, synchronous',
  ),
  (
    file: 'lib/src/workspace/code_block.dart',
    method: '_closePicker',
    reason: 'picker close (pick or tap-outside), synchronous',
  ),
  (
    file: 'lib/src/workspace/math_block.dart',
    method: '_key',
    reason: 'Escape key, synchronous',
  ),
  (
    file: 'lib/src/workspace/row_popover.dart',
    method: '_value',
    reason: 'Enter key on the cell field, synchronous',
  ),
  (
    file: 'lib/src/workspace/section/section_editor.dart',
    method: 'down',
    reason: 'pointer-down in the text, synchronous',
  ),
  (
    file: 'lib/src/workspace/section_block.dart',
    method: '_backFromFormula',
    reason: 'formula card close from Enter, Escape or Space key, synchronous',
  ),
  (
    file: 'lib/src/workspace/source_page.dart',
    method: '_body',
    reason: 'Enter key on the name field, synchronous',
  ),
  (
    file: 'lib/src/workspace/table_block_query.dart',
    method: '_setupLine',
    reason: 'search button tap, synchronous',
  ),
  (
    file: 'lib/src/workspace/table_block_query.dart',
    method: '_searchField',
    reason: 'clear-search tap, synchronous',
  ),
  (
    file: 'lib/src/workspace/table_block_title.dart',
    method: '_leave',
    reason: 'cell leave key, synchronous',
  ),
  (
    file: 'lib/src/workspace/table_query.dart',
    method: '_submit',
    reason: 'Enter key on the filter value field, synchronous',
  ),
  (
    file: 'lib/src/workspace/table_selection.dart',
    method: 'tap',
    reason: 'cell tap, synchronous',
  ),
  (
    file: 'lib/src/workspace/table_selection.dart',
    method: 'closePick',
    reason: 'picker close, synchronous',
  ),
  (
    file: 'lib/src/workspace/table_selection.dart',
    method: 'commit',
    reason: 'edit commit from key handlers, synchronous',
  ),
  (
    file: 'lib/src/workspace/table_selection.dart',
    method: '_endEdit',
    reason: 'edit end from key handlers, synchronous',
  ),
  (
    file: 'lib/src/workspace/whiteboard_block.dart',
    method: 'build',
    reason: 'tap outside the board, synchronous pointer',
  ),
];

final changes = [
  RegExp(r'requestFocus\('),
  RegExp(r'autofocus:\s*true'),
  RegExp(r'FocusScope\.of\([^)]*\)\.requestFocus'),
  RegExp(r'\.unfocus\('),
  RegExp(r'\.selection\s*=[^=]'),
];

final deferred = RegExp(
  r'\b(then|whenComplete|addPostFrameCallback|Future|Future\.delayed|Timer|Timer\.run|scheduleMicrotask)\(|addListener\(|onFocusChange:',
);

final awaited = RegExp(r'\bawait\b');

final listened = RegExp(r'addListener\((\w+)\)');

final named = RegExp(r'(\w+)\s*(\(|=>|=|\{)');

bool startsMember(String line) {
  if (line.startsWith('  ')) {
    return line.length > 2 && !' })],/@'.contains(line[2]);
  }
  return line.isNotEmpty &&
      !' })],/@'.contains(line[0]) &&
      !line.startsWith('import') &&
      !line.startsWith('export') &&
      !line.startsWith('part');
}

({List<(String, String)> sites, List<String> problems}) scanFile(
  String file,
  String source,
  Iterable<Site> allowed,
) {
  final lines = source.split('\n');
  final listeners = {
    for (final match in listened.allMatches(source)) match.group(1)!,
  };
  final allowedSites = {for (final site in allowed) (site.file, site.method)};
  final sites = <(String, String)>[];
  final problems = <String>[];
  for (var at = 0; at < lines.length; at++) {
    final line = lines[at];
    final columns = [
      for (final change in changes)
        if (change.firstMatch(line) case final match?) match.start,
    ];
    if (columns.isEmpty) continue;
    final column = columns.reduce((a, b) => a < b ? a : b);
    var from = at;
    while (from > 0 && !startsMember(lines[from])) {
      from--;
    }
    final method = named.firstMatch(lines[from])?.group(1) ?? '';
    final stack = <(int, String)>[];
    for (var j = from; j <= at; j++) {
      final text = j == at ? lines[j].substring(0, column) : lines[j];
      for (var k = 0; k < text.length; k++) {
        if (text[k] == '{') {
          stack.add((j, lines[j]));
        } else if (text[k] == '}' && stack.isNotEmpty) {
          stack.removeLast();
        }
      }
    }
    sites.add((file, method));
    final where = '$file:${at + 1} $method';
    if (!allowedSites.contains((file, method))) {
      problems.add('$where is not allowlisted: ${line.trim()}');
      continue;
    }
    final prefix = line.substring(0, column);
    final inDeferred =
        deferred.hasMatch(prefix) ||
        stack.any((opener) => deferred.hasMatch(opener.$2));
    final inListener = listeners.contains(method);
    final asyncAt = stack.lastIndexWhere(
      (opener) => opener.$2.contains('async'),
    );
    var afterAwait = false;
    if (asyncAt >= 0) {
      for (var j = stack[asyncAt].$1; j <= at; j++) {
        final text = j == at ? prefix : lines[j];
        if (awaited.hasMatch(text)) afterAwait = true;
      }
    }
    if (afterAwait) {
      problems.add(
        '$where runs after an await in an async scope: ${line.trim()}',
      );
    }
    if (inDeferred) {
      problems.add('$where runs in a deferred closure: ${line.trim()}');
    }
    if (inListener) {
      problems.add('$where runs in a focus listener: ${line.trim()}');
    }
  }
  return (sites: sites, problems: problems);
}

void main() {
  test('every Workspace focus change is gated or a direct site allowlisted per file and method, never after an await, in a deferred closure or in a focus listener', () {
    final sites = <(String, String)>{};
    final problems = <String>[];
    for (final file in Directory(
      'lib/src/workspace',
    ).listSync(recursive: true)) {
      if (file is! File || !file.path.endsWith('.dart') || file.path == gate) {
        continue;
      }
      final result = scanFile(file.path, file.readAsStringSync(), direct);
      sites.addAll(result.sites);
      problems.addAll(result.problems);
    }
    expect(problems, isEmpty, reason: problems.join('\n'));
    final stale = [
      for (final site in direct)
        if (!sites.contains((site.file, site.method)))
          '${site.file} ${site.method}',
    ];
    expect(
      stale,
      isEmpty,
      reason: 'remove allowlist entries with no direct focus change',
    );
  });

  test('the scan reports an allowlisted focus after an await, in a deferred closure or in a focus listener', () {
    const fixture = '''
class Fixture {
  void _listen() {
    _focus.addListener(_left);
  }

  void _left() {
    _focus.requestFocus();
  }

  Future<void> _go() async {
    await Future<void>.value();
    _focus.requestFocus();
  }

  void _later() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _focus.requestFocus();
    });
  }
}
''';
    final allowed = [
      for (final method in ['_left', '_go', '_later'])
        (file: 'fixture.dart', method: method, reason: 'planted'),
    ];
    final result = scanFile('fixture.dart', fixture, allowed);
    expect(result.problems, hasLength(3), reason: result.problems.join('\n'));
    expect(
      result.problems.join('\n'),
      allOf(contains('_go'), contains('_left'), contains('_later')),
    );
  });
}
