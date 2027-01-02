import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/status_bar.dart';
import 'package:liquid/src/app_locale.dart';
import 'package:liquid/src/controls.dart' show Segments;
import 'package:liquid/src/print_files.dart';
import 'package:liquid/src/rust/api/markdown.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart'
    show CalloutKind, MarkdownFile;
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/code_block.dart';
import 'package:liquid/src/workspace/explorer.dart' show untitled;
import 'package:liquid/src/workspace/markdown_export.dart';
import 'package:liquid/src/workspace/markdown_view.dart';
import 'package:liquid/src/workspace/paste.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'page_clipboard.dart';
import 'core_kit.dart';
import 'focus_kit.dart';

Future<void> settle(WidgetTester tester) async {
  await tester.pumpAndSettle();
  await tester.pumpAndSettle();
}

class _PendingPrint() extends PrintFiles {
  this : super(Directory.systemTemp);

  final writing = Completer<File>();

  @override
  Future<File> writeParts(Stream<String> parts) => writing.future;
}

class _Locked(final File file) extends Fake implements File {
  @override
  String get path => file.path;

  @override
  Future<RandomAccessFile> open({FileMode mode = FileMode.read}) =>
      file.open(mode: mode);

  @override
  Future<File> rename(String newPath) async =>
      throw FileSystemException('locked', newPath);
}

final class _LockedBackup() extends IOOverrides {
  @override
  File createFile(String path) => path.endsWith('/old')
      ? _Locked(super.createFile(path))
      : super.createFile(path);
}

