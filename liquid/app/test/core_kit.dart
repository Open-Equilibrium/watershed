import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/layout_settings.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/app.dart';
import 'package:liquid/src/launch.dart';
import 'package:liquid/src/notifications/notification_settings.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/whiteboard/board_controller.dart';
import 'package:liquid/src/workspace/page_views.dart';
import 'package:liquid/src/workspace/pdf_pages.dart';
import 'package:liquid/src/workspace/table_block.dart';
import 'package:liquid/src/workspace/whiteboard_block.dart';
import 'package:liquid/src/media_type.dart';
import 'package:liquid/src/rust/api/calculation.dart';
import 'package:liquid/src/rust/api/chart.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/drawing.dart';
import 'package:liquid/src/rust/api/markdown.dart';
import 'package:liquid/src/rust/api/replica.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/follow.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/section/section_model.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_library.dart';
import 'core_workspace.dart';
import 'focus_kit.dart';
import 'page_kit.dart';

export 'package:liquid/src/workspace/workspace_state.dart' show mutation, newId;

export 'page_kit.dart';

class CoreKit({final bool statusBar = false, final int weekBegins = 0}) {
  late CoreWorkspace core;
  late WorkspaceState workspace;
  late String page;
  Map<String, Object?>? model;
  final _ids = <String, String>{};
  final _made = Map<TablePart, String>.identity();

  String id(String name) => _ids[name]!;

  String? nameOf(String? id) =>
      _ids.entries.where((kept) => kept.value == id).firstOrNull?.key ?? id;

  String? _known(String? name) => _ids[name] ?? name;

