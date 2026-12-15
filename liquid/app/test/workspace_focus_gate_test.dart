import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

const gate = 'lib/src/workspace/focus_gate.dart';

const direct = <String, (int, String)>{
  'lib/src/workspace/arranged_page.dart': (1, 'tile pointer-down, synchronous'),
  'lib/src/workspace/block_handle.dart': (
    1,
    'menu close from MenuButton.hide, synchronous click or tap-outside',
  ),
  'lib/src/workspace/code_block.dart': (
    2,
    'leave key and picker close (pick or tap-outside), synchronous',
  ),
  'lib/src/workspace/math_block.dart': (1, 'Escape key, synchronous'),
  'lib/src/workspace/row_popover.dart': (
    1,
    'Enter key on the cell field, synchronous',
  ),
  'lib/src/workspace/section/section_editor.dart': (
    1,
    'pointer-down in the text, synchronous',
  ),
  'lib/src/workspace/section_block.dart': (
    1,
    'formula card close from Done or Space key, synchronous',
  ),
  'lib/src/workspace/source_page.dart': (
    1,
    'Enter key on the name field, synchronous',
  ),
  'lib/src/workspace/table_block_query.dart': (
    2,
    'search button and clear-search tap, synchronous',
  ),
  'lib/src/workspace/table_block_title.dart': (
    1,
    'cell leave key, synchronous',
  ),
  'lib/src/workspace/table_query.dart': (
    1,
    'Enter key on the filter value field, synchronous',
  ),
  'lib/src/workspace/table_selection.dart': (
    4,
    'cell tap, picker close, and edit commit or end from key handlers, synchronous',
  ),
  'lib/src/workspace/whiteboard_block.dart': (
    1,
    'tap outside the board, synchronous pointer',
  ),
};

final changes = [
  RegExp(r'requestFocus\('),
  RegExp(r'autofocus:\s*true'),
  RegExp(r'FocusScope\.of\([^)]*\)\.requestFocus'),
  RegExp(r'\.unfocus\('),
  RegExp(r'\.selection\s*=[^=]'),
];

bool changesFocus(String line) =>
    changes.any((change) => change.hasMatch(line));

void main() {
  test('Workspace focus and selection changes pass the focus gate or a named direct handler', () {
    final sites = <String, List<String>>{};
    for (final file in Directory(
      'lib/src/workspace',
    ).listSync(recursive: true)) {
      if (file is! File || !file.path.endsWith('.dart') || file.path == gate) {
        continue;
      }
      final lines = file.readAsLinesSync();
      sites[file.path] = [
        for (var at = 0; at < lines.length; at++)
          if (changesFocus(lines[at]))
            '${file.path}:${at + 1}: ${lines[at].trim()}',
      ];
    }
    final found = [
      for (final MapEntry(:key, :value) in sites.entries)
        if (value.length != (direct[key]?.$1 ?? 0)) ...value,
    ];
    expect(found, isEmpty, reason: found.join('\n'));
    final stale = [
      for (final path in direct.keys)
        if (sites[path]?.isEmpty ?? true) path,
    ];
    expect(
      stale,
      isEmpty,
      reason: 'remove allowlist entries with no direct focus change',
    );
  });
}
