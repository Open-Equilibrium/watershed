import 'dart:async';

import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import '../after_build.dart';
import '../controls.dart';
import '../entry_switch.dart';
import '../format.dart' hide grouped;
import '../format.dart' as format show grouped;
import '../menu.dart';
import '../owned_subtree.dart';
import '../rust/api/database.dart';
import '../rust/api/table_files.dart';
import '../rust/api/workspace.dart';
import '../rust/api/cells.dart' show BridgePasteQuestion;
import 'field_panel.dart' show fieldKindIcon, fieldKindName;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'chooser.dart';
import 'lookup.dart';
import 'page_icon.dart';
import 'paste_questions.dart';
import 'region.dart';
import 'table_import_model.dart';
import 'workspace_state.dart';

part 'table_import_columns.dart';

const mostImportedRows = 20000;
const _mostImportedCells = 200000;
const _wide = 600.0;

Future<void> importTables(
  BuildContext context,
  WorkspaceState state, {
  required List<String> paths,
  ImportTarget? target,
  BridgeTable? into,
  bool Function()? here,
}) async {
  final model = TableImportModel(
    state: state,
    paths: paths,
    region: regionIn(context),
    target: target,
    into: into,
  );
  final added = switch (target) {
    (:final area?, parent: _, page: null) => state.unsaved.opening(area, here),
    _ => null,
  };
  unawaited(model.load());
  try {
    while (true) {
      if (!context.mounted) return;
      final import = await showOwnedDialog<bool>(
        context: context,
        builder: (_) => TableImportDialog(model: model),
      );
      if (!(import ?? false)) return;
      if (await model.run()) break;
    }
    if (model.imported case final done?) {
      void undo() => unawaited(state.undo());
      final page = done.applied?.page;
      if ((target?.area, page) case (final area?, final page?)
          when added != null) {
        added(OpenPage(area, page), model.told, undo: undo);
      } else {
        final table = into == null ? done.tables.firstOrNull?.table : null;
        state.inform(
          model.told,
          undo: undo,
          open: table == null || target?.page != null
              ? null
              : () => state.openTable(table),
        );
      }
    }
  } on Object catch (error) {
    if (model.canceled) {
      state.inform('Import canceled. Nothing was added.');
    } else {
      state.report('Liquid did not import ${model.named}: $error');
    }
  } finally {
    model.dispose();
  }
}

String _tooLong(BridgeSheetCheck sheet) => sheet.rows > mostImportedRows
    ? '“${sheet.file}” has ${format.grouped(sheet.rows)} rows. Liquid imports '
          'up to ${format.grouped(mostImportedRows)} at once. Nothing was added.'
    : '“${sheet.file}” has too many columns. Liquid imports up to '
          '${format.grouped(_mostImportedCells)} cells and 500 fields at once. '
          'Nothing was added.';

class const TableImportDialog({
  super.key,
  required final TableImportModel model,
}) extends StatefulWidget {
  @override
  State<TableImportDialog> createState() => _TableImportDialogState();
}

class _TableImportDialogState() extends State<TableImportDialog> {
  TableImportModel get _model => widget.model;

  var _changesOpen = false;
  var _columnsOpen = false;
  var _closed = false;

  @override
  void initState() {
    super.initState();
    _model.addListener(_closeWhenRefused);
    afterBuild(_closeWhenRefused);
  }

  @override
  void dispose() {
    _model.removeListener(_closeWhenRefused);
    super.dispose();
  }

  void _closeWhenRefused() {
    if (_closed || !mounted) return;
    final check = _model.check;
    final failure = _model.failure;
    if (failure != null) {
      _model.state.report('Liquid did not read ${_model.named}: $failure');
    } else if (check != null && !check.fits && check.sheets.length == 1) {
      _model.state.inform(_tooLong(check.sheets.single));
    } else {
      return;
    }
    _closed = true;
    final route = ModalRoute.of(context);
    if (route == null) return;
    if (route.isCurrent) {
      Navigator.of(context).pop(false);
    } else {
      Navigator.of(context).removeRoute(route, false);
    }
  }

  Future<void> _import() async {
    await _model.finishTyping();
    if (mounted && !_closed && _model.ready) Navigator.of(context).pop(true);
  }

