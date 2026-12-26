import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/reveal_file.dart';
import 'package:liquid/src/rust/api/chart.dart';
import 'package:liquid/src/workspace/pdf_pages.dart';
import 'package:liquid/src/workspace/source_page.dart';
import 'package:liquid/src/workspace/source_table.dart';
import 'package:liquid/src/workspace/workspace_state.dart';
import 'package:liquid/src/agent/sidebar.dart';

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
  late StreamController<void> changed;

  final kit = CoreKit();
  final watched = <String>[];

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
    changed = StreamController<void>.broadcast();
    watched.clear();
    SourcePlatform.watch = (path) {
      watched.add(path);
      return changed.stream;
    };
  });

  tearDown(() async {
    await changed.close();
    SystemOpener.run = Process.run;
  });

  testWidgets('a CSV Source added from the area’s + opens as a table, '
      'follows its file and feeds a Chart on a Page', (tester) async {
    await kit.show(tester, const [TextPart('October')]);
    write('bank-export.csv', 'Date,Amount\n2026-11-01,-84.20\n');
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

    write(
      'bank-export.csv',
      'Date,Amount\n2026-11-01,-84.20\n2026-11-02,-950.00\n',
    );
    changed.add(null);
    await tester.pump(const Duration(milliseconds: 300));
    await settle(tester);
    expectOne(inSource(find.text('-950.00')));

    await tester.tap(find.text('Use in a Block…'));
    await settle(tester);
    await tester.tap(find.byKey(ValueKey('use in ${kit.page}')));
    await settle(tester);
    final setChart = kit.applied(.setChart).last;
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

  testWidgets('a CSV Source with many columns keeps them readable and scrolls '
      'sideways, while its header stays in view', (tester) async {
    await kit.show(tester, const [TextPart('October')]);
    final names = [for (var at = 1; at <= 20; at++) 'Column $at'];
    write('wide.csv', '${names.join(',')}\n${names.join(',')}\n');
    await addFrom(tester, 'add file source');
    await tester.tap(inSidebar('wide.csv'));
    await settle(tester);

    double at(String name) =>
        tester.getTopLeft(inSource(find.text(name)).first).dx;
    final page = tester.getRect(find.byType(SourcePage));
    final caption = find.byKey(const Key('source caption'));
    final captionAt = tester.getTopLeft(caption);
    expect(at('Column 2') - at('Column 1'), greaterThanOrEqualTo(120));
    expect(at('Column 20'), greaterThan(page.right));

    await tester.drag(
      inSource(find.text('Column 2')).first,
      const Offset(-4000, 0),
      kind: .trackpad,
    );
    await settle(tester);
    expect(at('Column 20'), lessThan(page.right));
    expect(tester.getTopLeft(caption), captionAt);
  });

  testWidgets('a wide CSV Source scrolls by the bar at the edge of its page', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('October')]);
    final names = [for (var at = 1; at <= 20; at++) 'Column $at'].join(',');
    write('wide.csv', [for (var row = 0; row < 90; row++) names].join('\n'));
    await addFrom(tester, 'add file source');
    await tester.tap(inSidebar('wide.csv'));
    await settle(tester);

    final caption = find.byKey(const Key('source caption'));
    expectOne(caption);
    await dragScrollbar(tester, tester.getRect(find.byType(SourceTable)));
    expectNone(caption);
  }, variant: TargetPlatformVariant.only(.linux));

  testWidgets('a folder Source unfolds in the Explorer, and its files open in '
      'the same view with the breadcrumb leading back', (tester) async {
    await kit.show(tester, const [TextPart('October')]);
    write('docs/drafts/idea.md', 'Later');
    write('docs/packing-list.md', '# Packing list\n```sh\nzip bag\n```');
    choose('docs');
    final reading = kit.core.holds['sources'] = Completer<void>();
    await addFrom(tester, 'add file source');
    kit.core.holds.clear();
    reading.complete();
    await settle(tester);
    await tester.tap(inSidebar('docs'));
    await settle(tester);
    expectOne(inSource(find.byKey(const Key('source listing'))));

    await tester.tap(find.byKey(const Key('source disclosure')).first);
    await settle(tester);
    expectOne(inSidebar('packing-list.md'));
    expectOne(inSidebar('drafts'));

    await tabTo(tester, pressedBy(inSidebar('docs')));
    await key(tester, .arrowLeft);
    await settle(tester);
    expectNone(inSidebar('packing-list.md'));
    await key(tester, .arrowRight);
    await settle(tester);

    await tester.tap(inSidebar('packing-list.md'));
    await settle(tester);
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
    await kit.show(tester, const [TextPart('October')]);
    write('docs/packing-list.md', '');
    final path = choose('docs');
    await addFrom(tester, 'add file source');
    await tester.tap(inSidebar('docs'));
    await settle(tester);
    await tester.tap(find.byKey(const Key('source disclosure')).first);
    await settle(tester);
    expectOne(inSidebar('packing-list.md'));
    expectNone(inSidebar('receipt.md'));

    write('docs/receipt.md', '');
    changed.add(null);
    await tester.pump(const Duration(milliseconds: 300));
    await settle(tester);
    expectOne(inSidebar('receipt.md'));
    expect(watched, contains(path));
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
    expectOne(find.byKey(const Key('source missing')));

    final moved = write('schema.sql', 'select 1;');
    await tester.tap(find.text('Choose file…'));
    await settle(tester);
    expect(kit.core.called('locate_source').single['path'], moved);
    expect(watched.last, moved);
    await tester.tap(find.text('Open in default app'));
    await settle(tester);
    expect(opened.last, [moved]);

    for (final answer in ['Cancel', 'Remove Source']) {
      expect(kit.core.sourcesOf(area()), isNot(isEmpty));
      await tester.tap(find.byKey(const Key('source actions')));
      await settle(tester);
      await tester.tap(find.text('Remove Source…'));
      await settle(tester);
      await tester.tap(find.text(answer).last);
      await settle(tester);
    }
    expect(kit.core.sourcesOf(area()), isEmpty);
    expectNone(inSidebar('gone.csv'));
  });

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
    expectOne(
      find.text(
        'The Source this Chart shows was deleted for good. '
        'Choose other data.',
      ),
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
    await tester.tap(find.text('Remove Source'));
    await settle(tester);
    expect(kit.core.sourcesOf(area()), isEmpty);
    expectNone(find.text(says));
  });

  testWidgets('a long PDF renders only the pages near the view', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('October')]);
    final image = await pixel(tester);
    final rendered = <int>[];
    PdfPages.opener = (_) async =>
        PdfPages(.filled(100, const Size(595, 842)), (index, width) async {
          rendered.add(index);
          return image.clone();
        }, () async {});
    write('long.pdf', '%PDF-1.4 long');
    await addFrom(tester, 'add file source');
    await tester.tap(inSidebar('long.pdf'));
    await settle(tester);
    await settle(tester);

    expect(rendered, contains(0));
    expect(rendered.length, lessThan(10));
  });
}
