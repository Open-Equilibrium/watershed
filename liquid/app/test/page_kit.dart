import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/layout_settings.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/app.dart';
import 'package:liquid/src/launch.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/calculation.dart';
import 'package:liquid/src/rust/api/chart.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/drawing.dart';
import 'package:liquid/src/rust/api/markdown.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/notifications/notification_settings.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/shortcuts/shortcut_store.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/whiteboard/board_controller.dart';
import 'package:liquid/src/workspace/area_heading.dart';
import 'package:liquid/src/workspace/media_block.dart';
import 'package:liquid/src/workspace/page_views.dart';
import 'package:liquid/src/workspace/pdf_pages.dart';
import 'package:liquid/src/workspace/table_block.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/section/section_model.dart';
import 'package:liquid/src/workspace/whiteboard_block.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_workspace.dart';

export 'focus_kit.dart' show key;

sealed class Part {
  const Part();
}

class TextPart extends Part {
  const TextPart(this.text, [this.style = BridgeTextStyle.paragraph]);
  final String text;
  final BridgeTextStyle style;
}

class TablePart extends Part {
  const TablePart(this.rows, {this.fields = expenseFields});
  final List<BridgeRow> rows;
  final List<BridgeField> fields;
}

class CodePart extends Part {
  const CodePart(this.code);
  final String code;
}

class MediaPart extends Part {
  const MediaPart(this.name, this.bytes);
  final String name;
  final List<int> bytes;
}

class WhiteboardPart extends Part {
  const WhiteboardPart([this.elements = const []]);
  final List<BridgeElement> elements;
}

class CalculationPart extends Part {
  const CalculationPart(this.lines, {this.title = ''});
  final List<BridgeLineSetup> lines;
  final String title;
}

class ChartPart extends Part {
  const ChartPart(this.setup, this.points);
  final BridgeChartSetup setup;
  final List<BridgeChartPoint> points;
}

class AppPart extends Part {
  const AppPart(
    this.name, {
    this.actions = const [],
    this.connections = const [],
    this.draft,
    this.versions = const [],
  });
  final String name;
  final List<BridgeAppAction> actions;
  final List<BridgeAppConnection> connections;
  final BridgeAppDraft? draft;
  final List<BridgeAppVersion> versions;
}

class UnknownPart extends Part {
  const UnknownPart([this.kindName]);
  final String? kindName;
}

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

const expenseFields = [
  BridgeField(
    id: 'name',
    name: 'Name',
    kind: BridgeFieldKind.text,
    options: [],
    formula: '',
  ),
  BridgeField(
    id: 'date',
    name: 'Date',
    kind: BridgeFieldKind.date,
    options: [],
    formula: '',
  ),
  BridgeField(
    id: 'category',
    name: 'Category',
    kind: BridgeFieldKind.select,
    options: [
      BridgeOption(id: 'food', name: 'Food', color: 5),
      BridgeOption(id: 'home', name: 'Home', color: 6),
    ],
    formula: '',
  ),
  BridgeField(
    id: 'amount',
    name: 'Amount',
    kind: BridgeFieldKind.number,
    options: [],
    formula: '',
  ),
  BridgeField(
    id: 'paid',
    name: 'Paid',
    kind: BridgeFieldKind.checkbox,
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
      value: cell(BridgeCellKind.text, text: name),
    ),
    BridgeFieldCell(
      field: 'date',
      value: cell(BridgeCellKind.date, text: day),
    ),
    BridgeFieldCell(
      field: 'category',
      value: cell(BridgeCellKind.select, text: option),
    ),
    BridgeFieldCell(
      field: 'amount',
      value: cell(BridgeCellKind.number, number: amount),
    ),
    BridgeFieldCell(
      field: 'paid',
      value: cell(BridgeCellKind.checkbox, checked: paid),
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
      value: cell(BridgeCellKind.text, text: 'Row $number'),
    ),
  ],
  computed: const [],
);

class PageKit {
  PageKit({this.statusBar = false});

  final bool statusBar;

  late FakeWorkspace fake;
  late WorkspaceState workspace;
  late String page;