  Future<void> _chooseTable(int at) async {
    final state = _model.state;
    final choice = await chooseOne<BridgeTable>(
      context,
      dialogKey: const Key('import table picker'),
      searchKey: const Key('import table search'),
      search: 'Search Tables',
      none: 'No Tables yet',
      items: [
        for (final table in state.tables.value)
          if (table.template == null) table,
      ],
      withNew: _model.target != null,
      label: (table) => table == null ? 'New Table' : titled(table.name),
      icon: (table) => _tableIcon(context, table),
      rowKey: (table) => Key(table == null ? 'new table' : 'table ${table.id}'),
    );
    if (choice != null && mounted) _model.setInto(at, choice.item);
  }

  Widget _tableIcon(BuildContext context, BridgeTable? table) => PageIcon(
    table?.icon ?? '',
    fallback: LucideIcons.table,
    size: WsMetrics.iconSm,
    color: context.ws.textFaint,
  );

  String _targetOf(BridgeSheetCheck sheet) => sheet.into == null
      ? 'New Table “${titled(sheet.name)}”'
      : titled(sheet.table);

  Widget _intoPick(BridgeSheetCheck sheet, int at) => _Pick(
    key: Key('import into $at'),
    label: _targetOf(sheet),
    icon: LucideIcons.table,
    onPressed: () => unawaited(_chooseTable(at)),
  );

  Widget _sheetRow(BuildContext context, BridgeSheetCheck sheet, int at) {
    final ws = context.ws;
    final empty = sheet.total == 0;
    final told = empty
        ? 'No rows and columns found'
        : counted(sheet.skip ? sheet.total : sheet.rows, 'row');
    return InkWell(
      key: Key('import sheet $at'),
      borderRadius: .circular(WsMetrics.radius),
      onTap: empty ? null : () => _model.show(at),
      child: Container(
        padding: const .symmetric(
          horizontal: WsMetrics.space2,
          vertical: WsMetrics.space1,
        ),
        decoration: roundedBox(at == _model.at ? ws.subtle : null),
        child: Row(
          spacing: WsMetrics.space2,
          children: [
            Checkbox(
              value: !sheet.skip && !empty,
              onChanged: empty
                  ? null
                  : (on) => _model.setSkip(at, skip: !(on ?? false)),
            ),
            Expanded(
              flex: 3,
              child: Row(
                spacing: WsMetrics.space2,
                children: [
                  Flexible(
                    child: Text(
                      sheet.name,
                      maxLines: 1,
                      overflow: .ellipsis,
                      style: compactStyle(ws.text, WsMetrics.fwSemibold),
                    ),
                  ),
                  Flexible(
                    child: Text(
                      told,
                      maxLines: 1,
                      overflow: .ellipsis,
                      style: compactStyle(ws.textMuted),
                    ),
                  ),
                ],
              ),
            ),
            if (!empty && !sheet.skip)
              Expanded(
                flex: 2,
                child: Align(
                  alignment: .centerRight,
                  child: _intoPick(sheet, at),
                ),
              ),
          ],
        ),
      ),
    );
  }

  Widget _line(BuildContext context, String label, Widget control) => Wrap(
    alignment: .spaceBetween,
    crossAxisAlignment: .center,
    spacing: WsMetrics.space3,
    runSpacing: WsMetrics.space2,
    children: [
      Text(label, style: compactStyle(context.ws.textMuted)),
      control,
    ],
  );

  List<BridgeColumnCheck> _naming(BridgeSheetCheck sheet) => [
    for (final column in sheet.columns)
      if (column.to == .field && column.kind == .id) column,
    for (final column in sheet.columns)
      if (column.to == .field &&
          const {
            BridgeFieldKind.text,
            BridgeFieldKind.number,
            BridgeFieldKind.date,
          }.contains(column.kind))
        column,
  ];

  Widget _count(BuildContext context, int count, String what) => Expanded(
    child: Column(
      children: [
        Text(
          format.grouped(count),
          style: uiStyle(context.ws.text, WsMetrics.fwSemibold),
        ),
        Text(what, style: smallStyle(context.ws.textMuted)),
      ],
    ),
  );

