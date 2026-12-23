import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/editing/line_field.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/calculation.dart';
import 'package:liquid/src/rust/api/chart.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/drawing.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/area_heading.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/section/section_model.dart';

import 'mac_input.dart';

export 'focus_kit.dart' show key;

sealed class const Part();

class const TextPart(
  final String text, [
  final BridgeTextStyle style = .paragraph,
]) extends Part;

class const TablePart(
  final List<BridgeRow> rows, {
  final List<BridgeField> fields = expenseFields,
  final String name = 'Expenses',
  final String? hidden,
}) extends Part;

class const CodePart(final String code) extends Part;

class const MediaPart(final String name, final List<int> bytes) extends Part;

class const WhiteboardPart([final List<BridgeElement> elements = const []])
    extends Part;

class const CalculationPart(
  final List<BridgeLineSetup> lines, {
  final String title = '',
}) extends Part;

class const ChartPart(final BridgeChartSetup setup) extends Part;

class const AppPart(
  final String name, {
  final List<BridgeAppAction> actions = const [],
  final List<BridgeAppConnection> connections = const [],
  final String? code,
  final String? ui,
}) extends Part;

class const UnknownPart([final String? kindName]) extends Part;

BridgeCell cell(
  BridgeCellKind kind, {
  String? text,
  double number = 0,
  bool checked = false,
  BridgeWorker? worker,
}) => BridgeCell(
  links: const [],
  kind: kind,
  text: text,
  number: number,
  checked: checked,
  files: const [],
  worker: worker,
);

BridgeCell idCell(String prefix, int number, {bool shared = false}) =>
    BridgeCell(
      kind: .id,
      text: '$prefix-${number == 0 ? '…' : number}',
      number: number.toDouble(),
      checked: false,
      files: const [],
      links: const [],
      shared: shared,
    );

const expenseFields = [
  BridgeField(id: 'name', name: 'Name', kind: .text, options: [], formula: ''),
  BridgeField(id: 'date', name: 'Date', kind: .date, options: [], formula: ''),
  BridgeField(
    id: 'category',
    name: 'Category',
    kind: .select,
    options: [
      BridgeOption(id: 'food', name: 'Food', color: 5),
      BridgeOption(id: 'home', name: 'Home', color: 6),
    ],
    formula: '',
  ),
  BridgeField(
    id: 'amount',
    name: 'Amount',
    kind: .number,
    options: [],
    formula: '',
  ),
  BridgeField(
    id: 'paid',
    name: 'Paid',
    kind: .checkbox,
    options: [],
    formula: '',
  ),
];

BridgeRow expenseRow(
  String id,
  String name,
  String day,
  String option,
  double amount,
  bool paid,
) => BridgeRow(
  id: id,
  cells: [
    BridgeFieldCell(
      field: 'name',
      value: cell(.text, text: name),
    ),
    BridgeFieldCell(
      field: 'date',
      value: cell(.date, text: day),
    ),
    BridgeFieldCell(
      field: 'category',
      value: cell(.select, text: option),
    ),
    BridgeFieldCell(
      field: 'amount',
      value: cell(.number, number: amount),
    ),
    BridgeFieldCell(
      field: 'paid',
      value: cell(.checkbox, checked: paid),
    ),
  ],
  computed: const [],
);

final expenses = [
  expenseRow('r1', 'Groceries', '2026-11-01', 'food', 84.2, true),
  expenseRow('r2', 'Electricity', '2026-10-30', 'home', 96, false),
];

final expenseRows = [
  ...expenses,
  expenseRow('r3', 'Rent', '2026-10-27', 'home', 950, true),
];

BridgeRow namedRow(int number) => BridgeRow(
  id: 'r$number',
  cells: [
    BridgeFieldCell(
      field: 'name',
      value: cell(.text, text: 'Row $number'),
    ),
  ],
  computed: const [],
);

BridgeField changedField(BridgeField field, {required bool several}) =>
    BridgeField(
      id: field.id,
      name: field.name,
      kind: field.kind,
      options: field.options,
      formula: field.formula,
      format: field.format,
      link: field.link,
      prefix: field.prefix,
      several: several,
    );

Future<void> areaMenu(WidgetTester tester) async {
  await tester.tap(find.byType(AreaHeading).first, buttons: kSecondaryButton);
  await tester.pumpAndSettle();
}

Finder section(int index) => find.byType(SectionEditor).at(index);

Finder sectionText(String text) => find.byWidgetPredicate(
  (widget) => widget is RichText && widget.text.toPlainText() == text,
  description: 'Section text "$text"',
);

SectionEditorState editorOf(WidgetTester tester, int index) =>
    tester.state<SectionEditorState>(section(index));

LineFieldState fieldOf(WidgetTester tester, int index) => tester.state(
  find.descendant(of: section(index), matching: find.byType(LineField)),
);

Future<void> place(WidgetTester tester, int index, Pos at) async {
  final editor = editorOf(tester, index);
  editor.place(at);
  editor.focus.requestFocus();
  await tester.pump();
}

void strike(WidgetTester tester, String typed) {
  (macOf(tester)..hear()).type(typed);
}

Future<void> typeIn(WidgetTester tester, String typed) async {
  strike(tester, typed);
  await tester.pumpAndSettle();
}
