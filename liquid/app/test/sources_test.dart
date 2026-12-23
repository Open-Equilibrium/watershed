import 'dart:async';
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/chart.dart';
import 'package:liquid/src/rust/api/markdown.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/pdf_pages.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/source_page.dart';
import 'package:liquid/src/workspace/workspace_state.dart';
import 'package:liquid/src/agent/sidebar.dart';

import 'focus_kit.dart';
import 'page_kit.dart';

BridgeSourceFile csv(List<List<String>> rows) => BridgeSourceFile(
  read: .read,
  name: 'bank-export.csv',
  path: '/Users/benni/Documents/bank-export.csv',
  size: .from(180),
  shown: .table,
  columns: const [
    BridgeColumn(id: 'date', name: 'Date', number: false),
    BridgeColumn(id: 'amount', name: 'Amount', number: true),
  ],
  rows: rows,
);

BridgeSourceFile text(String name, String content) => BridgeSourceFile(
  read: .read,
  name: name,
  path: '/Users/benni/docs/$name',
  size: .from(content.length),
  shown: .text,
  columns: const [],
  rows: const [],
  text: content,
);

BridgeFileEntry entry(String name, {bool folder = false}) =>
    BridgeFileEntry(name: name, folder: folder, size: .from(2048));

Future<ui.Image> pixel(WidgetTester tester) async => (await tester.runAsync(() {
  final drawn = Completer<ui.Image>();
  ui.decodeImageFromPixels(
    .fromList(.filled(4 * 4, 255)),
    2,
    2,
    .rgba8888,
    drawn.complete,
  );
  return drawn.future;
}))!;

BridgeSourceFile pdfFile(String path, Uint8List bytes) => BridgeSourceFile(
  read: .read,
  name: path.split('/').last,
  path: path,
  size: .from(bytes.length),
  shown: .pdf,
  columns: const [],
  rows: const [],
  bytes: bytes,
);

Finder inSidebar(String text) => inside(find.byType(Sidebar), find.text(text));

Finder inSource(Finder finder) => inside(find.byType(SourcePage), finder);

Future<void> settle(WidgetTester tester) async {
  await tester.pumpAndSettle();
  await tester.pumpAndSettle();
}

Future<void> addFrom(WidgetTester tester, String key) async {
  await tester.tap(find.byTooltip('New Page or Source').first);
  await settle(tester);
  await tester.tap(find.byKey(const Key('add source')));
  await settle(tester);
  await tester.tap(find.byKey(Key(key)));
  await settle(tester);
}

