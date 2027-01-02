import 'package:intl/intl.dart';

import '../rust/api/cells.dart';
import '../rust/api/database.dart';
import '../rust/api/joined.dart';
import '../rust/api/workspace.dart';
import '../rust/third_party/liquid_core.dart';
import '../text.dart';
import 'ai_value.dart' show markOn;
import 'cell_values.dart';
import 'field_panel.dart' show ShownField, ShownKind;
import 'field_rules.dart';
import 'lookup.dart';
import 'page_views.dart';
import 'pending_values.dart' show PendingValue, UnsentText;
import 'region.dart';
import 'workspace_state.dart';

typedef Regrouping = ({BridgeField field, BridgeCell value, BridgeCell? from});

typedef RowGroup = ({BridgeCell group, BridgeCell? sub});

class const TableWriter(
  final PageViews views,
  final String block, {
  final List<BridgeField> fields = const [],
}) {
  String? get onPage => views.page.isEmpty ? null : views.page;

  BridgeMutation change(
    BridgeMutationKind kind, {
    List<String>? named,
    String? row,
    String? field,
    BridgeCell? cell,
    BridgeCell? from,
    String? text,
    String? after,
    bool last = false,
    int color = 0,
    FieldKind? fieldKind,
    BridgeNumberFormat? format,
    String? option,
    String? link,
    String? prefix,
    bool on = false,
    List<BridgeFieldCell> cells = const [],
    BridgeRegroup? sub,
    int at = 0,
    int version = 0,
  }) => mutation(
    kind,
    page: views.page,
    version: version,
    named: named,
    block: block,
    at: at,
    row: row,
    field: field,
    cell: cell,
    from: from,
    text: text,
    after: after,
    last: last,
    color: color,
    fieldKind: fieldKind,
    format: format,
    option: option,
    link: link,
    prefix: prefix,
    on: on,
    cells: cells,
    sub: sub,
  );

  Future<BridgeApplied> write(BridgeMutation change, {bool inTurn = false}) =>
      views.write(change, const [], inTurn: inTurn);

  Future<BridgeApplied> ask(BridgeMutation change, {bool inTurn = false}) =>
      views.write(change, const [], inTurn: inTurn, shouldReport: unreported);

  Future<void> _pending(
    String row,
    String field,
    BridgeCell? cell,
    Future<BridgeApplied?> Function(int version) write, {
    bool inTurn = false,
    int? from,
    String? typed,
  }) => views.state.pendingValues.add(
    (table: block, row: row),
    field,
    PendingValue(
      cell,
      write,
      from,
      typed,
      from == null ? null : fields.byId(field),
    ),
    inTurn: inTurn,
  );

  Future<BridgeApplied?> setCell(
    String row,
    String field,
    BridgeCell cell, {
    required int from,
    String? typed,
    bool inTurn = false,
  }) async {
    BridgeApplied? applied;
    await _pending(
      row,
      field,
      cell.kind == .empty ? null : cell,
      (expected) async => applied = await ask(
        change(.setCell, row: row, field: field, cell: cell, version: expected),
        inTurn: true,
      ),
      from: from,
      typed: typed,
      inTurn: inTurn,
    );
    return applied;
  }

  Future<void> changeCell(
    String row,
    String field,
    BridgeCell? shown, {
    BridgeCell add = emptyValue,
    BridgeCell remove = emptyValue,
    int equalBefore = 0,
  }) => _pending(
    row,
    field,
    shown,
    (_) => write(
      change(
        .changeValues,
        row: row,
        field: field,
        cell: add,
        from: remove,
        at: equalBefore,
      ),
      inTurn: true,
    ),
  );

  Future<void> open(BridgeRow row, {bool aside = false, bool write = false}) {
    if (!aside) views.state.leftFor(views.page, block, rowKey(row));
    return views.state.openRow(
      row.table ?? block,
      row.id,
      aside: aside,
      write: write,
    );
  }

  List<BridgeFieldCell> rowCells(
    Map<String, BridgeCell> cells,
    List<BridgeFilter> filters,
  ) {
    final here = views.state.rowPages[views.page]?.row;
    final values = {
      ...cells,
      if (here != null)
        for (final filter in filters)
          if (filter.matches == .thisRow)
            filter.field: linksValue([BridgeLinkedRow(id: here, name: '')]),
    };
    return [
      for (final entry in values.entries)
        if (fields.byId(entry.key)?.kind.rules.entry case final kind?
            when kind != .shown)
          BridgeFieldCell(field: entry.key, value: entry.value),
    ];
  }

  Future<String> addRow(
    BridgeMutation add, {
    Map<String, BridgeCell> cells = const {},
    List<BridgeFilter> filters = const [],
  }) => views.state.turn(() => _insert(add, cells, filters));

  Future<String> _insert(
    BridgeMutation add,
    Map<String, BridgeCell> cells,
    List<BridgeFilter> filters,
  ) async {
    final applied = await write(
      mutation(
        add.kind,
        page: add.page,
        block: add.block,
        view: add.view,
        after: add.after,
        afterTable: add.afterTable,
        last: add.last,
        cells: rowCells({
          for (final cell in add.cells) cell.field: cell.value,
          ...cells,
        }, filters),
      ),
      inTurn: true,
    );
    return applied.row!;
  }
}