  Future<void> show(
    WidgetTester tester,
    List<Part> parts, {
    bool app = false,
    bool fresh = false,
    SessionState? session,
    ShortcutController? shortcuts,
    void Function()? before,
    bool settle = true,
    bool pdfRenderer = false,
    Map<String, String> device = const {},
    LayoutSettingsController? layout,
    NotificationSettingsController? notifications,
  }) async {
    await tester.binding.setSurfaceSize(const Size(1400, 900));
    if (!pdfRenderer) {
      PdfPages.opener = (_) async => throw const PdfUnreadable();
      PdfPages.rangedOpener = (_, _) async => throw const PdfUnreadable();
    }
    SectionMarkdown.read = (text, _) => fakeMarkdown(text);
    SectionMarkdown.write = (paragraphs) => [
      for (final paragraph in paragraphs)
        paragraph.runs.map((run) => run.text).join(),
    ].join('\n');
    fake = FakeWorkspace()..device.addAll(device);
    before?.call();
    workspace = WorkspaceState(fake);
    workspace.open.value = await workspace.start(
      show: session == null || parts.isNotEmpty,
    );
    if (session == null || parts.isNotEmpty) {
      page = workspace.open.value!.page;
      await _add(parts);
      if (!fresh) {
        workspace.open.value = OpenPage(workspace.open.value!.area, page);
      }
    }
    await tester.pumpWidget(
      app
          ? LiquidApp(
              launch: ValueNotifier(Launch(SessionState(null), problem: null)),
              workspace: workspace,
            )
          : MaterialApp(
              theme: liquidTheme(Brightness.light),
              home: AgentShell(
                state: session ?? (statusBar ? SessionState(null) : null),
                workspace: workspace,
                shortcuts: shortcuts,
                layout: layout,
                notifications: notifications,
              ),
            ),
    );
    if (settle) {
      await tester.pumpAndSettle();
    } else {
      await tester.pump();
    }
    addTearDown(workspace.dispose);
  }

  Future<void> expectCaretInViewAtBothEnds(
    WidgetTester tester,
    Finder block,
    BridgeBlockKind kind,
  ) async {
    final views = workspace.currentPage.value!;
    final view = views.at(0)!.id;
    for (final offset in [caretEnd, 0]) {
      views.moveCaret(Caret(view, offset, kind: kind));
      await tester.pumpAndSettle();
      final field = find.descendant(
        of: block,
        matching: find.byType(EditableText),
      );
      final editable = tester.state<EditableTextState>(field).renderEditable;
      final at = tester
          .widget<EditableText>(field)
          .controller
          .selection
          .extentOffset;
      final local = editable.getLocalRectForCaret(TextPosition(offset: at));
      final top = editable.localToGlobal(local.topLeft).dy;
      final bottom = editable.localToGlobal(local.bottomRight).dy;
      final bounds = tester.getRect(
        find.byWidgetPredicate(
          (widget) => widget is CustomScrollView && widget.controller != null,
        ),
      );
      expect(top >= bounds.top && bottom <= bounds.bottom, isTrue);
    }
  }

