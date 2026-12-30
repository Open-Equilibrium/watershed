import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../owned_subtree.dart';
import '../rust/api/cells.dart';
import '../rust/api/table_files.dart';
import '../rust/api/workspace.dart';
import '../theme/theme.dart';
import 'lookup.dart';
import 'paste_questions.dart';
import 'region.dart';
import 'workspace_state.dart';

typedef ImportTarget = ({String? area, String? parent, String? page});

const _mostRows = 20000;
const _mostCells = 200000;

Future<void> importTables(
  BuildContext context,
  WorkspaceState state, {
  required List<String> paths,
  ImportTarget? target,
  BridgeTable? into,
  bool Function()? here,
}) async {
  final shownIn = Navigator.of(context).context;
  final region = regionIn(context);
  final named = switch (paths) {
    [final path] => '“${path.split(Platform.pathSeparator).last}”',
    _ => '${paths.length} files',
  };
  final added = switch (target) {
    (:final area?, parent: _, page: null) => state.unsaved.opening(area, here),
    _ => null,
  };
  final BridgeTableImport files;
  try {
    files = await readTableFiles(paths: paths);
  } on Object catch (error) {
    return state.report('Liquid did not read $named: $error');
  }
  var canceled = false;
  final BridgeImported done;
  try {
    done = await state.inTurn(
      'Importing $named',
      (write) => write(
        (workspace) => workspace.importTables(
          files: files,
          place: target == null
              ? null
              : BridgeImportPlace(
                  area: target.area,
                  parent: target.parent,
                  page: target.page,
                ),
          into: into?.id,
          region: region,
        ),
        (done) => done.applied,
      ),
      told: () => switch (files.progress()) {
        BridgeImportProgress(:final done, :final total) when total > 0 =>
          'Importing $named: ${grouped(done)} of ${counted(total, 'row')}',
        _ => 'Importing $named',
      },
      cancel: () {
        canceled = true;
        files.cancel();
      },
    );
  } on Object catch (error) {
    return canceled
        ? state.inform('Import canceled. Nothing was added.')
        : state.report('Liquid did not import $named: $error');
  }
  if (!done.fits) return state.inform(_tooLong(done.sheets));
  final title = _title(done, named, into);
  final notes = _notes(done, into);
  final told = notes.isEmpty ? title : '$title. ${notes.join(' ')}';
  final undo = switch (done.applied) {
    null => null,
    final applied => () => unawaited(
      state.revertChanges([applied.action], undoes: true),
    ),
  };
  final page = done.applied?.page;
  if ((target?.area, page) case (final area?, final page?) when added != null) {
    added(OpenPage(area, page), told, undo: undo);
  } else {
    final table = into == null ? done.tables.firstOrNull?.table : null;
    state.inform(
      told,
      undo: undo,
      open: table == null || target?.page != null
          ? null
          : () => state.openTable(table),
    );
  }
  if (notes.isEmpty || !shownIn.mounted) return;
  final open = done.sheets.any(
    (sheet) => sheet.total > 0 && (sheet.rows == 0 || sheet.same < sheet.rows),
  );
  final ask = open ? state.askLiquid : null;
  final goal = into == null
      ? 'Liquid'
      : 'my Table “${titled(into.name)}” in Liquid';
  await showOwnedDialog<void>(
    context: shownIn,
    builder: (_) => _ImportMessage(
      title: title,
      notes: notes,
      undo: undo,
      ask: ask == null
          ? null
          : () => ask(
              undo == null
                  ? 'Bring this into $goal, without doubles, and tell me what '
                        'does not fit: ${paths.join(', ')}'
                  : 'I imported this into $goal, but not everything fit. '
                        'Correct what is missing or wrong there, merge rows '
                        'that now stand twice, and tell me what you changed: '
                        '${paths.join(', ')}',
            ),
    ),
  );
}

String _tooLong(List<BridgeSheetCheck> sheets) => switch (sheets) {
  [final sheet] when sheet.rows > _mostRows =>
    '“${sheet.file}” has ${grouped(sheet.rows)} rows. Liquid imports up to '
        '${grouped(_mostRows)} at once. Nothing was added.',
  [final sheet] =>
    '“${sheet.file}” has too many columns. Liquid imports up to '
        '${grouped(_mostCells)} cells and 500 fields at once. Nothing was '
        'added.',
  _ =>
    'Liquid imports up to ${grouped(_mostRows)} rows, ${grouped(_mostCells)} '
        'cells and 500 fields at once. Nothing was added. Leave some files '
        'out.',
};

