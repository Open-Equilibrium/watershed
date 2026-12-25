import 'dart:convert';
import 'dart:io';

import 'package:flutter/material.dart';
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
import 'core_kit.dart';
import 'shared_state.dart';

Future<void> settle(WidgetTester tester) async {
  await tester.pumpAndSettle();
  await tester.pumpAndSettle();
}

void main() {
  final kit = CoreKit(statusBar: true);

  testWidgets('Import… in an area opens the imported Page', (tester) async {
    await kit.show(tester, const [TextPart('October')]);
    final trip = kit.core.file('Trip.md', utf8.encode('From Trip'));
    giveBackAfterTest();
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
    final opened = kit.workspace.open.value!.page;
    expect(kit.workspace.titleOf(opened), 'Trip');
    expect(kit.core.textsOf(opened), ['From Trip']);
    await tester.pump(noticeFade);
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
    giveBackAfterTest();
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
          kind: .paragraph,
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

    giveBackAfterTest();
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
    giveBackAfterTest();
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

  Future<void> paste(WidgetTester tester, String text) async {
    giveBackAfterTest();
    readClipboard = () async => Pasted(text: text);
    await tester.sendKeyDownEvent(.meta);
    await tester.sendKeyEvent(.keyV);
    await tester.sendKeyUpEvent(.meta);
    await settle(tester);
  }

  List<BridgeBlockKind> kinds() => [for (final view in kit.views) view.kind];

  testWidgets(
    'pasted Markdown with code between lines splits the Section there, and '
    'writing goes on after the pasted text',
    (tester) async {
      await kit.show(tester, const [TextPart('Plot\nIdeas\nEnd')]);
      await place(tester, 0, (para: 0, offset: 2));
      editorOf(tester, 0).select((para: 0, offset: 2), (para: 1, offset: 3));
      await paste(tester, 'Intro\n```sh\nls\n```\nOutro');
      expect(kinds(), <BridgeBlockKind>[.section, .code, .section]);
      expect(kit.core.sectionsOf(kit.page), [
        ['Pl', 'Intro'],
        ['Outro', 'as', 'End'],
      ]);
      expect(kit.codeText(kit.views[1].block), 'ls');
      expect(editorOf(tester, 1).caret, (para: 0, offset: 5));

      await typeIn(tester, '!');
      expect(kit.core.sectionsOf(kit.page)[1], ['Outro!', 'as', 'End']);

      kit.core.now((bridge) => bridge.undo());
      kit.core.now((bridge) => bridge.undo());
      await settle(tester);
      expect(kit.core.sectionsOf(kit.page), [
        ['Plot', 'Ideas', 'End'],
      ]);
    },
  );

  testWidgets('pasted Markdown that ends in code leaves the caret there', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Plan')]);
    await place(tester, 0, (para: 0, offset: 4));
    await paste(tester, 'Intro\n```sh\nls\n```');
    expect(kinds(), <BridgeBlockKind>[.section, .code]);
    final field = textIn(tester, find.byType(CodeBlock));
    expect(field.focus.hasFocus, isTrue);
    expect(
      field.controller.selection,
      const TextSelection.collapsed(offset: 2),
    );
  });
}