  Future<void> show(
    WidgetTester tester,
    List<Part> parts, {
    bool app = false,
    bool fresh = false,
    SessionState? session,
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
    final bridge = connect(device);
    before?.call();
    workspace = WorkspaceState(bridge, weekBegins: weekBegins);
    final show = session == null || parts.isNotEmpty;
    final first = await workspace.start(show: show);
    if (show) {
      workspace.open.value = first;
      page = workspace.open.value!.page;
      await add(parts);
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
              theme: liquidTheme(.light),
              home: AgentShell(
                state: session ?? (statusBar ? SessionState(null) : null),
                workspace: workspace,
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

  static Rect _caretOf(WidgetTester tester, Finder block) {
    final field = tester.state<EditableTextState>(
      find.descendant(of: block, matching: find.byType(EditableText)),
    );
    final caret = field.renderEditable.getLocalRectForCaret(
      TextPosition(offset: field.widget.controller.selection.extentOffset),
    );
    return caret.shift(field.renderEditable.localToGlobal(.zero));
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
      final caret = kind == .code
          ? linesIn(tester, block).caretRect!
          : _caretOf(tester, block);
      final bounds = tester.getRect(
        find.byWidgetPredicate(
          (widget) => widget is CustomScrollView && widget.controller != null,
        ),
      );
      expect(caret.top >= bounds.top && caret.bottom <= bounds.bottom, isTrue);
    }
  }

  LiquidWorkspace connect(Map<String, String> device) {
    SectionMarkdown.read = (text, ours) =>
        pastedMarkdown(text: text, ours: ours);
    SectionMarkdown.write = (paragraphs) => markdownOf(paragraphs: paragraphs);
    _ids.clear();
    _made.clear();
    core = CoreWorkspace(model: model);
    for (final MapEntry(:key, :value) in device.entries) {
      core.now((bridge) => bridge.remember(key: key, value: value));
    }
    core.beginWeeks(weekBegins);
    return core.bridge;
  }

  final _kept = <StreamSubscription<BridgeChange>>[];

  void _keepLoaded(BridgeResource resource) =>
      _kept.add(follow(core.bridge, resource).listen((_) {}));

  Future<void> add(List<Part> parts) async {
    _keepLoaded(BridgeResource(kind: .views, page: page));
    String? after;
    for (final part in parts) {
      after = switch (part) {
        TextPart() => _addText(part, after),
        TablePart(hidden: _?) => _addHidden(part, after),
        TablePart() => _addTable(part, after),
        CodePart(:final code) => _addCode(code, after),
        MediaPart() => _addMedia(part, after),
        AppPart() => core.addApp(
          page,
          part.name,
          after: after,
          actions: part.actions,
          connections: [
            for (final connection in part.connections) connection.alias,
          ],
          code: part.code,
          ui: part.ui,
        ),
        WhiteboardPart() => _addWhiteboard(part, after),
        CalculationPart() => _addCalculation(part, after),
        ChartPart() => _addChart(part, after),
        UnknownPart() => _addUnknown(part, after),
      };
    }
    for (final kept in _kept) {
      kept.cancel().ignore();
    }
    _kept.clear();
    core.applied.clear();
    core.asked.clear();
  }

  Future<void> showLastColumn(WidgetTester tester) async {
    final grid = tester.widget<SingleChildScrollView>(keyed('table columns'));
    final scroll = grid.controller!;
    scroll.jumpTo(scroll.position.maxScrollExtent);
    await tester.pumpAndSettle();
  }

  Finder inTable(Finder finder) => inside(find.byType(TableBlock), finder);

  BoardController boardOf(WidgetTester tester) {
    final block = tester.widget<DrawingFrame>(
      find.byType(DrawingFrame, skipOffstage: false).first,
    );
    final board = block.views.boardFor(block.view);
    block.views.releaseBoard(block.view);
    return board;
  }

  Future<void> appShows(WidgetTester tester, Finder shown) =>
      core.shows(tester, shown);

  BridgeApplied change(BridgeMutation mutation) {
    final other = CoreLibrary.instance.window(core.bridge);
    try {
      return core.now((_) => other.apply(mutation: mutation));
    } finally {
      other.dispose();
    }
  }

  void renameView(BridgeApplied added, String name) =>
      change(mutation(.renameView, page: page, view: added.view, text: name));

  String _addText(TextPart part, String? after) {
    final added = change(
      mutation(.addSection, page: page, after: after, text: part.text),
    );
    if (part.style != .paragraph) {
      change(
        mutation(
          .editSection,
          page: page,
          block: added.block,
          edits: [
            edit(.style, at: 0, style: part.style),
            for (final end in '\n'.allMatches(part.text))
              edit(.style, at: end.start + 1, style: part.style),
          ],
        ),
      );
    }
    return added.view!;
  }

  String _addCode(String code, String? after) {
    final section = change(
      mutation(.addSection, page: page, after: after, text: ''),
    );
    final made = change(
      mutation(.turnIntoCode, page: page, view: section.view),
    );
    if (code.isNotEmpty) {
      change(mutation(.editText, page: page, block: made.block, text: code));
    }
    return made.view!;
  }

  String _addMedia(MediaPart part, String? after) => change(
    mutation(
      .addMediaBlock,
      page: page,
      after: after,
      text: part.name,
      mediaType: mediaTypeOf(part.name),
      attachment: core.now((bridge) => bridge.addBytes(bytes: part.bytes)),
    ),
  ).view!;

  String _addTable(TablePart part, String? after) {
    if (_made[part] case final table?) {
      return change(
        mutation(
          .duplicateTable,
          page: page,
          after: after,
          block: table,
          text: part.name,
        ),
      ).view!;
    }
    final added = change(
      mutation(.addDatabaseBlock, page: page, after: after, text: part.name),
    );
    _made[part] = added.block!;
    _fill(added.block!, part);
    return added.view!;
  }

  String? _addHidden(TablePart part, String? after) {
    final table = change(
      mutation(.createTable, area: core.areas.first.id, text: part.name),
    ).block!;
    _ids[part.hidden!] = table;
    _fill(table, part);
    return after;
  }

  void _fill(String table, TablePart part) {
    _keepLoaded(BridgeResource(kind: .table, block: table));
    final ids = {
      ..._ids,
      ..._setFields(table, [
        for (final field in part.fields)
          if (field.kind != .id) field,
      ]),
    };
    addRows(table, part.rows, ids);
    for (final field in part.fields.where((field) => field.kind == .id)) {
      ids[field.id] = change(
        mutation(
          .addIdField,
          block: table,
          text: field.name,
          prefix: field.prefix,
        ),
      ).field!;
    }
    ids.forEach((name, id) => _ids.putIfAbsent(name, () => id));
  }

  void addRows(
    String table,
    List<BridgeRow> rows, [
    Map<String, String>? known,
  ]) {
    final ids = known ?? _ids;
    for (final row in rows) {
      ids[row.id] = core.person({
        'AddRow': {
          'block': table,
          'place': 'Last',
          'cells': [
            for (final BridgeFieldCell(:field, :value) in row.cells)
              [ids[field], _cell(value, ids)],
          ],
        },
      })!;
    }
  }

  String _addWhiteboard(WhiteboardPart part, String? after) {
    final added = change(
      mutation(.addWhiteboardBlock, page: page, after: after),
    );
    if (part.elements.isNotEmpty) {
      change(
        mutation(
          .editDrawing,
          page: page,
          block: added.block,
          drawing: BridgeDrawingEdit(
            add: part.elements,
            change: const [],
            remove: const [],
          ),
        ),
      );
      final drawn = core
          .ask(.drawing, page: page, block: added.block)
          .drawing!
          .elements;
      for (final (index, element) in drawn.indexed) {
        _ids['element $index'] = element.id!;
      }
    }
    return added.view!;
  }

  String _addCalculation(CalculationPart part, String? after) {
    final added = change(
      mutation(.addCalculationBlock, page: page, after: after),
    );
    final block = added.block!;
    List<BridgeLine> lines() => linesOf(block);
    for (final (index, setup) in part.lines.indexed) {
      final line = lines().elementAtOrNull(index)?.id;
      change(
        mutation(
          line == null ? .addLine : .setLine,
          page: page,
          block: block,
          line: line,
          after: line == null ? lines().lastOrNull?.id : null,
          lineSetup: setup,
        ),
      );
      _ids['line $index'] = lines()[index].id;
    }
    if (part.title.isNotEmpty) renameView(added, part.title);
    return added.view!;
  }

  String _addChart(ChartPart part, String? after) {
    final added = change(mutation(.addChartBlock, page: page, after: after));
    final BridgeChartSetup(:table, :group, :field, :kind, :value) = part.setup;
    if (table != null || group != null || field != null) {
      change(
        mutation(
          .setChart,
          page: page,
          block: added.block,
          chart: BridgeChartSetup(
            kind: kind,
            table: table ?? core.tables.last.id,
            group: _known(group),
            value: value,
            field: _known(field),
          ),
        ),
      );
    }
    return added.view!;
  }

  String _addUnknown(UnknownPart part, String? after) {
    final stands = change(
      mutation(.addWhiteboardBlock, page: page, after: after),
    );
    core.unknown[stands.view!] = part.kindName;
    return stands.view!;
  }

  List<BridgeLine> linesOf(String block) =>
      core.ask(.calculation, page: page, block: block).lines;

  static Object _cell(BridgeCell cell, Map<String, String> ids) =>
      switch (cell.kind) {
        .empty => 'Empty',
        .text => {'Text': cell.text},
        .number => {'Number': cell.number},
        .select => {'Select': ids[cell.text]},
        .options => {
          'Options': [for (final option in cell.options) ids[option]],
        },
        .date => {'Date': cell.text},
        .checkbox => {'Checkbox': cell.checked},
        .links => {
          'Links': [for (final link in cell.links) ids[link.id]],
        },
        .files => {
          'Files': [
            for (final file in cell.files)
              {
                'name': file.name,
                'media_type': file.mediaType,
                'attachment': file.attachment,
                'size': file.size,
              },
          ],
        },
        _ => throw UnimplementedError('$cell on the real core'),
      };

  Map<String, String> _setFields(String table, List<BridgeField> fields) {
    final ids = <String, String>{};
    if (fields.isEmpty) return ids;
    final first = core.ask(.database, block: table).database!.fields;
    for (final field in first.skip(1)) {
      change(mutation(.removeField, block: table, field: field.id));
    }
    for (final (index, field) in fields.indexed) {
      final String made;
      if (index == 0) {
        made = first.first.id;
        if (first.first.name != field.name) {
          change(
            mutation(.renameField, block: table, field: made, text: field.name),
          );
        }
        if (field.kind != .text) {
          change(
            mutation(
              .setFieldKind,
              block: table,
              field: made,
              fieldKind: field.kind,
            ),
          );
        }
      } else {
        made = change(
          mutation(
            .addField,
            block: table,
            last: true,
            text: field.name,
            fieldKind: field.kind,
          ),
        ).field!;
      }
      ids[field.id] = made;
      if (field.link case final link?) {
        change(
          mutation(
            .setFieldLink,
            block: table,
            field: made,
            link: _known(link),
          ),
        );
      }
      if (field.several ? field.kind == .select : field.kind == .link) {
        change(
          mutation(
            .setFieldSeveral,
            block: table,
            field: made,
            on: field.several,
          ),
        );
      }
      if (field.formula.isNotEmpty) {
        change(
          mutation(
            .setFieldFormula,
            block: table,
            field: made,
            text: field.formula.replaceAllMapped(
              RegExp('{([^{}]+)}'),
              (found) => '{${ids[found[1]] ?? found[1]}}',
            ),
          ),
        );
      }
      for (final option in field.options) {
        ids[option.id] = change(
          mutation(
            .addOption,
            block: table,
            field: made,
            text: option.name,
            color: option.color,
          ),
        ).option!;
      }
    }
    return ids;
  }

  BridgeApplied retab(BridgeTab Function(BridgeTab now) edit) {
    final view = views.firstWhere((view) => view.kind == .database);
    final tab = view.tabs.first;
    return change(
      mutation(
        .setTab,
        page: page,
        view: view.id,
        tab: tab.id,
        tabs: [tab, edit(tab)],
      ),
    );
  }

  Iterable<BridgeMutation> applied(BridgeMutationKind kind) =>
      core.applied.where((applied) => applied.kind == kind);

  List<String> get texts => core.textsOf(page);

  List<BridgeView> get views => core.viewsOf(page);

  List<BridgePage> get pages => core.pagesOf(core.areas.first.id);

  String codeText(String block) =>
      core.ask(.code, page: page, block: block).text!;

  String? language(String block) =>
      core.ask(.code, page: page, block: block).language;

  String mathText(String block) =>
      core.ask(.math, page: page, block: block).text!;

  String blockAt(int index) => views[index].block;
}

BridgeTab tabOf(
  BridgeLayout layout, {
  required String name,
  List<BridgeSort> sorts = const [],
}) => BridgeTab(
  id: '',
  name: name,
  layout: layout,
  week: false,
  sorts: sorts,
  filters: const [],
  folded: const [],
  totals: const [],
);