  List<Widget> _existing(BuildContext context, BridgeSheetCheck sheet) {
    final ws = context.ws;
    final naming = _naming(sheet);
    final by = naming.where((it) => it.into == sheet.sameBy).firstOrNull;
    final muted = compactStyle(ws.textMuted);
    return [
      if (naming.isNotEmpty)
        _line(
          context,
          'Rows already there',
          Segments(
            options: const [(false, 'Update them'), (true, 'Add all as new')],
            selected: by == null,
            wrap: true,
            onSelect: (addAll) => _model.setSame(
              addAll: addAll,
              by: addAll ? null : naming.first.into,
            ),
          ),
        ),
      if (by != null)
        _line(
          context,
          'Same row if',
          MenuButton<String>(
            key: const Key('import same by'),
            fromChecked: true,
            onSelected: (field) => _model.setSame(addAll: false, by: field),
            entries: (choose) => [
              for (final column in naming)
                MenuRow(
                  icon: fieldKindIcon(column.kind),
                  label: '${titled(column.field)} is the same',
                  checked: column.into == sheet.sameBy,
                  onTap: () => choose(column.into!),
                ),
            ],
            child: _PickFace(
              label: '${titled(by.field)} is the same',
              icon: fieldKindIcon(by.kind),
            ),
          ),
        ),
      Row(
        children: [
          _count(context, sheet.added, 'new'),
          _count(context, sheet.changed, 'changed'),
          _count(context, sheet.same, 'the same'),
        ],
      ),
      if (sheet.changes.isNotEmpty)
        _Fold(
          key: const Key('import changes'),
          label: 'See the changes',
          open: _changesOpen,
          onToggle: () => setState(() => _changesOpen = !_changesOpen),
          child: _changes(context, sheet),
        ),
      for (final told in _oddRows(sheet, by)) Text(told, style: muted),
      _Fold(
        key: const Key('import columns'),
        label: _columnsTold(sheet),
        open: _columnsOpen,
        onToggle: () => setState(() => _columnsOpen = !_columnsOpen),
        child: _columns(context, sheet),
      ),
      if (!_columnsOpen)
        for (final (at, column) in sheet.columns.indexed)
          if (column.misfit != null || column.unsure)
            ImportColumn(
              key: ValueKey('${_model.at} $at'),
              model: _model,
              column: column,
              at: at,
            ),
    ];
  }

  String _columnsTold(BridgeSheetCheck sheet) {
    final named = sheet.columns.where((it) => it.to == .field).length;
    final made = sheet.columns.where((it) => it.to == .new_).length;
    return [
      if (named > 0)
        '${counted(named, 'column')} ${named == 1 ? 'goes into a field' : 'go into fields'} of the same name',
      if (made > 0)
        named > 0
            ? '${format.grouped(made)} ${made == 1 ? 'makes a new field' : 'make new fields'}'
            : '${counted(made, 'column')} ${made == 1 ? 'makes a new field' : 'make new fields'}',
      if (named + made == 0) 'No column is taken',
    ].join(', ');
  }

  List<String> _oddRows(BridgeSheetCheck sheet, BridgeColumnCheck? by) {
    if (by == null) return const [];
    final name = titled(by.field);
    String names(List<String> all) => [
      all.take(3).map((it) => '“$it”').join(', '),
      if (all.length > 3) 'and ${format.grouped(all.length - 3)} more',
    ].join(' ');
    final several = sheet.several;
    final clashes = sheet.clashes;
    return [
      if (sheet.twice case [final one])
        '“$one” stands more than once in the file. The lowest row counts.'
      else if (sheet.twice.isNotEmpty)
        '${names(sheet.twice)} stand more than once in the file. The lowest '
            'row counts.',
      if (several.isNotEmpty)
        '${names(several)} ${several.length == 1 ? 'names' : 'name'} more than '
            'one row of “${titled(sheet.table)}”. Those rows stay as they are.',
      if (clashes.isNotEmpty)
        '${names(clashes)} ${clashes.length == 1 ? 'has' : 'have'} other '
            'values in an earlier file. The ones in this file count.',
      if (sheet.unnamed > 0)
        '${counted(sheet.unnamed, 'row')} without $name '
            '${sheet.unnamed == 1 ? 'is' : 'are'} added as new.',
    ];
  }

