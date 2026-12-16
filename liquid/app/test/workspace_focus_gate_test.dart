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
  (
    file: 'lib/src/workspace/app_connections.dart',
    method: 'showAppConnections',
    reason: 'connections dialog from its command, synchronous',
  ),
  (
    file: 'lib/src/workspace/app_draft.dart',
    method: '_askDrop',
    reason: 'drop confirmation dialog, synchronous',
  ),
  (
    file: 'lib/src/workspace/app_draft.dart',
    method: 'discardDraft',
    reason: 'discard confirmation dialog, synchronous',
  ),
  (
    file: 'lib/src/workspace/app_kit.dart',
    method: 'build',
    reason: 'picker row tap, synchronous pointer',
  ),
  (
    file: 'lib/src/workspace/markdown_view.dart',
    method: '_selectionChanged',
    reason: 'cite toolbar for the text the person selects, synchronous',
  ),
  (
    file: 'lib/src/workspace/markdown_view.dart',
    method: 'build',
    reason: 'Tab moves into the cite toolbar, synchronous key',
  ),
  (
    file: 'lib/src/workspace/block_handle.dart',
    method: '_sync',
    reason:
        'handle shown while hovered, selected or its menu is open, synchronous',
  ),
  (
    file: 'lib/src/workspace/chooser.dart',
    method: 'chooseOne',
    reason: 'choice dialog opened by its caller, synchronous',
  ),
  (
    file: 'lib/src/workspace/code_block.dart',
    method: '_openPicker',
    reason: 'language picker tap, synchronous pointer',
  ),
  (
    file: 'lib/src/workspace/field_menu.dart',
    method: 'confirmDeleteField',
    reason: 'delete confirmation dialog from the field menu, synchronous',
  ),
  (
    file: 'lib/src/workspace/field_menu.dart',
    method: 'confirmRemoveOption',
    reason: 'remove confirmation dialog from the field menu, synchronous',
  ),
  (
    file: 'lib/src/workspace/formula_field.dart',
    method: '_typed',
    reason: 'formula menu follows typed text, synchronous',
  ),
  (
    file: 'lib/src/workspace/history_dialog.dart',
    method: '_conflict',
    reason: 'conflict dialog after a revert, guarded by its request in _revert',
  ),
  (
    file: 'lib/src/workspace/history_dialog.dart',
    method: '_purgeDeleted',
    reason: 'purge confirmation dialog, synchronous',
  ),
  (
    file: 'lib/src/workspace/history_dialog.dart',
    method: '_revert',
    reason: 'revert confirmation dialog, synchronous',
  ),
  (
    file: 'lib/src/workspace/markdown_export.dart',
    method: 'exportMarkdown',
    reason: 'subpages question from the export command, synchronous',
  ),
  (
    file: 'lib/src/workspace/missing_workspace.dart',
    method: '_confirmStartNew',
    reason: 'start-new confirmation dialog, synchronous',
  ),
  (
    file: 'lib/src/workspace/page_delete.dart',
    method: 'deletePageAsked',
    reason: 'delete confirmation dialog, synchronous',
  ),
  (
    file: 'lib/src/workspace/page_history.dart',
    method: '_purge',
    reason: 'purge confirmation dialog, synchronous',
  ),
  (
    file: 'lib/src/workspace/power_bar.dart',
    method: '_showBlock',
    reason: 'Power Bar shows a Block, selected after each read guarded by its request',
  ),
  (
    file: 'lib/src/workspace/roles.dart',
    method: 'protectTable',
    reason: 'protect-table dialog after its allowances read, guarded by its request',
  ),
  (
    file: 'lib/src/workspace/row_menu.dart',
    method: '_show',
    reason: 'row menu shown from a tap, synchronous',
  ),
  (
    file: 'lib/src/workspace/row_menu.dart',
    method: 'toggleMenu',
    reason: 'row menu toggled from a tap, synchronous',
  ),
  (
    file: 'lib/src/workspace/section/section_links.dart',
    method: 'showLinkDialog',
    reason: 'link dialog opened by its caller, synchronous',
  ),
  (
    file: 'lib/src/workspace/section/section_editor.dart',
    method: '_apply',
    reason: 'applies an edit to the text field, synchronous',
  ),
  (
    file: 'lib/src/workspace/section/section_editor.dart',
    method: '_menu',
    reason: 'context menu from a right click, synchronous pointer',
  ),
  (
    file: 'lib/src/workspace/section/section_editor.dart',
    method: '_onModel',
    reason: 'clamps the selection after a model change, synchronous',
  ),
  (
    file: 'lib/src/workspace/section/section_editor.dart',
    method: '_shortcut',
    reason: 'keyboard shortcut, synchronous',
  ),
  (
    file: 'lib/src/workspace/section/section_editor.dart',
    method: '_take',
    reason: 'cut, synchronous',
  ),
  (
    file: 'lib/src/workspace/section/section_editor.dart',
    method: 'backspace',
    reason: 'Backspace key, synchronous',
  ),
  (
    file: 'lib/src/workspace/section/section_editor.dart',
    method: 'deleteForward',
    reason: 'Delete key, synchronous',
  ),
  (
    file: 'lib/src/workspace/section/section_editor.dart',
    method: 'drag',
    reason: 'pointer drag, synchronous',
  ),
  (
    file: 'lib/src/workspace/section/section_editor.dart',
    method: 'editLink',
    reason: 'link dialog Save, selection after the dialog guarded by its choice request',
  ),
  (
    file: 'lib/src/workspace/section/section_editor.dart',
    method: 'enter',
    reason: 'Enter key, synchronous',
  ),
  (
    file: 'lib/src/workspace/section/section_editor.dart',
    method: 'hoverLink',
    reason: 'link card opened on hover, synchronous pointer',
  ),
  (
    file: 'lib/src/workspace/section/section_editor.dart',
    method: 'move',
    reason: 'arrow keys, synchronous',
  ),
  (
    file: 'lib/src/workspace/section/section_editor.dart',
    method: 'moveLine',
    reason:
        'vertical arrow keys; the deferred landing is guarded by its request',
  ),
  (
    file: 'lib/src/workspace/section/section_editor.dart',
    method: 'paste',
    reason: 'paste, synchronous',
  ),
  (
    file: 'lib/src/workspace/section/section_editor.dart',
    method: 'pasteLink',
    reason: 'paste of a link, synchronous',
  ),
  (
    file: 'lib/src/workspace/section/section_editor.dart',
    method: 'pasteParagraphs',
    reason: 'paste of paragraphs, synchronous',
  ),
  (
    file: 'lib/src/workspace/section/section_editor.dart',
    method: 'select',
    reason: 'selection primitive; callers gate their deferred effects',
  ),
  (
    file: 'lib/src/workspace/section/section_editor.dart',
    method: 'selectAll',
    reason: 'select-all shortcut, synchronous',
  ),
  (
    file: 'lib/src/workspace/section/section_editor.dart',
    method: 'setLink',
    reason: 'link set from the link dialog, synchronous',
  ),
  (
    file: 'lib/src/workspace/section/section_editor.dart',
    method: 'toggleFold',
    reason: 'fold toggle, synchronous pointer',
  ),
  (
    file: 'lib/src/workspace/section/section_editor.dart',
    method: 'typeText',
    reason: 'typed text, synchronous',
  ),
  (
    file: 'lib/src/workspace/section_block.dart',
    method: '_choose',
    reason: 'block choice from the slash menu, synchronous',
  ),
  (
    file: 'lib/src/workspace/section_block.dart',
    method: '_keepEquals',
    reason: 'formula kept with a space, synchronous',
  ),
  (
    file: 'lib/src/workspace/section_block.dart',
    method: '_openFormula',
    reason: 'inline calculation popover after its references load, guarded by its request',
  ),
  (
    file: 'lib/src/workspace/section_block.dart',
    method: '_openMenu',
    reason: 'slash menu opened by typing, synchronous',
  ),
  (
    file: 'lib/src/workspace/section_block.dart',
    method: '_pasteBlocks',
    reason: 'paste of blocks, synchronous',
  ),
  (
    file: 'lib/src/workspace/section_block.dart',
    method: '_rangeKey',
    reason: 'range key, synchronous',
  ),
  (
    file: 'lib/src/workspace/section_block.dart',
    method: '_read',
    reason: 'value selection after a read, guarded by the commit request it carries',
  ),
  (
    file: 'lib/src/workspace/source_page.dart',
    method: '_remove',
    reason: 'remove confirmation dialog, synchronous',
  ),
  (
    file: 'lib/src/workspace/table_block_edits.dart',
    method: '_togglePanel',
    reason: 'field panel toggled from a tap, synchronous',
  ),
  (
    file: 'lib/src/workspace/table_block_title.dart',
    method: '_deleteView',
    reason: 'last-View dialog after its reads, guarded by its request',
  ),
  (
    file: 'lib/src/workspace/table_page.dart',
    method: '_delete',
    reason:
        'delete confirmation dialog after its reads, guarded by its request',
  ),
  (
    file: 'lib/src/workspace/table_page.dart',
    method: '_purge',
    reason: 'purge confirmation dialog, synchronous',
  ),
  (
    file: 'lib/src/workspace/table_pickers.dart',
    method: 'pickTable',
    reason:
        'Add a View dialog after its Views read, guarded by the choice request',
  ),
  (
    file: 'lib/src/workspace/whiteboard_block.dart',
    method: '_changed',
    reason: 'below-board affordance follows focus state, synchronous',
  ),
  (
    file: 'lib/src/workspace/workspace_general.dart',
    method: '_askName',
    reason: 'rename dialog for an area or a Page, synchronous',
  ),
];

