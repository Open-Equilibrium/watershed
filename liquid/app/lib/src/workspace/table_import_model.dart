import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';

import '../format.dart';
import '../rust/api/cells.dart';
import '../rust/api/database.dart';
import '../rust/api/table_files.dart';
import '../rust/api/workspace.dart';
import 'field_panel.dart' show ShownKind;
import 'lookup.dart';
import 'workspace_state.dart';

typedef ImportTarget = ({String? area, String? parent, String? page});

class TableImportModel({
  required final WorkspaceState state,
  required final List<String> paths,
  required final BridgeRegion region,
  final ImportTarget? target,
  final BridgeTable? into,
}) extends ChangeNotifier {
  BridgeTableImport? _files;
  BridgeImportCheck? _check;
  String? _failure;
  var _sheets = <BridgeSheetChoices>[];
  final _fields = <String, List<BridgeField>>{};
  var _starts = false;
  var _asked = 0;
  var _checking = true;
  var _again = false;
  var _at = 0;
  Timer? _typing;
  var _typed = false;
  Future<void> _reading = Future.value();
  var _canceled = false;
  var _disposed = false;

  BridgeImportCheck? get check => _check;
  String? get failure => _failure;
  bool get checking => _checking;
  bool get again => _again;
  bool get starts => _starts;
  int get at => _at;
  bool get canceled => _canceled;
  BridgeSheetCheck? get sheet => _check?.sheets.elementAtOrNull(_at);
  BridgeSheetChoices get sheetChoices => _sheets[_at];

  String get named => switch (paths) {
    [final path] => '“${path.split(Platform.pathSeparator).last}”',
    _ => '${paths.length} files',
  };

  bool get typing => _typed && _failure == null;

  bool get ready => !_checking && _failure == null && _writes > 0;

  int get _writes => _check?.rows ?? 0;

  Future<void> load() async {
    try {
      final files = await readTableFiles(paths: paths);
      _files = files;
      _sheets = [for (final _ in paths) BridgeSheetChoices(into: into?.id)];
      if (into case final table?) await _readFields(table.id);
    } on Object catch (error) {
      return _failed(error);
    }
    await _read();
  }

  Future<void> _readFields(String table) async {
    final answer = await state.read(query(.database, block: table));
    _fields[table] = answer.database?.fields ?? const [];
    _tell();
  }

  List<BridgeField> fieldsOf(int at) => _fields[_sheets[at].into] ?? const [];

  void _failed(Object error) {
    _failure = '$error';
    _checking = false;
    _tell();
  }

  void _tell() {
    if (!_disposed) notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    _typing?.cancel();
    super.dispose();
  }

  BridgeImportPlace? get _place => switch (target) {
    final target? => BridgeImportPlace(
      area: target.area,
      parent: target.parent,
      page: target.page,
    ),
    null => null,
  };

  BridgeImportChoices get _choices =>
      BridgeImportChoices(sheets: _sheets, starts: _starts);

  Future<void> _read() => _reading = _checkNow();

  Future<void> _checkNow() async {
    final files = _files;
    if (files == null) return;
    final asked = ++_asked;
    _typing?.cancel();
    _typing = null;
    _checking = true;
    _tell();
    try {
      final check = await state.workspace.checkImport(
        files: files,
        place: _place,
        choices: _choices,
        region: region,
      );
      if (asked != _asked) return;
      _check = check;
      _failure = null;
      _checking = false;
      _typed = false;
      _tell();
    } on Object catch (error) {
      if (asked == _asked) _failed(error);
    }
  }

  void show(int at) {
    _at = at;
    _tell();
  }

  void setStarts(bool starts) {
    _starts = starts;
    _tell();
  }

  void _setSheet(int at, BridgeSheetChoices choices) {
    _sheets = [..._sheets]..[at] = choices;
    unawaited(_read());
  }

  void setSkip(int at, {required bool skip}) {
    _at = at;
    _setSheet(at, _sheets[at].having(skip: skip));
  }

  void setInto(int at, BridgeTable? table) {
    if (table != null) unawaited(_readFields(table.id).catchError(_failed));
    _at = at;
    final kept = _sheets[at];
    _setSheet(
      at,
      BridgeSheetChoices(
        separator: kept.separator,
        named: kept.named,
        into: table?.id,
      ),
    );
  }

  void setNamed({required bool named}) =>
      _setSheet(_at, sheetChoices.having(named: named));

  void setSeparator(String separator) => _setSheet(
    _at,
    BridgeSheetChoices(separator: separator, into: sheetChoices.into),
  );

  void setSame({required bool addAll, String? by}) => _setSheet(
    _at,
    BridgeSheetChoices(
      separator: sheetChoices.separator,
      named: sheetChoices.named,
      into: sheetChoices.into,
      columns: sheetChoices.columns,
      addAll: addAll,
      sameBy: by,
    ),
  );

  BridgeColumnChoice columnChoice(int column) =>
      sheetChoices.columns.elementAtOrNull(column) ??
      const BridgeColumnChoice();

  List<BridgeColumnChoice> _withColumn(int column, BridgeColumnChoice choice) {
    final count = sheet?.columns.length ?? 0;
    BridgeColumnChoice kept(int at) {
      final kept = columnChoice(at);
      final taken = choice.to == .field && kept.to == .field;
      return taken && kept.field == choice.field ? kept.going(.leaveOut) : kept;
    }

    return [
      for (var at = 0; at < count; at++) at == column ? choice : kept(at),
    ];
  }

  void setColumn(int column, BridgeColumnChoice choice) {
    final into = sheet?.columns.elementAtOrNull(column)?.into;
    final moved = into != null && choice.to != null && choice.field != into;
    final columns = _withColumn(column, choice);
    final kept = sheetChoices;
    final lost = moved && kept.sameBy == into;
    _setSheet(
      _at,
      lost && !columns.any((it) => it.field == into)
          ? BridgeSheetChoices(
              separator: kept.separator,
              named: kept.named,
              into: kept.into,
              columns: columns,
            )
          : kept.having(columns: columns),
    );
  }

  void typeName(int column, String name) {
    final typed = name.trim();
    final choice = columnChoice(column).called(typed.isEmpty ? null : typed);
    _sheets = [..._sheets]
      ..[_at] = sheetChoices.having(columns: _withColumn(column, choice));
    _asked++;
    _checking = true;
    _typed = true;
    _typing?.cancel();
    _typing = Timer(
      const Duration(milliseconds: 300),
      () => unawaited(_read()),
    );
    _tell();
  }

  Future<void> finishTyping() async {
    if (!_typed) return;
    await (_typing == null ? _reading : _read());
  }

  Future<bool> run() async {
    final files = _files;
    final checked = _check;
    if (files == null || checked == null) return true;
    final (choices, place) = (_choices, _place);
    final done = await state.inTurn(
      'Importing $named',
      (write) => write(
        (workspace) => workspace.importTables(
          files: files,
          place: place,
          choices: choices,
          region: region,
          checked: checked.digest,
        ),
        (done) => done.applied,
      ),
      told: () => switch (files.progress()) {
        BridgeImportProgress(:final done, :final total) when total > 0 =>
          'Importing $named: ${grouped(done)} of ${counted(total, 'row')}',
        _ => 'Importing $named',
      },
      cancel: () {
        _canceled = true;
        files.cancel();
      },
    );
    if (done.changed case final changed?) {
      _check = changed;
      _again = true;
      _tell();
      return false;
    }
    _applied = done;
    return true;
  }

  BridgeImportedTables? _applied;
  BridgeImportedTables? get imported => _applied;

  String get told {
    final tables = _applied?.tables ?? const [];
    final added = tables.fold(0, (sum, table) => sum + table.added);
    final changed = tables.fold(0, (sum, table) => sum + table.changed);
    if (into != null || _sheets.any((sheet) => sheet.into != null)) {
      return [
        'Imported $named: ${counted(added, 'row')} added',
        if (changed > 0) '${grouped(changed)} changed',
      ].join(', ');
    }
    final names = [for (final table in tables) titled(table.name)];
    final where = switch (names) {
      [final one] => '“$one”',
      [...final most, final last] when names.length < 4 =>
        '${most.map((name) => '“$name”').join(', ')} and “$last”',
      _ => '${names.length} Tables',
    };
    return 'Imported ${counted(added, 'row')} into $where';
  }
}