BridgeRegroup? regrouped(Regrouping? change) => change == null
    ? null
    : BridgeRegroup(
        field: change.field.id,
        value: change.value,
        from: change.from,
      );

class TableData(
  super.views,
  super.block, {
  required final BridgeDatabase database,
  required final NumberFormat numbers,
  required final String days,
}) extends TableWriter {
  this : super(fields: database.fields);
  late final dayFormat = shownDays(days);
  late final options = {
    for (final field in database.fields)
      for (final option in field.options) option.id: option,
  };

  String? get view => null;

  List<BridgeField> get cardable => database.fields;

  String nameOf(String? table) => titled(database.name);
  TableData table(String id) => this;

  Future<String> addTo(
    String table,
    Map<String, BridgeCell> cells,
    List<BridgeFilter> filters, {
    BridgeRow? after,
    bool last = false,
  }) => addRow(
    change(.addRow, last: last, after: after?.id),
    cells: cells,
    filters: filters,
  );

  Future<String> saveEntry(UnsentText entry, Map<String, BridgeCell> cells) =>
      views.state.turn(() async {
        final field = entry.place.field!;
        final from = entry.revision;
        final table = await read(query(.database, block: block));
        final current = table.database?.fields.byId(field);
        if (current == null) throw 'The field is gone.';
        final text = entry.text;
        final named = entryFor(block, text, current);
        if (named == null) throw entryRefusal(block, current);
        if (from == null) {
          return _insert(change(.addRow, last: true), {
            ...cells,
            ...named,
          }, const []);
        }
        final row =
            await entry.target!.id ??
            (throw 'The preceding row was not saved.');
        final detect =
            current.found && current.shown == .text && await _empty(field);
        await saveTyped(
          row,
          current,
          text,
          from,
          value: named[field],
          detect: detect,
          inTurn: true,
        );
        return row;
      });

  Future<bool> _empty(String field) async {
    final filled = BridgeFilter(field: field, matches: .notEmpty);
    final rows = await read(
      query(.rows, block: block, limit: 0, filters: [filled]),
    );
    return rows.count == 0;
  }

  Map<String, BridgeCell>? entryFor(
    String table,
    String title, [
    BridgeField? column,
  ]) {
    final field = column ?? _titleOf(table);
    final cell = switch (field?.kind) {
      .text || .number || .date => typedValue(field!, title, numbers, days),
      .select => switch (field!.options
          .where((option) => option.name.toLowerCase() == title.toLowerCase())
          .firstOrNull) {
        final option? => textValue(.select, option.id),
        null => null,
      },
      _ => null,
    };
    return cell == null ? null : {field!.id: cell};
  }

  String entryRefusal(String table, [BridgeField? column]) {
    final field = column ?? _titleOf(table);
    final takes = switch (field?.kind) {
      .number => 'a number',
      .date => 'a date',
      .select => 'one of its values',
      _ => 'no text',
    };
    return '“${titled(field?.name)}” in ${nameOf(table)} takes $takes';
  }

  BridgeField? _titleOf(String table) =>
      this.table(table).database.fields.title;

  TableData of(BridgeRow row) => this;

  BridgeField? fieldIn(BridgeRow row, BridgeField column) => column;

  BridgeCell? valueIn(BridgeRow row, BridgeField column) =>
      switch (fieldIn(row, column)) {
        final field? => cellOf(row, field.id),
        null => null,
      };

  BridgeCell onDay(BridgeRow row, BridgeField field, String day) {
    final held = valueIn(row, field)?.text ?? '';
    return textValue(.date, held.length > 10 ? day + held.substring(10) : day);
  }

  Regrouping intoGroup(
    BridgeRow row,
    BridgeField field,
    BridgeCell from,
    BridgeCell value,
  ) => (
    field: field,
    value: value.kind == .date ? onDay(row, field, value.text!) : value,
    from: field.several ? from : null,
  );

  BridgeCell? groupIn(BridgeRow row, BridgeField column) =>
      valueIn(row, column);

  String? refusal(
    BridgeRow row,
    BridgeField column,
    BridgeCell group, {
    BridgeCell? from,
  }) => stays(row, column, group, from);

  String? stays(
    BridgeRow row,
    BridgeField column,
    BridgeCell group,
    BridgeCell? from,
  ) {
    if (group.kind != .empty || !(fieldIn(row, column)?.several ?? false)) {
      return null;
    }
    final held = groupIn(row, column);
    final gone = heldValues(from);
    final left = heldValues(held).where((id) => !gone.contains(id)).firstOrNull;
    return left == null
        ? null
        : 'It also has “${titled(heldName(column, held, left))}”';
  }

  String? refusalOf(BridgeRow row, List<Regrouping> changes) => changes
      .map(
        (change) => refusal(row, change.field, change.value, from: change.from),
      )
      .nonNulls
      .firstOrNull;

  List<Regrouping>? ownChanges(BridgeRow row, List<Regrouping> changes) =>
      changes;

  Future<BridgeApplied?> regroup(
    BridgeRow row,
    List<Regrouping> changes,
  ) async {
    final own = ownChanges(row, changes);
    if (own == null || own.isEmpty) return null;
    final table = of(row);
    if (own case [final only] when !only.field.several) {
      return table.replace(row, only.field.id, only.value);
    }
    final several = own.where((change) => change.field.several).toList();
    return table.write(
      table.change(
        .changeValues,
        row: row.id,
        cells: [
          for (final change in own)
            if (!change.field.several)
              BridgeFieldCell(field: change.field.id, value: change.value),
        ],
        field: several.firstOrNull?.field.id,
        cell: several.firstOrNull?.value,
        from: several.firstOrNull?.from,
        sub: regrouped(several.elementAtOrNull(1)),
      ),
    );
  }

  Future<void> regroupUnseen(
    BridgeRow row,
    List<Regrouping> changes,
    String onto,
  ) async {
    final moved = await regroup(row, changes);
    if (moved != null) {
      views.state.inform('Moved to $onto', undo: views.state.undoFor(moved));
    }
  }

  Future<void> move(
    BridgeRow row, {
    required Future<BridgeRow?>? after,
    List<Regrouping> changes = const [],
  }) async {
    final own = ownChanges(row, changes);
    if (own == null) return;
    await views.state.turn(
      () async => write(moving(row, await after, own), inTurn: true),
    );
  }

  BridgeMutation moving(
    BridgeRow row,
    BridgeRow? after,
    List<Regrouping> changes,
  ) => change(
    .moveRow,
    row: row.id,
    after: after?.id,
    field: changes.firstOrNull?.field.id,
    cell: changes.firstOrNull?.value,
    from: changes.firstOrNull?.from,
    sub: regrouped(changes.elementAtOrNull(1)),
  );

  Map<String, BridgeOption> optionsIn(BridgeRow row, BridgeField column) =>
      of(row).options;

  String shownDay(BridgeCell? cell) =>
      dateText(cell?.text ?? '', dayFormat, editing: true);

  String? enterDay(
    BridgeRow row,
    BridgeField field,
    EntryText entry, {
    required int from,
    bool confirm = false,
    required void Function(String typed) onFound,
  }) {
    final typed = entry.text.trim();
    final held = shown(row, field.id);
    final empty = typed.isEmpty && held == null;
    if (!entry.edited &&
        !(confirm && typed.isNotEmpty) &&
        !(empty && markOn(row, field.id) != null)) {
      return null;
    }
    final day = typedValue(field, typed, numbers, days, held: held?.text);
    if (day == null && !field.found) return misfit(.date, typed);
    entry.edited = false;
    day == null
        ? onFound(typed)
        : setCell(row.id, field.id, day, from: from, typed: typed).ignore();
    return null;
  }

  Future<BridgeAnswer> read(BridgeQuery query) => views.state.read(query);

  BridgeCell? shown(BridgeRow row, String field) =>
      views.state.pendingValues.shown(block, row, field);

  Future<BridgeApplied?> replace(BridgeRow row, String id, BridgeCell cell) =>
      setCell(row.id, id, cell, from: views.state.pendingValues.version(row));

  void choose(
    BridgeRow row,
    BridgeField field,
    String option, {
    required bool on,
  }) {
    final held = {...heldValues(shown(row, field.id)), option};
    if (!on) held.remove(option);
    final known = [
      for (final kept in field.options)
        if (held.remove(kept.id)) kept.id,
    ];
    changeCell(
      row.id,
      field.id,
      known.isEmpty && held.isEmpty ? null : optionsValue([...known, ...held]),
      add: on ? optionsValue([option]) : emptyValue,
      remove: on ? emptyValue : optionsValue([option]),
    ).ignore();
  }

  void chooseNew(
    BridgeRow row,
    BridgeField field,
    String name, [
    int? version,
  ]) {
    String? option;
    final add = change(
      .addOption,
      field: field.id,
      text: name,
      color: nextColor(field),
    );
    _pending(
      row.id,
      field.id,
      shown(row, field.id),
      (from) async {
        final chosen = option ??= (await write(add, inTurn: true)).option!;
        return write(
          change(
            field.several ? .changeValues : .setCell,
            row: row.id,
            field: field.id,
            cell: field.several
                ? optionsValue([chosen])
                : textValue(.select, chosen),
            from: field.several ? emptyValue : null,
            version: from,
          ),
          inTurn: true,
        );
      },
      from: field.several ? null : version!,
      typed: name,
    ).ignore();
  }

  void link(
    BridgeRow row,
    BridgeField field,
    BridgeLinkedRow link, {
    required int version,
    required bool on,
  }) {
    final now = shown(row, field.id);
    _pending(
      row.id,
      field.id,
      linksValue([
        if (field.several || !on)
          for (final held in now?.links ?? const <BridgeLinkedRow>[])
            if (on || held.id != link.id) held,
        if (on && !(field.several && heldValues(now).contains(link.id))) link,
      ]),
      (from) => write(
        change(
          .linkRow,
          row: row.id,
          field: field.id,
          link: link.id,
          on: on,
          version: from,
        ),
        inTurn: true,
      ),
      from: field.several ? null : version,
      typed: link.name,
    ).ignore();
  }

  Future<BridgeApplied> convert(
    String field,
    ShownKind to, {
    bool several = false,
  }) => views.state.direct(
    (workspace) => workspace.convertField(
      table: block,
      field: field,
      kind: to.kind,
      several: several,
      address: to.address,
      region: regionOf(numbers, days),
    ),
    (applied) => applied,
  );

  Future<BridgeConversion> conversion(
    String field,
    FieldKind kind, {
    bool several = false,
  }) => views.state.workspace.conversion(
    table: block,
    field: field,
    kind: kind,
    several: several,
    region: regionOf(numbers, days),
  );

  Future<BridgeTyped?> saveTyped(
    String row,
    BridgeField field,
    String text,
    int from, {
    BridgeCell? value,
    bool? detect,
    bool inTurn = false,
  }) async {
    if (!(detect ?? field.found)) {
      value ??= text.isEmpty ? emptyValue : textValue(.text, text);
      await setCell(
        row,
        field.id,
        value,
        from: from,
        typed: text,
        inTurn: inTurn,
      );
      return null;
    }
    BridgeTyped? typed;
    await _pending(
      row,
      field.id,
      text.isEmpty ? null : textValue(.text, text),
      (expected) async => (typed = await views.state.direct<BridgeTyped>(
        (workspace) => workspace.typeFound(
          typed: BridgeTypedCell(
            version: expected,
            table: block,
            row: row,
            field: field.id,
            text: text,
          ),
          region: regionOf(numbers, days),
        ),
        (typed) => typed.applied,
        inTurn: true,
      )).applied,
      from: from,
      typed: text,
      inTurn: inTurn,
    );
    return typed;
  }
}

String rowKey(BridgeRow row) =>
    row.table == null ? row.id : '${row.table}/${row.id}';

BridgeCell? cellOf(BridgeRow row, String field) {
  if (row.cells.where((cell) => cell.field == field).firstOrNull
      case final held?) {
    return held.value;
  }
  final computed = row.computed
      .where((value) => value.field == field)
      .firstOrNull;
  return switch (computed?.kind) {
    null || .blank => null,
    .number => numberValue(computed!.number),
    _ => textValue(.text, computed!.value),
  };
}

String? shownIdOf(BridgeRow row) =>
    row.cells.where((cell) => cell.value.kind == .id).firstOrNull?.value.text;

String rowTitle(BridgeRow row, BridgeDatabase database) {
  final first = database.fields.title;
  final text = first == null ? null : cellOf(row, first.id)?.text;
  return titled(text);
}