final changes = [
  RegExp(r'requestFocus\('),
  RegExp(r'autofocus:\s*true'),
  RegExp(r'FocusScope\.of\([^)]*\)\.requestFocus'),
  RegExp(r'\.unfocus\('),
  RegExp(r'\.selection\s*=[^=]'),
  RegExp(r'\bshowDialog\b'),
  RegExp(r'(?<!_connection!)\.show\(\)'),
  RegExp(r'Overlay\.of\([^)]*\)\.insert\('),
  RegExp(r'\bupdateSelection\('),
  RegExp(r'\bselection\.value\s*=[^=]'),
  RegExp(r'(?<!void |> )\bselect\('),
  RegExp(r'\.place\('),
];

final deferred = RegExp(
  r'\b(then|whenComplete|addPostFrameCallback|Future|Future\.delayed|Timer|Timer\.run|scheduleMicrotask)\(|addListener\(|onFocusChange:',
);

final focusChange = RegExp(
  r'requestFocus\(|autofocus:\s*true|FocusScope\.of|\.unfocus\(',
);

final gated = RegExp(r'then: \(\) =>');

final guard = RegExp(r'\b(requestIsCurrent|isCurrent|navigationIsCurrent)\(');

final awaited = RegExp(r'\bawait\b');

final listened = RegExp(r'\w*[Ff]ocus\w*\.addListener\((\w+)\)');

