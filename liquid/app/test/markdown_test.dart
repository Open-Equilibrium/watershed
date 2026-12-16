import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/status_bar.dart';
import 'package:liquid/src/rust/api/markdown.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/code_block.dart';
import 'package:liquid/src/workspace/explorer.dart' show untitled;
import 'package:liquid/src/workspace/markdown_export.dart';
import 'package:liquid/src/workspace/markdown_view.dart';
import 'package:liquid/src/workspace/paste.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'focus_kit.dart';
import 'page_kit.dart';

Future<void> settle(WidgetTester tester) async {
  await tester.pumpAndSettle();
  await tester.pumpAndSettle();
}

void main() {
  final kit = PageKit(statusBar: true);

  testWidgets('Import Markdown… in an area opens the imported Page', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('October')]);
    SourcePlatform.pick = ({bool multiple = false}) async {
      expect(multiple, isTrue, reason: 'files and folders, several at once');
      return ['/notes/Trip.md'];
    };
    await tester.tap(find.byTooltip('New Page or Source').first);
    await settle(tester);
    expect(find.text('Add Source…'), findsOneWidget);
    await tester.tap(find.byKey(const Key('import markdown')));
    await settle(tester);
    expect(kit.fake.imported, [
      ['/notes/Trip.md'],
    ]);
    expect(find.text('Imported “Trip.md”.'), findsOneWidget);
    await tester.tap(find.byKey(const Key('status open')));
    await settle(tester);
    final opened = kit.workspace.open.value!.page;
    expect(kit.workspace.titleOf(opened), 'Trip');
    expect(kit.fake.textsOf(opened), ['From Trip']);
    await tester.pump(noticeFade);
  });

  testWidgets('Export as Markdown… names what it leaves out and saves', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Five days'), WhiteboardPart([])]);
    kit.fake.views[kit.page]!.last = BridgeView(
      id: kit.fake.views[kit.page]!.last.id,
      block: kit.fake.views[kit.page]!.last.block,
      title: 'Old town route',
      kind: BridgeBlockKind.whiteboard,
      tabs: const [],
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
    expect(find.text('Exports “$title” as one .md file.'), findsOneWidget);
    expect(find.text('Whiteboard “Old town route”'), findsOneWidget);

    await tester.tap(find.byKey(const Key('include subpages')));
    await settle(tester);
    expect(find.textContaining('and its subpages'), findsOneWidget);
    await tester.tap(find.byKey(const Key('include subpages')));
    await settle(tester);
    await tester.tap(find.text('Export…'));
    await settle(tester);
    expect(saved, ['$title.md']);
    expect(files, {
      '${folder.path}/$title.md':
          '# ${kit.workspace.titleOf(kit.page)}\n\nFive days\n',
    });
    expect(find.text('Exported “$title” as Markdown.'), findsOneWidget);
    await tester.pump(noticeFade);
  });

  testWidgets('a numbered line keeps its count across a nested bullet', (
    tester,
  ) async {
    final original = ChatMarkdown.read;
    addTearDown(() => ChatMarkdown.read = original);
    ChatMarkdown.read = (_) => [
      for (final (style, text, indent) in [
        (BridgeTextStyle.numbered, 'a', 0),
        (BridgeTextStyle.bullet, 'x', 1),
        (BridgeTextStyle.numbered, 'b', 0),
      ])
        BridgePasted(
          kind: BridgePastedKind.paragraph,
          paragraph: BridgeParagraph(
            id: '',
            style: style,
            indent: indent,
            runs: [BridgeRun(text: text, marks: const [])],
          ),
          language: '',
          text: '',
        ),
    ];
    await pumpApp(
      tester,
      const Scaffold(body: MarkdownView(text: '', chat: true)),
    );
    expectOne(find.text('2.'));
    expect(
      tester.getTopLeft(find.text('•')).dx -
          tester.getTopLeft(find.text('1.')).dx,
      24,
    );
  });

  testWidgets('pasted Markdown becomes styled Paragraphs, and code a Block', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Days')]);
    await place(tester, 0, (para: 0, offset: 0));
    editorOf(tester, 0).paste('# Plan\nOne\n');
    await tester.pumpAndSettle();
    expect(kit.fake.sectionsOf(kit.page), [
      ['Plan', 'One', 'Days'],
    ]);
    expect(
      kit.fake.paraStyles[kit.blockAt(0)]!.first,
      BridgeTextStyle.heading1,
    );

    SectionMarkdown.read = (text, _) => [
      BridgePasted(
        kind: BridgePastedKind.code,
        paragraph: BridgeParagraph(
          indent: 0,
          id: '',
          style: BridgeTextStyle.paragraph,
          runs: const [],
        ),
        language: 'sh',
        text: 'meta serve',
      ),
    ];
    readClipboard = () async => const Pasted(text: '```sh\nmeta serve\n```');
    await place(tester, 0, (para: 2, offset: 4));
    await tester.sendKeyDownEvent(LogicalKeyboardKey.meta);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyV);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.meta);
    await settle(tester);
    expect(find.byType(CodeBlock), findsOneWidget);
    final code = kit.fake.views[kit.page]!
        .firstWhere((view) => view.kind == BridgeBlockKind.code)
        .block;
    expect(kit.texts, ['Plan', 'One', 'Days']);
    expect(kit.fake.texts[code], 'meta serve');
    expect(kit.fake.languages[code], 'sh');
  });

  testWidgets(
    'pasted Markdown with code between lines splits the Section there',
    (tester) async {
      await kit.show(tester, const [TextPart('Plan\nIdeas')]);
      BridgePasted line(String text) => BridgePasted(
        kind: BridgePastedKind.paragraph,
        paragraph: BridgeParagraph(
          indent: 0,
          id: '',
          style: BridgeTextStyle.paragraph,
          runs: [BridgeRun(text: text, marks: const [])],
        ),
        language: '',
        text: '',
      );
      SectionMarkdown.read = (text, _) => [
        line('Intro'),
        BridgePasted(
          kind: BridgePastedKind.code,
          paragraph: BridgeParagraph(
            indent: 0,
            id: '',
            style: BridgeTextStyle.paragraph,
            runs: const [],
          ),
          language: 'sh',
          text: 'ls',
        ),
        line('Outro'),
      ];
      const pasted = 'Intro\n```sh\nls\n```\nOutro';
      readClipboard = () async => const Pasted(text: pasted);
      await place(tester, 0, (para: 0, offset: 2));
      await tester.sendKeyDownEvent(LogicalKeyboardKey.meta);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyV);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.meta);
      await settle(tester);
      expect(
        [for (final view in kit.fake.views[kit.page]!) view.kind],
        [
          BridgeBlockKind.section,
          BridgeBlockKind.code,
          BridgeBlockKind.section,
        ],
      );
      expect(kit.fake.sectionsOf(kit.page), [
        ['Pl'],
        ['an', 'Ideas'],
      ]);
      final code = kit.fake.views[kit.page]![1].block;
      expect(kit.fake.texts[code], pasted);
    },
  );
}