  Widget _changes(BuildContext context, BridgeSheetCheck sheet) {
    final ws = context.ws;
    final faint = compactStyle(ws.textFaint);
    final more = sheet.changed - sheet.changes.length;
    return Column(
      crossAxisAlignment: .stretch,
      spacing: WsMetrics.space2,
      children: [
        ConstrainedBox(
          constraints: const BoxConstraints(maxHeight: 240),
          child: ListView.separated(
            shrinkWrap: true,
            itemCount: sheet.changes.length,
            separatorBuilder: (_, _) =>
                const SizedBox(height: WsMetrics.space2),
            itemBuilder: (context, at) {
              final change = sheet.changes[at];
              return Text.rich(
                TextSpan(
                  style: compactStyle(ws.text),
                  children: [
                    TextSpan(
                      text: '${titled(change.row)}  ',
                      style: const TextStyle(fontWeight: WsMetrics.fwSemibold),
                    ),
                    for (final (index, cell) in change.cells.indexed) ...[
                      TextSpan(
                        text:
                            '${index > 0 ? ' · ' : ''}${titled(cell.field)}: ',
                        style: TextStyle(color: ws.textMuted),
                      ),
                      if (cell.old.isNotEmpty)
                        TextSpan(
                          text: _shown(context, cell.kind, cell.old),
                          style: faint.copyWith(decoration: .lineThrough),
                        ),
                      TextSpan(
                        text:
                            '${cell.old.isEmpty ? '' : ' → '}'
                            '${_shown(context, cell.kind, cell.newValue)}',
                      ),
                    ],
                  ],
                ),
              );
            },
          ),
        ),
        if (more > 0)
          Text(
            'and ${format.grouped(more)} more',
            style: compactStyle(ws.textMuted),
          ),
      ],
    );
  }

  String _shown(BuildContext context, BridgeFieldKind kind, String text) =>
      switch (kind) {
        .date => switch (DateTime.tryParse(text)) {
          final day? => MaterialLocalizations.of(context).formatMediumDate(day),
          null => text,
        },
        .checkbox => text == 'true' ? 'yes' : 'no',
        _ => text,
      };

  Widget _columns(BuildContext context, BridgeSheetCheck sheet) => Column(
    crossAxisAlignment: .stretch,
    spacing: WsMetrics.space3,
    children: [
      EntrySwitch(
        name: 'First line holds the names',
        label: 'First line holds the names',
        on: sheet.named,
        onChanged: (named) => _model.setNamed(named: named),
      ),
      if (sheet.others.isNotEmpty)
        _line(
          context,
          'Read with ${_separatorName(sheet.separator)}',
          Wrap(
            children: [
              for (final other in sheet.others)
                GhostButton(
                  label: 'Read with ${_separatorName(other)}',
                  onPressed: () => _model.setSeparator(other),
                ),
            ],
          ),
        ),
      for (final (at, column) in sheet.columns.indexed)
        ImportColumn(
          key: ValueKey('${_model.at} $at'),
          model: _model,
          column: column,
          at: at,
        ),
    ],
  );

  List<Widget> _automations(BuildContext context, BridgeImportCheck check) {
    final ws = context.ws;
    final would = check.automations;
    return [
      for (final start in would)
        Text.rich(
          TextSpan(
            style: compactStyle(ws.textMuted),
            children: [
              TextSpan(
                text: '${titled(start.name)}  ',
                style: compactStyle(ws.text, WsMetrics.fwSemibold),
              ),
              TextSpan(
                text:
                    'would start for ${start.atMost ? 'up to ' : ''}'
                    '${counted(start.rows, 'row')}',
              ),
            ],
          ),
        ),
      if (would.isNotEmpty)
        Align(
          alignment: .centerLeft,
          child: Segments(
            options: would.length == 1
                ? const [(false, 'Do not start it'), (true, 'Start it')]
                : const [(false, 'Do not start them'), (true, 'Start them')],
            selected: _model.starts,
            onSelect: _model.setStarts,
          ),
        ),
    ];
  }