String memberName(String header) {
  final head = header.split('(').first.split('=').first;
  return RegExp(r'(\w+)(?:<[^<>]*>)?\s*$').firstMatch(head)?.group(1) ?? '';
}

final statement = RegExp(
  r'^\s*(final|var|const|late|return|if|for|while|switch|await|else|try|throw|yield|assert|do|\w+:)',
);

bool startsMember(String line) {
  if (line.startsWith('  ')) {
    return line.length > 2 &&
        !' })],/@'.contains(line[2]) &&
        line.contains('(') &&
        !line.trimRight().endsWith(',') &&
        !statement.hasMatch(line);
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
    final method = memberName(lines[from]);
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
    final prefix = line.substring(0, column);
    if (gated.hasMatch(prefix)) continue;
    if (!allowedSites.contains((file, method))) {
      problems.add('$where is not allowlisted: ${line.trim()}');
      continue;
    }
    final guarded =
        guard.hasMatch(prefix) ||
        [for (var j = from; j < at; j++) lines[j]].any(guard.hasMatch);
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
        final text = j == at
            ? prefix.replaceFirst(RegExp(r'\bawait\s*$'), '')
            : lines[j];
        if (awaited.hasMatch(text)) afterAwait = true;
      }
    }
    if (afterAwait && !guarded) {
      problems.add(
        '$where runs after an await in an async scope: ${line.trim()}',
      );
    }
    if (inDeferred && !guarded) {
      problems.add('$where runs in a deferred closure: ${line.trim()}');
    }
    if (inListener && focusChange.hasMatch(line)) {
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

  test('the scan reports a focus, dialog, popover or selection after an await, in a deferred closure or a focus listener unless its request is checked', () {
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

  Future<void> _ask() async {
    await Future<void>.value();
    await showDialog<void>(context: context, builder: _dialog);
  }

  void _pop() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _card.show();
    });
  }

  Future<void> _pick() async {
    await Future<void>.value();
    select((para: 0, offset: 0));
  }

  Future<void> _move() async {
    final request = state.beginNavigation();
    await Future<void>.value();
    if (!requestIsCurrent(request)) return;
    await showDialog<void>(context: context, builder: _dialog);
  }
}
''';
    final allowed = [
      for (final method in [
        '_left',
        '_go',
        '_later',
        '_ask',
        '_pop',
        '_pick',
        '_move',
      ])
        (file: 'fixture.dart', method: method, reason: 'planted'),
    ];
    final result = scanFile('fixture.dart', fixture, allowed);
    expect(result.problems, hasLength(6), reason: result.problems.join('\n'));
    expect(
      result.problems.join('\n'),
      allOf(
        contains('_go'),
        contains('_left'),
        contains('_later'),
        contains('_ask'),
        contains('_pop'),
        contains('_pick'),
        isNot(contains('_move')),
      ),
    );
  });
}