String _title(BridgeImported done, String named, BridgeTable? into) {
  if (done.applied == null) return 'Nothing was imported from $named';
  if (into != null) {
    final own = done.tables
        .where((table) => table.table == into.id)
        .firstOrNull;
    final BridgeImportedTable(:added, :changed, :values) =
        own ?? done.tables.first;
    return [
      if (added > 0 || changed == 0)
        'Imported $named: ${counted(added, 'row')} added'
      else
        'Imported $named',
      if (changed > 0)
        '${counted(values, 'value')} changed in ${counted(changed, 'row')}',
    ].join(added > 0 ? ', ' : ': ');
  }
  final added = done.tables.fold(0, (sum, table) => sum + table.added);
  final names = [for (final table in done.tables) titled(table.name)];
  final where = switch (names) {
    [final one] => '“$one”',
    [...final most, final last] when names.length < 4 =>
      '${_quoted(most)} and “$last”',
    _ => '${names.length} Tables',
  };
  return 'Imported ${counted(added, 'row')} into $where';
}

String _quoted(List<String> all, [int most = 3]) => [
  all.take(most).map((it) => '“$it”').join(', '),
  if (all.length > most) 'and more',
].join(' ');

List<String> _notes(BridgeImported done, BridgeTable? into) {
  final table = titled(into?.name ?? '');
  final cut = done.sheets.where((sheet) => sheet.unclosed != null);
  if (cut.isNotEmpty) {
    return [
      for (final sheet in cut)
        '${done.sheets.length > 1 ? '“${sheet.file}”' : 'The file'} ends '
            'inside a quoted text. The quote opens in line '
            '${grouped(sheet.unclosed!)} and never closes, so the end of the '
            'file may be missing.',
    ];
  }
  final unmatched = done.applied == null
      ? done.sheets.where((sheet) => sheet.unmatched)
      : const <BridgeSheetCheck>[];
  if (unmatched.isNotEmpty) {
    return [
      for (final sheet in unmatched)
        'No column of “${sheet.file}” has the name of a field in “$table”.',
    ];
  }
  return [
    for (final sheet in done.sheets)
      for (final note in _sheetNotes(sheet, table))
        done.sheets.length > 1 ? '${sheet.file}: $note' : note,
    if (done.automations.isNotEmpty)
      '${_quoted(done.automations)} did not start. Rows from a file start no '
          'Automation.',
  ];
}

List<String> _sheetNotes(BridgeSheetCheck sheet, String table) {
  final BridgeSheetCheck(:rows, :added, :changed, :same, :left) = sheet;
  final BridgeSheetCheck(:twice, :several, :clashes, :unknown) = sheet;
  final BridgeSheetCheck(:doubled, :doubles, :unknowns) = sheet;
  final lower = rows - added - changed - same - left;
  final made = sheet.into == null
      ? const <BridgeColumnCheck>[]
      : sheet.columns.where((column) => column.to == .new_);
  final fresh = [
    for (final column in made)
      if (column.alike == 0) column,
  ];
  return [
    if (sheet.total == 0)
      'The file is empty.'
    else if (rows == 0)
      'The file has only one line. It was read as the names of the '
          'columns, so there was no row to add.'
    else if (sheet.into != null && same == rows)
      '${rows == 1 ? 'The row is' : 'All ${counted(rows, 'row')} are'} already in '
          '“$table”.',
    if (rows > 0 && !sheet.named)
      'The first line was read as a row, because it does not look like the '
          'names of the columns.',
    if (sheet.others.isNotEmpty)
      'It was read with ${_separator(sheet.separator)}, but '
          '${sheet.others.map(_separator).join(' or ')} would also fit.',
    if (lower > 0)
      '${counted(lower, 'row')} stayed out, because a lower one has the same '
          'ID: ${_quoted(twice)}.',
    if (left > 0)
      '${counted(left, 'row')} stayed out, because more than one row of '
          '“$table” has the same ID: ${_quoted(several)}.',
    if (clashes.isNotEmpty)
      '${_quoted(clashes)} ${clashes.length == 1 ? 'has' : 'have'} other '
          'values in an earlier file. The ones in this file count.',
    if (unknown > 0)
      '${counted(unknown, 'row')} had an ID that is not in “$table” and got a '
          'new one: ${_quoted(unknowns, 2)}.',
    if (doubled > 0)
      '${counted(doubled, 'row')} ${doubled == 1 ? 'has' : 'have'} the same first '
          'value as ${doubled == 1 ? 'a row' : 'rows'} already in “$table”: '
          '${_quoted(doubles, 2)}. ${doubled == 1 ? 'It was added as a new row' : 'They were added as new rows'}.',
    if (fresh case [final column])
      'No field is named “${column.name}”, so it became a new field.'
    else if (fresh.isNotEmpty)
      '${fresh.length} columns have no field of their name, so they became new '
          'fields: ${_quoted([for (final column in fresh) column.field])}.',
    for (final column in made)
      if (column.alike > 0)
        'The field “${column.name}” already took another column of that name, '
            'so this one became a new field, “${column.field}”.',
    for (final column in sheet.columns)
      if (sheet.into == null && column.field != column.name)
        '“${column.name}” became the field “${column.field}”.',
    for (final column in sheet.columns) ..._columnNotes(column, rows, table),
  ];
}

