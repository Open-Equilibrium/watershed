import 'package:intl/intl.dart';

import '../rust/api/cells.dart';
import '../rust/api/database.dart';
import '../rust/api/joined.dart';
import '../rust/api/workspace.dart';
import '../rust/third_party/liquid_core.dart';
import 'cell_values.dart';
import 'field_panel.dart' show ShownKind;
import 'lookup.dart';
import 'page_views.dart';
import 'pending_setup.dart';
import 'region.dart';
import 'workspace_state.dart';

typedef Regrouping = ({BridgeField field, BridgeCell value, BridgeCell? from});

typedef RowGroup = ({BridgeCell group, BridgeCell? sub});

class const TableWriter(final PageViews views, final String block) {
  String? get onPage => views.page.isEmpty ? null : views.page;

  BridgeMutation change(
    BridgeMutationKind kind, {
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
  }) => mutation(
    kind,
    page: views.page,
    block: block,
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

  Future<BridgeApplied> write(BridgeMutation change) =>
      views.write(change, const []);

  Future<BridgeApplied> ask(BridgeMutation change) =>
      views.write(change, const [], shouldReport: unreported);

  Future<BridgeApplied> setCell(String row, String field, BridgeCell cell) =>
      write(change(.setCell, row: row, field: field, cell: cell));

  Future<String> addOption(BridgeField field, String name) async {
    final added = await write(
      change(.addOption, field: field.id, text: name, color: nextColor(field)),
    );
    return added.option!;
  }

  Future<void> changeValues(
    String row,
    String field, {
    List<String> add = const [],
    List<String> remove = const [],
  }) => write(
    change(
      .changeValues,
      row: row,
      field: field,
      cell: optionsValue(add),
      from: optionsValue(remove),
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

  Future<void> linkHere(String row, List<BridgeFilter> filters) async {
    final here = views.state.rowPages[views.page]?.row;
    if (here == null) return;
    for (final filter in filters) {
      if (filter.matches != .thisRow) continue;
      await write(
        change(.linkRow, row: row, field: filter.field, link: here, on: true),
      );
    }
  }

  Future<String?> addRow(Map<String, BridgeCell> cells) async {
    final added = await write(change(.addRow, last: true));
    for (final MapEntry(key: field, value: cell) in cells.entries) {
      await setCell(added.row!, field, cell);
    }
    return added.row;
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
  late final dayFormat = shownDays(days);
  late final options = {
    for (final field in database.fields)
      for (final option in field.options) option.id: option,
  };

  String? get view => null;

  List<BridgeField> get cardable => database.fields;

  TableData of(BridgeRow row) => this;

  BridgeField? fieldIn(BridgeRow row, BridgeField column) => column;

  BridgeCell? valueIn(BridgeRow row, BridgeField column) =>
      switch (fieldIn(row, column)) {
        final field? => cellOf(row, field.id),
        null => null,
      };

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
      return table.setCell(row.id, only.field.id, only.value);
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
    required BridgeRow? after,
    List<Regrouping> changes = const [],
  }) async {
    final own = ownChanges(row, changes);
    if (own != null) await write(moving(row, after, own));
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

  Future<BridgeAnswer> read(BridgeQuery query) => views.state.read(query);

  PendingSetup<BridgeCell?> cell(BridgeRow row, String field) => PendingSetup(
    views.state,
    'cell/$block/${row.id}/$field',
    cellOf(row, field),
    row,
  );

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

  Future<BridgeTyped> typeFound(String row, String field, String text) =>
      views.state.direct(
        (workspace) => workspace.typeFound(
          typed: BridgeTypedCell(
            table: block,
            row: row,
            field: field,
            text: text,
          ),
          region: regionOf(numbers, days),
        ),
        (typed) => typed.applied,
      );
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
