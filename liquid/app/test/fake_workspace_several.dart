part of 'fake_workspace.dart';

extension _FakeSeveral on FakeWorkspace {
  BridgeField _fieldNow(String? table, String? field) =>
      databases[table]!.fields.firstWhere((known) => known.id == field);

  BridgeCell? _heldAt(BridgeRow row, String? field) =>
      row.cells.where((cell) => cell.field == field).firstOrNull?.value;

  void _changeAt(
    String table,
    String row,
    String field,
    BridgeCell? add,
    BridgeCell? remove,
  ) {
    final shown = rows[table]!;
    final at = shown.indexWhere((known) => known.id == row);
    if (at < 0) throw 'not found';
    final of = _fieldNow(table, field);
    final held = {...heldValues(_heldAt(shown[at], field))}
      ..removeAll(heldValues(remove));
    held.addAll(heldValues(add));
    shown[at] = _withCell(
      shown[at],
      field,
      optionsCell([
        for (final option in of.options)
          if (held.contains(option.id)) option.id,
      ]),
    );
  }

  void _regroup(BridgeMutation mutation) {
    final table = mutation.block!;
    final field = _fieldNow(table, mutation.field);
    if (!field.several) {
      final shown = rows[table]!;
      final at = shown.indexWhere((row) => row.id == mutation.row);
      shown[at] = _withCell(shown[at], field.id, mutation.cell!);
      return;
    }
    final row = rows[table]!.firstWhere((row) => row.id == mutation.row);
    final left = heldValues(_heldAt(row, field.id))
        .where((value) => !heldValues(mutation.from).contains(value));
    if (heldValues(mutation.cell).isEmpty && left.isNotEmpty) {
      throw 'the row has another value';
    }
    _changeAt(table, row.id, field.id, mutation.cell, mutation.from);
  }

  void _setSeveral(BridgeMutation mutation) {
    final table = mutation.block!;
    final field = _fieldNow(table, mutation.field);
    final several = mutation.on_;
    String? rest;
    if (mutation.text case final name?) {
      rest = _id();
      _setFields(table, [
        ...databases[table]!.fields,
        BridgeField(
          id: rest,
          name: name,
          kind: BridgeFieldKind.text,
          options: const [],
          formula: '',
        ),
      ]);
    }
    final shown = rows[table]!;
    for (var at = 0; at < shown.length; at++) {
      final held = heldValues(_heldAt(shown[at], field.id));
      if (held.isEmpty) continue;
      if (rest != null && held.length > 1) {
        shown[at] = _withCell(
          shown[at],
          rest,
          _cell(
            BridgeCellKind.text,
            text: [
              for (final id in held.skip(1))
                field.options.firstWhere((option) => option.id == id).name,
            ].join(', '),
          ),
        );
      }
      if (field.kind != BridgeFieldKind.select) continue;
      shown[at] = _withCell(
        shown[at],
        field.id,
        several ? optionsCell(held) : selectCell(held.first),
      );
    }
    _setFields(table, [
      for (final known in databases[table]!.fields)
        known.id == field.id ? changedField(known, several: several) : known,
    ]);
  }

  BridgeFieldCell? _withoutOption(
    BridgeFieldCell kept,
    String field,
    String option,
  ) {
    final held = heldValues(kept.value);
    if (kept.field != field || !held.contains(option)) return kept;
    if (held.length == 1) return null;
    return BridgeFieldCell(
      field: field,
      value: optionsCell([
        for (final other in held)
          if (other != option) other,
      ]),
    );
  }

  List<BridgeRow> _crowded(BridgeQuery query) => [
    for (final row in rows[query.block]!)
      if (heldValues(_heldAt(row, query.field)).length > 1) row,
  ];
}

BridgeCell optionsCell(List<String> options) => options.isEmpty
    ? emptyCell
    : BridgeCell(
        kind: BridgeCellKind.options,
        number: 0,
        checked: false,
        files: const [],
        links: const [],
        options: options,
      );