void main() {
  final kit = CoreKit(statusBar: true);

  testWidgets('Markdown headings have a heading role', (tester) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        home: const Material(child: MarkdownView(text: '## Budget')),
      ),
    );
    expect(
      tester.getSemantics(find.bySemanticsLabel('Budget')),
      isSemantics(isHeader: true),
    );
  });

  test('a single Markdown export replaces only the chosen file', () async {
    final folder = await Directory.systemTemp.createTemp();
    addTearDown(() => folder.delete(recursive: true));
    final file = await File('${folder.path}/Page.md').writeAsString('old');
    if (Platform.isLinux || Platform.isMacOS) {
      await Process.run('/bin/chmod', ['640', file.path]);
    }
    final original = await file.open();
    addTearDown(original.close);
    await ExportPlatform.write(file.path, 'new');
    expect(await file.readAsString(), 'new');
    expect(await original.read(3), utf8.encode('old'));
    if (Platform.isLinux || Platform.isMacOS) {
      expect((await file.stat()).mode & 0x1ff, 0x1a0);
    }
  });

  test(
    'a failed rollback names the changed file and its recovery copy',
    () async {
      final folder = await Directory.systemTemp.createTemp();
      addTearDown(() => folder.delete(recursive: true));
      final file = await File('${folder.path}/A.md').writeAsString('old');
      const export = BridgeExport(
        files: [
          MarkdownFile(path: 'A.md', text: 'first'),
          MarkdownFile(path: 'B.md', text: 'second'),
        ],
        leftOut: [],
      );
      final failure = await IOOverrides.runWithIOOverrides(() async {
        try {
          await ExportPlatform.writeFolder(folder.path, export, () async {
            await Directory('${folder.path}/B.md').create();
            return true;
          });
          return '';
        } on Object catch (error) {
          return error.toString();
        }
      }, _LockedBackup());
      final backup = await folder
          .list(recursive: true)
          .where((f) => f.path.endsWith('/old'))
          .single;
      expect(await File(backup.path).readAsString(), 'old');
      expect(failure, contains(file.path));
      expect(failure, contains(backup.path));
    },
  );

  test(
    'Markdown export keeps the last report when a subfolder is blocked',
    () async {
      final folder = await Directory.systemTemp.createTemp();
      addTearDown(() => folder.delete(recursive: true));
      final prior = await File('${folder.path}/Report.md').writeAsString('old');
      final clash = await File('${folder.path}/Report').writeAsString('keep');
      const export = BridgeExport(
        files: [
          MarkdownFile(path: 'Report.md', text: 'new'),
          MarkdownFile(path: 'Report/Day.md', text: 'day'),
        ],
        leftOut: [],
      );
      Future<bool> save(bool allow) =>
          ExportPlatform.writeFolder(folder.path, export, () async => allow);
      expect(await save(false), isFalse);
      expect(await prior.readAsString(), 'old');
      await expectLater(save(true), throwsA(isA<FileSystemException>()));
      expect(await clash.readAsString(), 'keep');
      expect(await prior.readAsString(), 'old');
    },
  );

  test(
    'declining a subpage collision leaves the entire export untouched',
    () async {
      final folder = await Directory.systemTemp.createTemp();
      addTearDown(() => folder.delete(recursive: true));
      final old = await File('${folder.path}/B.md').writeAsString('old');
      const export = BridgeExport(
        files: [
          MarkdownFile(path: 'A.md', text: 'first'),
          MarkdownFile(path: 'B.md', text: 'second'),
        ],
        leftOut: [],
      );
      var asked = 0;
      Future<bool> save(bool allow) =>
          ExportPlatform.writeFolder(folder.path, export, () async {
            asked++;
            return allow;
          });
      expect(await save(false), isFalse);
      expect(await old.readAsString(), 'old');
      expect(await File('${folder.path}/A.md').exists(), isFalse);
      expect(await save(true), isTrue);
      expect(await old.readAsString(), 'second');
      expect(asked, 2);
    },
  );

  testWidgets('Import… in an area opens the imported Page', (tester) async {
    await kit.show(tester, const [TextPart('October')]);
    final heard = heardAnnouncements();
    final trip = kit.core.file('Trip.md', utf8.encode('From Trip'));
    SourcePlatform.pick = ({bool multiple = false}) async {
      expect(multiple, isTrue, reason: 'files and folders, several at once');
      return [trip];
    };
    await areaMenu(tester);
    expectOne(find.text('Add Source'));
    await tester.tap(find.byKey(const Key('import files')));
    await settle(tester);
    expect(kit.core.called('import_markdown').single['paths'], [trip]);
    expectOne(find.text('Imported “Trip.md”.'));
    await tester.tap(find.byKey(const Key('status open')));
    await settle(tester);
    expect(heard.where((line) => line.contains('Trip.md')), hasLength(1));
    final opened = kit.workspace.open.value!.page;
    expect(kit.workspace.titleOf(opened), 'Trip');
    expect(kit.core.textsOf(opened), ['From Trip']);
    await tester.pump(noticeFade);
  });

  testWidgets('a picked PDF is not imported as Markdown', (tester) async {
    await kit.show(tester, const [TextPart('October')]);
    final notes = kit.core.file('Notes.md', utf8.encode('x'));
    final plan = kit.core.file('plan.pdf');
    SourcePlatform.pick = ({bool multiple = false}) async => [notes, plan];
    await areaMenu(tester);
    await tester.tap(find.byKey(const Key('import files')));
    await settle(tester);
    expect(kit.core.called('import_markdown').single['paths'], [notes]);
    await tester.pump(noticeFade);
  });

  testWidgets('PDF export offers browser printing', (tester) async {
    await kit.show(tester, const [TextPart('Print me')]);
    await tester.tap(find.byKey(const Key('page menu')));
    await settle(tester);
    await tester.tap(find.byKey(const Key('export markdown')));
    await settle(tester);
    await tester.tap(find.text('PDF'));
    await settle(tester);
    expectOne(find.textContaining('opens in your browser'));
    final pending = _PendingPrint();
    final prior = PrintFiles.current;
    PrintFiles.current = pending;
    addTearDown(() => PrintFiles.current = prior);
    await tester.tap(find.text('Export…'));
    await tester.pump();
    expectOne(find.text('Cancel'));
    expectNone(find.text('Export…'));
    expect(ExportPlatform.printing, isTrue);
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    tester.platformDispatcher.accessibilityFeaturesTestValue =
        const FakeAccessibilityFeatures(disableAnimations: true);
    await tester.pumpAndSettle(
      const Duration(milliseconds: 100),
      EnginePhase.sendSemanticsUpdate,
      const Duration(seconds: 3),
    );
    await tester.tap(find.text('Cancel'));
    await tester.pump();
    pending.writing.completeError(const FileSystemException());
    await settle(tester);
    expect(ExportPlatform.printing, isFalse);
    expectNone(find.byType(ExportDialog));
  });

  testWidgets('a row Page ignores the hidden subpages choice in Markdown', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    final row = await kit.workspace.rowPages.of(kit.blockAt(0), kit.id('r1'));
    systemFormats = const {'LC_PAPER': 'de_AT.UTF-8'};
    addTearDown(() => systemFormats = const {});
    final result = showDialog<bool>(
      context: tester.element(find.byKey(const Key('page menu'))),
      builder: (_) =>
          ExportDialog(state: kit.workspace, page: row!.page, title: row.title),
    );
    await settle(tester);
    await tap(tester, find.text('PDF'));
    final paper = find.ancestor(
      of: find.text('A4'),
      matching: find.byType(Segments<bool>),
    );
    expect(tester.widget<Segments<bool>>(paper).selected, isFalse);
    final include = find.byKey(const Key('include subpages'));
    await tap(tester, include);
    await tap(tester, find.text('Markdown'));
    expectNone(include);
    await tap(tester, find.text('Export…'));
    expect(await result, isFalse);
  });

  testWidgets('Export as Markdown… names what it leaves out and saves', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Five days'), WhiteboardPart([])]);
    kit.change(
      mutation(
        .renameView,
        page: kit.page,
        view: kit.views.last.id,
        text: 'Old town route',
      ),
    );
    final folder = Directory('/exports');
    final saved = <String>[];
    ExportPlatform.saveLocation = (name) async {
      saved.add(name);
      return '${folder.path}/$name';
    };
    final files = <String, String>{};
    ExportPlatform.write = (path, text) async => files[path] = text;
    await tester.tap(find.byKey(const Key('page menu')));
    await settle(tester);
    await tester.tap(find.byKey(const Key('export markdown')));
    await settle(tester);
    final title = kit.workspace.titleOf(kit.page).isEmpty
        ? untitled
        : kit.workspace.titleOf(kit.page);
    expectOne(find.text('Exports “$title” as one .md file.'));
    expectOne(find.text('Whiteboard “Old town route”'));

    await tester.tap(find.byKey(const Key('include subpages')));
    await settle(tester);
    expectOne(find.textContaining('its subpages and the Pages of the rows'));
    await tester.tap(find.byKey(const Key('include subpages')));
    await settle(tester);
    await tester.tap(find.text('Export…'));
    await settle(tester);
    expect(saved, ['$title.md']);
    expect(files, {
      '${folder.path}/$title.md':
          '# ${kit.workspace.titleOf(kit.page)}\n\nFive days\n',
    });
    expectOne(find.text('Exported “$title” as Markdown.'));
    await tester.pump(noticeFade);
  });

  testWidgets('pasted Markdown becomes styled Paragraphs, and code a Block', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Days')]);
    await place(tester, 0, (para: 0, offset: 0));
    editorOf(tester, 0).paste('# Plan\nOne\n');
    await tester.pumpAndSettle();
    expect(kit.core.sectionsOf(kit.page), [
      ['Plan', 'One', 'Days'],
    ]);
    expect(
      kit.core
          .ask(.section, page: kit.page, block: kit.blockAt(0))
          .section
          .first
          .style,
      BridgeTextStyle.heading1,
    );

    SectionMarkdown.read = (text, _) => [
      BridgePasted(
        kind: .code,
        paragraph: BridgeParagraph(
          indent: 0,
          id: '',
          style: .paragraph,
          runs: const [],
        ),
        language: 'sh',
        text: 'meta serve',
      ),
    ];
    readClipboard = () async => const Pasted(text: '```sh\nmeta serve\n```');
    await place(tester, 0, (para: 2, offset: 4));
    await tester.sendKeyDownEvent(.meta);
    await tester.sendKeyEvent(.keyV);
    await tester.sendKeyUpEvent(.meta);
    await settle(tester);
    expectOne(find.byType(CodeBlock));
    final code = kit.views.firstWhere((view) => view.kind == .code).block;
    expect(kit.texts, ['Plan', 'One', 'Days']);
    expect(kit.codeText(code), 'meta serve');
    expect(kit.language(code), 'sh');
  });

  testWidgets(
    'a pasted callout is stored, and a Markdown file shows the same',
    (tester) async {
      const text = '> [!TIP]\n> 1. One\n\n1. Two';
      final semantics = tester.ensureSemantics();
      await kit.show(tester, const [TextPart('')]);
      await place(tester, 0, (para: 0, offset: 0));
      editorOf(tester, 0).paste(text);
      await settle(tester);
      final stored = kit.core
          .ask(.section, page: kit.page, block: kit.blockAt(0))
          .section;
      expect(
        [for (final line in stored) line.callout?.kind],
        [CalloutKind.tip, null],
      );
      expectOne(find.bySemanticsLabel('Tip, change kind'));
      expect(find.text('1.'), findsNWidgets(2));
      await tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(.light),
          home: const Material(child: MarkdownView(text: text)),
        ),
      );
      expectOne(find.bySemanticsLabel('Tip'));
      expect(find.text('1.'), findsNWidgets(2));
      semantics.dispose();
    },
  );

  testWidgets('cutting and pasting a whole callout leaves one callout', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('One\nTwo\nAfter')]);
    await place(tester, 0, (para: 0, offset: 0));
    final editor = editorOf(tester, 0);
    editor.model.setCallout(
      0,
      1,
      const BridgeCallout(kind: .tip, id: 'abababababababababababababababab'),
    );
    pageClipboard((_) {});
    editor.select((para: 0, offset: 0), (para: 1, offset: 3));
    await chord(tester, .meta, .keyX);
    await chord(tester, .meta, .keyV);
    await settle(tester);
    final lines = kit.core
        .ask(.section, page: kit.page, block: kit.blockAt(0))
        .section;
    expect(lines.map((line) => line.callout?.kind), [
      CalloutKind.tip,
      CalloutKind.tip,
      null,
      null,
    ]);
    expect(lines[0].callout, lines[1].callout);
  });

  testWidgets('pasted Markdown replaces what is selected', (tester) async {
    await kit.show(tester, const [TextPart('Plot\nIdeas\nEnd')]);
    await place(tester, 0, (para: 0, offset: 2));
    editorOf(tester, 0).select((para: 0, offset: 2), (para: 1, offset: 3));
    readClipboard = () async =>
        const Pasted(text: 'Intro\n```sh\nls\n```\nOutro');
    await tester.sendKeyDownEvent(.meta);
    await tester.sendKeyEvent(.keyV);
    await tester.sendKeyUpEvent(.meta);
    await settle(tester);
    expect(kit.core.sectionsOf(kit.page), [
      ['Pl', 'Intro'],
      ['Outro', 'as', 'End'],
    ]);
  });
}