extension on BridgeSheetChoices {
  BridgeSheetChoices having({
    bool? skip,
    bool? named,
    List<BridgeColumnChoice>? columns,
  }) => BridgeSheetChoices(
    skip: skip ?? this.skip,
    separator: separator,
    named: named ?? this.named,
    into: into,
    addAll: addAll,
    sameBy: sameBy,
    columns: columns ?? this.columns,
  );
}

extension ShownColumn on BridgeColumnCheck {
  ShownKind get shown => .of(kind, address);
}

extension ColumnChoices on BridgeColumnChoice {
  BridgeColumnChoice as(
    ShownKind shown, {
    bool several = false,
    String? table,
  }) => BridgeColumnChoice(
    to: to,
    field: field,
    name: name,
    kind: shown.kind,
    address: shown.address,
    several: several,
    table: table,
  );

  BridgeColumnChoice going(BridgeColumnTo? to, {String? field}) =>
      BridgeColumnChoice(to: to, field: field, name: name);

  BridgeColumnChoice called(String? name) => BridgeColumnChoice(
    to: to,
    field: field,
    name: name,
    kind: kind,
    address: address,
    several: several,
    table: table,
    turned: turned,
    misfits: misfits,
  );

  BridgeColumnChoice reading({bool? turned, BridgeImportMisfit? misfits}) =>
      BridgeColumnChoice(
        to: to,
        field: field,
        name: name,
        kind: kind,
        address: address,
        several: several,
        table: table,
        turned: turned ?? this.turned,
        misfits: misfits ?? this.misfits,
      );
}