  String _footer(BridgeImportCheck check) {
    final made = check.sheets.where((it) => it.into == null && it.added > 0);
    final state = _model.state;
    final area = state.areas.value.byId(_model.target?.area ?? '');
    if (check.sheets.any((it) => it.into != null)) {
      return 'Rows that are missing in the file stay. Empty cells in the file '
          'change nothing.';
    }
    final into = made.length == 1 ? 'a new Table' : '${made.length} new Tables';
    return [
      '${counted(check.rows, 'row')} into $into'
          '${area == null ? '' : ' in “${titled(area.name)}”'}.',
      'Nothing is written yet.',
    ].join(' ');
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _model,
    builder: (context, _) {
      final ws = context.ws;
      final check = _model.check;
      final sheet = _model.sheet;
      final updates = check?.sheets.any((it) => it.into != null) ?? false;
      return ActionDialog(
        key: const Key('table import dialog'),
        title: 'Import ${_model.named}',
        width: 760,
        actions: [
          PrimaryButton(
            key: const Key('import tables'),
            label: updates ? 'Import ${counted(check!.rows, 'row')}' : 'Import',
            onPressed: _model.ready || _model.typing ? _import : null,
            disabledReason: _model.checking
                ? 'Still being checked'
                : 'Nothing would be added or changed',
          ),
        ],
        children: [
          if (check == null || sheet == null)
            const LoadingRow()
          else ...[
            if (_model.again)
              Text(
                'The Table changed meanwhile, so please look again.',
                style: compactStyle(ws.text),
              ),
            if (check.sheets.length > 1)
              Column(
                crossAxisAlignment: .stretch,
                children: [
                  for (final (at, shown) in check.sheets.indexed)
                    _sheetRow(context, shown, at),
                ],
              )
            else
              _line(context, 'Into', _intoPick(sheet, 0)),
            if (!check.fits)
              Text(
                'Liquid imports up to ${format.grouped(mostImportedRows)} rows '
                'and ${format.grouped(_mostImportedCells)} cells at once. '
                'Leave some files out.',
                style: compactStyle(ws.warning),
              )
            else if (sheet.columns.isNotEmpty) ...[
              if (check.sheets.length > 1)
                Text(
                  'Columns of ${sheet.name}',
                  style: compactStyle(ws.text, WsMetrics.fwSemibold),
                ),
              if (sheet.into == null)
                _columns(context, sheet)
              else
                ..._existing(context, sheet),
            ],
            ..._automations(context, check),
            if (check.fits)
              Text(_footer(check), style: compactStyle(ws.textMuted)),
          ],
        ],
      );
    },
  );
}

String _separatorName(String? separator) => switch (separator) {
  ';' => 'semicolons',
  ',' => 'commas',
  '\t' => 'tabs',
  '|' => 'vertical bars',
  _ => 'no separator',
};

class const _Fold({
  super.key,
  required final String label,
  required final bool open,
  required final VoidCallback onToggle,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final muted = context.ws.textMuted;
    return Column(
      crossAxisAlignment: .stretch,
      spacing: WsMetrics.space2,
      children: [
        Semantics(
          button: true,
          expanded: open,
          child: InkWell(
            borderRadius: .circular(WsMetrics.radius),
            onTap: onToggle,
            child: Row(
              spacing: WsMetrics.space1,
              children: [
                Icon(
                  open ? LucideIcons.chevronDown : LucideIcons.chevronRight,
                  size: WsMetrics.iconSm,
                  color: muted,
                ),
                Flexible(child: Text(label, style: compactStyle(muted))),
              ],
            ),
          ),
        ),
        if (open) child,
      ],
    );
  }
}

class const _PickFace({required final String label, final IconData? icon})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      height: 28,
      padding: const .symmetric(horizontal: WsMetrics.space2),
      decoration: roundedBox(null, border: ws.border),
      child: Row(
        mainAxisSize: .min,
        spacing: WsMetrics.space2,
        children: [
          if (icon case final icon?)
            Icon(icon, size: WsMetrics.iconSm, color: ws.textFaint),
          Flexible(
            child: Text(
              label,
              maxLines: 1,
              overflow: .ellipsis,
              style: compactStyle(ws.text),
            ),
          ),
          Icon(LucideIcons.chevronDown, size: 12, color: ws.textFaint),
        ],
      ),
    );
  }
}

class const _Pick({
  super.key,
  required final String label,
  required final IconData icon,
  required final VoidCallback onPressed,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => InkWell(
    borderRadius: .circular(WsMetrics.radius),
    onTap: onPressed,
    child: _PickFace(label: label, icon: icon),
  );
}