  Future<void> _add(List<Part> parts) async {
    String? after;
    Future<BridgeApplied> add(
      BridgeMutationKind kind, {
      String? text,
      String? mediaType,
      String? attachment,
    }) async {
      final added = await workspace.apply(
        mutation(
          kind,
          page: page,
          after: after,
          text: text,
          mediaType: mediaType,
          attachment: attachment,
        ),
      );
      after = added.view;
      return added;
    }

    for (final part in parts) {
      switch (part) {
        case TextPart(:final text, :final style):
          final added = await add(BridgeMutationKind.addSection, text: text);
          fake.paraStyles[added.block!] = [
            for (final _ in text.split('\n')) style,
          ];
        case TablePart(:final rows, :final fields):
          final added = await add(
            BridgeMutationKind.addDatabaseBlock,
            text: 'Expenses',
          );
          fake.databases[added.block!] = BridgeDatabase(
            name: 'Expenses',
            fields: fields,
          );
          fake.rows[added.block!] = [...rows];
        case CodePart(:final code):
          final added = await add(BridgeMutationKind.addSection, text: '');
          final made = await workspace.apply(
            mutation(
              BridgeMutationKind.turnIntoCode,
              page: page,
              view: added.view,
            ),
          );
          await workspace.apply(
            mutation(
              BridgeMutationKind.editText,
              page: page,
              block: made.block,
              text: code,
            ),
          );
          after = made.view;
        case MediaPart(:final name, :final bytes):
          final attachment = await fake.addBytes(bytes: bytes);
          await add(
            BridgeMutationKind.addMediaBlock,
            text: name,
            mediaType: mediaTypeOf(name),
            attachment: attachment,
          );
        case WhiteboardPart(:final elements):
          final added = await add(BridgeMutationKind.addWhiteboardBlock);
          fake.whiteboards[added.block!] = BridgeDrawing(
            style: BridgeDrawingStyle.handDrawn,
            elements: [
              for (final (index, element) in elements.indexed)
                withId(element, 'element $index'),
            ],
          );
        case CalculationPart(:final lines, :final title):
          final added = await add(BridgeMutationKind.addCalculationBlock);
          fake.calculations[added.block!] = [
            for (final (index, setup) in lines.indexed)
              fake.line('line $index', setup),
          ];
          if (title.isNotEmpty) {
            await workspace.apply(
              mutation(
                BridgeMutationKind.renameView,
                page: page,
                view: added.view,
                text: title,
              ),
            );
          }
        case ChartPart(:final setup, :final points):
          final added = await add(BridgeMutationKind.addChartBlock);
          fake.charts[added.block!] = setup;
          fake.chartPoints[added.block!] = points;
        case AppPart(
          :final name,
          :final actions,
          :final connections,
          :final draft,
          :final versions,
        ):
          final views = fake.views[page] ??= [];
          final id = 'app${fake.apps.length + 1}';
          final at = after == null
              ? 0
              : views.indexWhere((view) => view.id == after) + 1;
          views.insert(
            at,
            BridgeView(
              id: 'view-$id',
              block: id,
              title: name,
              kind: BridgeBlockKind.app,
              tabs: const [],
            ),
          );
          fake.apps.add(BridgeAppEntry(id: id, page: page, name: name));
          fake.announce(const BridgeResource(kind: BridgeResourceKind.apps));
          fake.appSummaries[id] = BridgeApp(
            actions: actions,
            connections: connections,
            draft: draft,
            versions: versions,
          );
          after = 'view-$id';
        case UnknownPart(:final kindName):
          final views = fake.views[page] ??= [];
          final at = after == null
              ? 0
              : views.indexWhere((view) => view.id == after) + 1;
          views.insert(
            at,
            BridgeView(
              id: 'unknown-view',
              block: 'unknown-block',
              title: '',
              kind: BridgeBlockKind.unknown,
              kindName: kindName,
              tabs: const [],
            ),
          );
          after = 'unknown-view';
      }
    }
  }

  Finder inTable(Finder finder) =>
      find.descendant(of: find.byType(TableBlock), matching: finder);

  BoardController boardOf(WidgetTester tester) {
    final block = tester.widget<DrawingFrame>(
      find.byType(DrawingFrame, skipOffstage: false).first,
    );
    final board = block.views.boardFor(block.view);
    block.views.releaseBoard(block.view);
    return board;
  }

  Iterable<BridgeMutation> applied(BridgeMutationKind kind) =>
      fake.applied.where((applied) => applied.kind == kind);

  List<String> get texts => fake.textsOf(page);

  String blockAt(int index) => fake.views[page]![index].block;
}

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

Future<void> place(WidgetTester tester, int index, Pos at) async {
  final editor = editorOf(tester, index);
  editor.place(at);
  editor.focus.requestFocus();
  await tester.pump();
}

Future<void> typeIn(WidgetTester tester, String typed) async {
  final value = tester.testTextInput.editingState!;
  final text = value['text']! as String;
  final at = value['selectionBase']! as int;
  tester.testTextInput.updateEditingValue(
    TextEditingValue(
      text: text.replaceRange(at, value['selectionExtent']! as int, typed),
      selection: TextSelection.collapsed(offset: at + typed.length),
    ),
  );
  await tester.pumpAndSettle();
}

List<BridgePasted> fakeMarkdown(String text) => [
  for (final line in text.split('\n'))
    if (line.isNotEmpty)
      BridgePasted(
        kind: BridgePastedKind.paragraph,
        paragraph: BridgeParagraph(
          indent: 0,
          id: '',
          style: line.startsWith('# ')
              ? BridgeTextStyle.heading1
              : BridgeTextStyle.paragraph,
          runs: [
            BridgeRun(
              text: line.startsWith('# ') ? line.substring(2) : line,
              marks: const [],
            ),
          ],
        ),
        language: '',
        text: '',
      ),
];
