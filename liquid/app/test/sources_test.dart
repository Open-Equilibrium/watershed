import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/reveal_file.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/rust/api/chart.dart';
import 'package:liquid/src/workspace/explorer.dart';
import 'package:liquid/src/workspace/source_page.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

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

Finder inSidebar(String text) => inside(find.byType(Sidebar), find.text(text));

Finder inSource(Finder finder) => inside(find.byType(SourcePage), finder);

Future<void> settle(WidgetTester tester) async {
  await tester.pumpAndSettle();
  await tester.pumpAndSettle();
}

Future<void> addFrom(WidgetTester tester, String key) async {
  await areaMenu(tester);
  await tester.tap(find.byKey(const Key('add source')));
  await settle(tester);
  await tester.tap(find.byKey(Key(key)));
  await settle(tester);
}

void main() {
  late StreamController<String> changed;

  final kit = CoreKit();

  String area() => kit.core.areas.single.id;

  String choose(String name) {
    final path = kit.core.path(name);
    SourcePlatform.pick = ({bool multiple = false}) async => [path];
    return path;
  }

  String write(String name, String text) {
    kit.core.file(name, utf8.encode(text));
    return choose(name);
  }

  setUp(() {
    changed = StreamController<String>.broadcast();
    SourcePlatform.watchFolder = (_) => changed.stream;
  });

  tearDown(() async {
    await changed.close();
    SystemOpener.run = Process.run;
  });

  testWidgets('a long text file builds only the lines in view', (tester) async {
    await kit.show(tester, const []);
    final text = [for (var at = 0; at < 9000; at++) 'number $at'].join('\n');
    write('long.txt', text);
    await addFrom(tester, 'add file source');
    await tester.tap(inSidebar('long.txt'));
    await settle(tester);
    expectOne(inSource(find.text('number 1')));
    kit.core.failures['source_path'] = 'locked';
    await tap(tester, find.text('Reload'));
    await kit.workspace.read(query(.tables));
    await settle(tester);
    expectOne(inSource(find.byType(WarningNotice)));
    expectOne(inSource(find.text('number 1')));
    kit.core.failures.clear();
    await tap(tester, find.text('Reload'));
    expectNone(inSource(find.byType(WarningNotice)));

    final built = inSource(find.textContaining('number '));
    expect(built.evaluate().length, lessThan(300));
    final region = tester.state<SelectableRegionState>(
      inSource(find.byType(SelectableRegion)),
    );
    await tester.tap(inSource(find.text('number 1')));
    await tester.pump();
    region.selectAll(.keyboard);
    await tester.pump();
    Future<String?> copy() => copied(tester, () async {
      region.contextMenuButtonItems
          .firstWhere((item) => item.type == .copy)
          .onPressed!();
    });
    final selection = await copy();
    expect(selection?.length, text.length);
    expect(selection, text);
    final line = inSource(find.text('number 1'));
    await tester.longPressAt(tester.getTopLeft(line) + const Offset(4, 6));
    await tester.pump();
    expect(await copy(), 'number');
  });

  testWidgets('a CSV Source added from the area’s + opens as a table, '
      'follows its file and feeds a Chart on a Page', (tester) async {
    await kit.show(tester, const [TextPart('October')]);
    write('bank-export.csv', 'Date,Amount\n2026-11-01,-84.20\n');
    await addFrom(tester, 'add file source');
    await tester.tap(inSidebar('bank-export.csv'));
    await settle(tester);

    expectOne(inSidebar('bank-export.csv'));
    final field = inSource(find.byKey(const Key('source name')));
    await tester.tap(field);
    await tester.pump();
    final focus = tester.widget<TextField>(field).focusNode!;
    expect(focus.hasFocus, isTrue);
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pump();
    expect(focus.hasFocus, isFalse);
    expectNone(inSource(find.text('REWE')));
    expectOne(inSource(find.text('-84.20')));
    expect(
      tester.widget<Text>(find.byKey(const Key('source caption'))).data,
      contains('1 row'),
    );

    changed.add(
      write(
        'bank-export.csv',
        'Date,Amount\n2026-11-01,-84.20\n2026-11-02,-950.00\n',
      ),
    );
    await tester.pump(const Duration(milliseconds: 300));
    await settle(tester);
    expectOne(inSource(find.text('-950.00')));

    kit.core.refuseKinds = {.setChart};
    await tester.tap(find.text('Use in a Block…'));
    await settle(tester);
    await tester.tap(find.byKey(ValueKey('use in ${kit.page}')));
    await settle(tester);
    kit.core.refuseKinds.clear();
    await tap(tester, inSource(find.text('Retry')));
    expect(kit.applied(.addChartBlock), hasLength(1));
    final setChart = kit.applied(.setChart).single;
    final source = kit.core.sourcesOf(area()).single.id;
    final columns = kit.core
        .now((bridge) => bridge.sourceFile(sourceId: source, inside: ''))
        .columns;
    expect(
      (setChart.page, setChart.chart?.source, setChart.chart?.group),
      (kit.page, source, columns.first.id),
    );
    expect(setChart.chart?.value, BridgeChartValue.sum);
    expect(kit.workspace.open.value?.page, kit.page);
  });

  testWidgets('a folder Source unfolds in the Explorer, and its files open in '
      'the same view with the breadcrumb leading back', (tester) async {
    await kit.show(tester, const [TextPart('October')]);
    write('docs/drafts/idea.md', 'Later');
    write('docs/packing-list.md', '# Packing list\n```sh\nzip bag\n```');
    final pick = SourcePlatform.pickFolder;
    addTearDown(() => SourcePlatform.pickFolder = pick);
    SourcePlatform.pickFolder = () async => kit.core.path('docs');
    final reading = kit.core.holds['sources'] = Completer<void>();
    if (Platform.isMacOS) choose('docs');
    await addFrom(
      tester,
      Platform.isMacOS ? 'add file source' : 'add folder source',
    );
    kit.core.holds.clear();
    reading.complete();
    await settle(tester);
    await tester.tap(inSidebar('docs'));
    await settle(tester);
    expectOne(inSource(find.byKey(const Key('source listing'))));

    final entry = kit.core.sourcesOf(area()).single;
    final folder = await kit.workspace.workspace.sourceFolder(
      sourceId: entry.id,
      inside: '',
    );
    kit.core.answers['source_folder'] = BridgeFolder(
      read: .unreadable,
      entries: folder.entries,
      ignored: folder.ignored,
    );
    await tap(tester, find.text('Reload'));
    expectOne(inSource(find.byType(WarningNotice)));
    expectOne(inSource(find.text('packing-list.md')));
    kit.core.answers.clear();
    await tap(tester, find.text('Reload'));
    expectNone(inSource(find.byType(WarningNotice)));

    await tester.tap(find.byKey(const Key('source disclosure')).first);
    await settle(tester);
    expectOne(inSidebar('packing-list.md'));
    expectOne(inSidebar('drafts'));
    changed.add(write('docs/receipt.md', ''));
    await tester.pump(const Duration(milliseconds: 300));
    await settle(tester);
    expectOne(inSidebar('receipt.md'));

    await tester.binding.setSurfaceSize(const Size(640, 480));
    await settle(tester);
    expectNone(inSidebar('docs'));
    write('docs/ticket.md', '');
    await tester.binding.setSurfaceSize(const Size(1400, 900));
    await settle(tester);
    expectOne(inSidebar('ticket.md'));

    await tester.tap(inSidebar('packing-list.md'));
    await settle(tester);
    expectNone(inSource(find.text('# Packing list')));
    expectOne(inSource(find.text('Packing list', findRichText: true)));
    expectOne(inSource(find.text('zip bag', findRichText: true)));
    expect(kit.workspace.open.value?.inside, 'packing-list.md');

    await tester.tap(inside(keyed('source-header'), find.text('docs')));
    await settle(tester);
    await tester.tap(find.byKey(const ValueKey('source entry drafts')));
    await settle(tester);
    await tester.tap(find.byKey(const ValueKey('source entry idea.md')));
    await settle(tester);
    expectOne(inSource(find.text('Later', findRichText: true)));
  });

  testWidgets('Files lists the ones opened last first and forgets those of a '
      'removed Source, and one row names what is ignored', (tester) async {
    await kit.show(tester, const [TextPart('October')]);
    write('docs/.gitignore', 'dist/\n.env\n');
    write('docs/.env', 'TOKEN');
    write('docs/dist/app.js', '');
    write('docs/Text/Tone.md', 'Calm');
    write('docs/Logo.svg', '');
    choose('docs');
    await addFrom(tester, 'add file source');
    write('Prices.csv', 'Name,Price\nTea,3\n');
    await addFrom(tester, 'add file source');
    kit.workspace.open.value = OpenPage(area(), kit.page);
    await settle(tester);

    await tester.tap(find.byKey(const Key('source disclosure')).first);
    await settle(tester);
    await tester.tap(inSidebar('2 ignored'));
    await settle(tester);
    expectOne(find.text('Ignored by .gitignore'));
    expectOne(find.text('.env'));
    final shown = <List<String>>[];
    SystemOpener.run = (program, arguments) async {
      shown.add(arguments);
      return ProcessResult(0, 0, '', '');
    };
    await tester.tap(find.text(revealLabel));
    await answer(tester, 'The folder', () => shown.isNotEmpty);
    expect(shown.single.last, contains('docs'));
    await tester.tap(find.text('Close'));
    await settle(tester);

    List<String> files() => [
      for (final label in tester.widgetList<Text>(
        inside(
          find.byType(Explorer),
          find.textContaining(RegExp(r'\.(csv|svg|md|js)$')),
        ),
      ))
        label.data!,
    ];
    await tester.tap(inSidebar('Files'));
    await settle(tester);
    expect(files(), ['Logo.svg', 'Prices.csv', 'Tone.md']);
    expectOne(inSidebar('docs › Text'));

    for (final name in ['Prices.csv', 'Tone.md']) {
      await tester.tap(inSidebar(name));
      await settle(tester);
    }
    expectOne(inSource(find.text('Calm', findRichText: true)));
    expect(files().first, 'Logo.svg');
    await tester.tap(inSidebar('Files'));
    await settle(tester);
    await tester.tap(inSidebar('Files'));
    await settle(tester);
    expect(files(), ['Tone.md', 'Prices.csv', 'Logo.svg']);

    String? kept() =>
        kit.core.now((bridge) => bridge.remembered(key: 'recent files'));
    final docs = kit.core
        .sourcesOf(area())
        .singleWhere((source) => source.name == 'docs');
    expect(kept(), contains(docs.id));
    await kit.workspace.removeSource(docs.id);
    await settle(tester);
    expect(files(), ['Prices.csv']);
    expect(kept(), allOf(contains('[['), isNot(contains(docs.id))));
  });

  testWidgets('a missing file offers to choose another or to remove the '
      'Source, and any other file opens in its default app', (tester) async {
    final opened = <List<String>>[];
    SystemOpener.run = (program, arguments) async {
      opened.add(arguments);
      return ProcessResult(0, 0, '', '');
    };
    await kit.show(tester, const [TextPart('October')]);
    final gone = write('gone.csv', 'Date\n');
    await addFrom(tester, 'add file source');
    File(gone).deleteSync();
    await tester.tap(inSidebar('gone.csv'));
    await settle(tester);
    if (!Platform.isWindows) {
      Link(gone).createSync(gone);
      await tap(tester, find.text('Reload'));
      expectNone(find.byKey(const Key('source missing')));
      expectOne(inSource(find.byType(WarningNotice)));
      Link(gone).deleteSync();
      await tap(tester, find.text('Reload'));
      expectNone(inSource(find.byType(WarningNotice)));
    }
    expectOne(find.byKey(const Key('source missing')));

    final moved = write('schema.sql', 'select 1;');
    await tester.tap(find.text('Choose file…'));
    await settle(tester);
    expect(kit.core.called('locate_source').single['path'], moved);
    final reads = kit.core.called('source_file').length;
    changed.add(moved);
    await tester.pump(const Duration(milliseconds: 300));
    await settle(tester);
    expect(kit.core.called('source_file'), hasLength(greaterThan(reads)));
    expectOne(
      inSource(find.text('Liquid shows no preview for this kind of file.')),
    );
    await tester.tap(find.text('Open in default app'));
    await settle(tester);
    expect(opened.last, [moved]);

    expect(kit.core.sourcesOf(area()), isNot(isEmpty));
    await tester.tap(find.byKey(const Key('source actions')));
    await settle(tester);
    await tester.tap(find.text('Move to Trash'));
    await settle(tester);
    expect(kit.core.sourcesOf(area()), isEmpty);
    expectNone(inSidebar('gone.csv'));
  });

  testWidgets(
    'a file too large or no longer a file explains why it has no preview',
    (tester) async {
      await kit.show(tester, const [TextPart('October')]);
      final file = File(write('notes.txt', ''));
      file.openSync(mode: FileMode.write)
        ..truncateSync(50 * 1024 * 1024 + 1)
        ..closeSync();
      await addFrom(tester, 'add file source');
      await tester.tap(inSidebar('notes.txt'));
      await settle(tester);
      expectOne(inSource(find.text('Liquid reads at most 50 MiB of a file.')));
      file.deleteSync();
      Directory(file.path).createSync();
      changed.add(file.path);
      await tester.pump(const Duration(milliseconds: 300));
      await settle(tester);
      expectOne(inSource(find.text('Liquid can’t read this file as text.')));
    },
  );

  testWidgets('a Source deleted for good keeps its place under its Page and in '
      'its Chart, says so and can only be removed', (tester) async {
    const says = 'This Source was deleted for good';
    await kit.show(tester, const [
      ChartPart(BridgeChartSetup(kind: .bar, value: .count)),
    ]);
    final source = kit.core.addSource('bank.csv', utf8.encode('Amount\n1\n'));
    kit.core.now(
      (bridge) => bridge.moveSource(sourceId: source, parent: kit.page),
    );
    kit.change(
      mutation(
        .setChart,
        page: kit.page,
        block: kit.blockAt(0),
        chart: BridgeChartSetup(kind: .bar, source: source, value: .count),
      ),
    );
    await kit.workspace.apply(mutation(.deletePage, page: kit.page));
    kit.core.now((bridge) => bridge.purge(source: source));
    await kit.workspace.undo();
    await settle(tester);
    kit.workspace.open.value = OpenPage(area(), kit.page);
    await settle(tester);
    expectText(
      'The Source this Chart shows was deleted for good. '
      'Choose other data.',
    );
    expectNone(find.text(says));
    expect(kit.workspace.sources(area()).value, isEmpty);
    await tester.tap(find.byKey(const Key('disclosure')).first);
    await settle(tester);
    await tester.tap(inSidebar(says));
    await settle(tester);
    expect(kit.workspace.open.value?.source, isNull);

    await tester.tap(inSidebar(says), buttons: kSecondaryButton);
    await settle(tester);
    await tester.tap(find.text('Delete'));
    await settle(tester);
    expect(kit.core.sourcesOf(area()), isEmpty);
    expectNone(find.text(says));
  });
}