void main() {
  late StreamController<void> changed;

  final kit = PageKit();
  final watched = <String>[];

  setUp(() {
    changed = StreamController<void>.broadcast();
    watched.clear();
    SourcePlatform.watch = (path) {
      watched.add(path);
      return changed.stream;
    };
  });

  tearDown(() async {
    await changed.close();
    SourceOpener.run = Process.run;
  });

  testWidgets('a CSV Source added from the area’s + opens as a table, '
      'follows its file and feeds a Chart on a Page', (tester) async {
    const path = '/Users/benni/Documents/bank-export.csv';
    SourcePlatform.pick = ({bool multiple = false}) async => [path];
    SourcePlatform.pick = ({bool multiple = false}) async => [path];
    await kit.show(tester, const [TextPart('October')]);
    kit.fake.sourceFiles[(path, '')] = csv([
      ['2026-11-01', '-84.20'],
    ]);
    await addFrom(tester, 'add file source');
    await tester.tap(inSidebar('bank-export.csv'));
    await settle(tester);

    expectOne(inSidebar('bank-export.csv'));
    expectNone(inSource(find.text('REWE')));
    expectOne(inSource(find.text('-84.20')));
    expect(
      tester.widget<Text>(find.byKey(const Key('source caption'))).data,
      contains('1 row'),
    );

    final source = kit.fake.sourceList.values.single.single.id;
    kit.fake.sourceFiles[(source, '')] = csv([
      ['2026-11-01', '-84.20'],
      ['2026-11-02', '-950.00'],
    ]);
    changed.add(null);
    await tester.pump(const Duration(milliseconds: 300));
    await settle(tester);
    expectOne(inSource(find.text('-950.00')));

    await tester.tap(find.text('Use in a Block…'));
    await settle(tester);
    await tester.tap(find.byKey(ValueKey('use in ${kit.page}')));
    await settle(tester);
    final setChart = kit.fake.applied.lastWhere(
      (mutation) => mutation.kind == .setChart,
    );
    expect(
      (setChart.page, setChart.chart?.source, setChart.chart?.group),
      (kit.page, source, 'date'),
    );
    expect(setChart.chart?.value, BridgeChartValue.sum);
    expect(kit.workspace.open.value?.page, kit.page);
  });

  testWidgets('a folder Source unfolds in the Explorer, and its files open in '
      'the same view with the breadcrumb leading back', (tester) async {
    const path = '/Users/benni/docs';
    SourcePlatform.pick = ({bool multiple = false}) async => [path];
    await kit.show(tester, const [TextPart('October')]);
    kit.fake.sourceFolders[(path, '')] = [
      entry('drafts', folder: true),
      entry('packing-list.md'),
    ];
    kit.fake.sourceFolders[(path, 'drafts')] = [entry('idea.md')];
    kit.fake.sourceFiles[(path, 'packing-list.md')] = text(
      'packing-list.md',
      '# Packing list',
    );
    kit.fake.sourceFiles[(path, 'drafts/idea.md')] = text('idea.md', 'Later');
    kit.fake.sourcesDelay = const Duration(milliseconds: 300);
    await addFrom(tester, 'add file source');
    await tester.pump(const Duration(milliseconds: 400));
    await settle(tester);
    await tester.tap(inSidebar('docs'));
    await settle(tester);
    await tester.pump(const Duration(milliseconds: 400));
    await settle(tester);
    expectOne(inSource(find.byKey(const Key('source listing'))));

    await tester.tap(find.byKey(const Key('source disclosure')).first);
    await settle(tester);
    expectOne(inSidebar('packing-list.md'));
    expectOne(inSidebar('drafts'));

    final read = <(String, bool)>[];
    BridgePasted line(String text, BridgeTextStyle style) => BridgePasted(
      kind: .paragraph,
      paragraph: BridgeParagraph(
        indent: 0,
        id: '',
        style: style,
        runs: [BridgeRun(text: text, marks: const [])],
      ),
      language: '',
      text: '',
    );
    SectionMarkdown.read = (text, ours) {
      read.add((text, ours));
      if (!text.startsWith('# ')) {
        return [line(text, .paragraph)];
      }
      return [
        line(text.substring(2), .heading1),
        BridgePasted(
          kind: .code,
          paragraph: BridgeParagraph(
            indent: 0,
            id: '',
            style: .paragraph,
            runs: const [],
          ),
          language: 'sh',
          text: 'zip bag',
        ),
      ];
    };
    await tester.tap(inSidebar('packing-list.md'));
    await settle(tester);
    expect(read, [('# Packing list', true)], reason: 'read as Markdown');
    expectNone(inSource(find.text('# Packing list')));
    expectOne(inSource(find.text('Packing list', findRichText: true)));
    expectOne(inSource(find.text('zip bag', findRichText: true)));
    expect(kit.workspace.open.value?.inside, 'packing-list.md');

    await tester.tap(
      inside(find.byKey(const Key('source-header')), find.text('docs')),
    );
    await settle(tester);
    await tester.tap(find.byKey(const ValueKey('source entry drafts')));
    await settle(tester);
    await tester.tap(find.byKey(const ValueKey('source entry idea.md')));
    await settle(tester);
    expectOne(inSource(find.text('Later', findRichText: true)));
  });

  testWidgets('an unfolded folder Source lists the files that appear while it '
      'stays open', (tester) async {
    const path = '/Users/benni/docs';
    SourcePlatform.pick = ({bool multiple = false}) async => [path];
    await kit.show(tester, const [TextPart('October')]);
    kit.fake.sourceFolders[(path, '')] = [entry('packing-list.md')];
    await addFrom(tester, 'add file source');
    await tester.tap(inSidebar('docs'));
    await settle(tester);
    await tester.tap(find.byKey(const Key('source disclosure')).first);
    await settle(tester);
    expectOne(inSidebar('packing-list.md'));
    expectNone(inSidebar('receipt.md'));

    final source = kit.fake.sourceList.values.single.single.id;
    kit.fake.sourceFolders[(source, '')] = [
      entry('packing-list.md'),
      entry('receipt.md'),
    ];
    changed.add(null);
    await tester.pump(const Duration(milliseconds: 300));
    await settle(tester);
    expectOne(inSidebar('receipt.md'));
    expect(watched, contains(path));
  });

  testWidgets('a missing file offers to choose another or to remove the '
      'Source, and any other file opens in its default app', (tester) async {
    const path = '/Users/benni/Documents/gone.csv';
    SourcePlatform.pick = ({bool multiple = false}) async => [path];
    SourcePlatform.pick = ({bool multiple = false}) async => [path];
    final opened = <List<String>>[];
    SourceOpener.run = (program, arguments) async {
      opened.add(arguments);
      return ProcessResult(0, 0, '', '');
    };
    await kit.show(tester, const [TextPart('October')]);
    await addFrom(tester, 'add file source');
    await tester.tap(inSidebar('gone.csv'));
    await settle(tester);
    expectOne(find.byKey(const Key('source missing')));

    final source = kit.fake.sourceList.values.single.single.id;
    const moved = '/Users/benni/Documents/schema.sql';
    SourcePlatform.pick = ({bool multiple = false}) async => [moved];
    SourcePlatform.pick = ({bool multiple = false}) async => [moved];
    kit.fake.sourceFiles[(source, '')] = BridgeSourceFile(
      read: .read,
      name: 'schema.sql',
      path: moved,
      size: .from(12),
      shown: .other,
      columns: const [],
      rows: const [],
    );
    await tester.tap(find.text('Choose file…'));
    await settle(tester);
    expect(kit.fake.located.single, (source, moved));
    expect(watched.last, moved);
    await tester.tap(find.text('Open in default app'));
    await settle(tester);
    expect(opened.last, [moved]);

    for (final answer in ['Cancel', 'Remove Source']) {
      expect(kit.fake.sourceList.values.single, isNot(isEmpty));
      await tester.tap(find.byKey(const Key('source actions')));
      await settle(tester);
      await tester.tap(find.text('Remove Source…'));
      await settle(tester);
      await tester.tap(find.text(answer).last);
      await settle(tester);
    }
    expect(kit.fake.sourceList.values.single, isEmpty);
    expectNone(inSidebar('gone.csv'));
  });

  testWidgets('a Source deleted for good keeps its place under its Page and in '
      'its Chart, says so and can only be removed', (tester) async {
    const source = 'bank';
    const says = 'This Source was deleted for good';
    await kit.show(tester, const [
      ChartPart(
        BridgeChartSetup(kind: .bar, source: source, value: .count),
        [],
      ),
    ]);
    kit.fake.sourceList[kit.fake.areas.single.id] = [
      const BridgeSource(
        id: source,
        name: '',
        kind: .file,
        protected: false,
        gone: true,
      ),
    ];
    await kit.fake.moveSource(sourceId: source, parent: kit.page);
    await settle(tester);
    expectOne(find.text(says));
    expectNone(inSidebar(says));
    expect(kit.workspace.sources(kit.fake.areas.single.id).value, isEmpty);
    await tester.tap(find.byKey(const Key('disclosure')).first);
    await settle(tester);
    await tester.tap(inSidebar(says));
    await settle(tester);
    expect(kit.workspace.open.value?.source, isNull);

    await tester.tap(inSidebar(says), buttons: kSecondaryButton);
    await settle(tester);
    await tester.tap(find.text('Remove Source'));
    await settle(tester);
    expect(kit.fake.sourceList.values.single, isEmpty);
    expectNone(find.text(says));
  });

  testWidgets('a long PDF renders only the pages near the view', (
    tester,
  ) async {
    const path = '/Users/benni/Documents/long.pdf';
    SourcePlatform.pick = ({bool multiple = false}) async => [path];
    SourcePlatform.pick = ({bool multiple = false}) async => [path];
    await kit.show(tester, const [TextPart('October')]);
    final image = await pixel(tester);
    final rendered = <int>[];
    PdfPages.opener = (_) async =>
        PdfPages(.filled(100, const Size(595, 842)), (index, width) async {
          rendered.add(index);
          return image.clone();
        }, () async {});
    kit.fake.sourceFiles[(path, '')] = pdfFile(
      path,
      .fromList('%PDF-1.4 long'.codeUnits),
    );
    await addFrom(tester, 'add file source');
    await tester.tap(inSidebar('long.pdf'));
    await settle(tester);
    await settle(tester);

    expect(rendered, contains(0));
    expect(rendered.length, lessThan(10));
  });
}