String _separator(String? separator) => switch (separator) {
  ';' => 'semicolons',
  ',' => 'commas',
  '\t' => 'tabs',
  '|' => 'vertical bars',
  _ => 'no separator',
};

List<String> _columnNotes(BridgeColumnCheck column, int rows, String table) {
  final name = '“${titled(column.name)}”';
  final BridgeColumnCheck(:errors, :times, :filled, :options) = column;
  if (column.to == .leaveOut) {
    return [
      if (filled > 0 || errors > 0)
        '$name stayed out with ${counted(filled + errors, 'value')}, because '
            '${column.fillsItself ? 'this field takes none from a file' : 'a Table holds up to 500 fields'}.',
    ];
  }
  return [
    if (column.cut)
      '$name is only the start of a longer name. A name has up to 200 '
          'characters.',
    if (column.alike > 1 && column.to == .field)
      '“$table” has ${column.alike} fields named $name. The values '
          'went into the first free one.',
    if (column.misfit case final misfit?) _misfit(name, misfit, rows),
    if (errors > 0)
      '$name: ${counted(errors, 'error value')} such as #N/A stayed out.',
    if (times > 0 && column.kind == .date)
      '$name: the time of day stayed out in ${counted(times, 'row')}.',
    if (column.unsure && column.kind == .date)
      '$name reads two ways. It was read as '
          '${column.dayFirst ? 'day, month, year' : 'month, day, year'}.',
    if (column.unsure && column.kind == .number)
      '$name reads two ways. It was read with a decimal '
          '${column.decimal == ',' ? 'comma' : 'point'}.',
    if (column.to == .field && options.isNotEmpty)
      '$name has ${counted(options.length, 'new option')}: '
          '${_quoted(options)}.',
  ];
}

String _misfit(String name, BridgeColumnMisfit misfit, int rows) {
  final BridgeColumnMisfit(:count, :asText) = misfit;
  final one = count == 1;
  final place = switch (misfit.problem) {
    .missing when asText != null || misfit.answer == .empty =>
      'more than once or not at all',
    .several => 'more than once',
    _ => null,
  };
  final question = BridgePasteQuestion(
    field: name,
    problem: misfit.problem,
    table: misfit.table,
    mayAdd: false,
    rows: const [],
    count: count,
    examples: misfit.examples,
    asText: asText,
  );
  final became = switch (misfit.answer) {
    .asText => '${one ? 'It is' : 'They are'} in the field “$asText”.',
    .empty => '${one ? 'It' : 'They'} stayed out, as no field is free.',
    .addRows when asText != null =>
      'New names were added there as rows, the others are in the field '
          '“$asText”.',
    .addRows =>
      one ? 'It was added there as a row.' : 'They were added there as rows.',
  };
  final told = place == null
      ? misfitText(question, rows)
      : '${_quoted(misfit.examples, 2)} ${one ? 'is' : 'are'} in '
            '${titled(misfit.table)} $place';
  return '$name: $told. $became';
}

class const _ImportMessage({
  required final String title,
  required final List<String> notes,
  required final VoidCallback? undo,
  required final VoidCallback? ask,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    VoidCallback closing(VoidCallback run) => () {
      Navigator.of(context).pop();
      run();
    };
    return ActionDialog(
      key: const Key('import message'),
      title: title,
      dismiss: 'Done',
      primaryDismiss: true,
      actions: [
        if (ask case final ask?)
          SecondaryButton(
            key: const Key('import ask'),
            label: 'Ask an agent',
            focusable: true,
            onPressed: closing(ask),
          ),
        if (undo case final undo?)
          SecondaryButton(
            key: const Key('import undo'),
            label: 'Undo',
            focusable: true,
            onPressed: closing(undo),
          ),
      ],
      children: [
        for (final note in notes) Text(note, style: compactStyle(ws.text)),
        if (ask != null)
          Text(
            'An agent can merge rows and sort out what did not fit. It reads '
            'the file, so its provider sees what is in it. The file is on '
            'this computer, so an agent on another one cannot open it. '
            'Nothing is sent before you send the message.',
            style: compactStyle(ws.textMuted),
          ),
      ],
    );
  }
}
