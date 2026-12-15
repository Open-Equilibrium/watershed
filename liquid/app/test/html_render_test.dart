import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/html_render.dart';
import 'package:liquid/src/rust/api/events.dart';

import 'focus_kit.dart';

const sales = BridgeHtmlRender(
  attachmentId: 'thread-1-abc-html',
  title: 'Sales chart',
  height: 400,
  heights: [
    BridgeRenderHeight(width: 320, height: 900),
    BridgeRenderHeight(width: 728, height: 500),
    BridgeRenderHeight(width: 1000, height: 450),
  ],
);

void main() {
  test('a rendered page starts on the chat surface, in its own head', () {
    final page = htmlWithBackground(
      '<!doctype html><html><head><title>t</title></head><body>b</body></html>',
      '#101010',
    );
    expect(
      page,
      contains(
        '<head><style>html,body{background:#101010}</style><title>t</title>',
      ),
    );
  });

  test('a page whose head start tag is omitted keeps its doctype first', () {
    final page = htmlWithBackground(
      '<!doctype html><html><body>b</body></html>',
      '#101010',
    );
    expect(
      page,
      '<!doctype html><style>html,body{background:#101010}</style>'
      '<html><body>b</body></html>',
    );
  });

  test('the frame fits the page as T3 sizes it', () {
    const plain = BridgeHtmlRender(
      attachmentId: 'a',
      title: 'Plain',
      height: 3000,
      heights: [],
    );
    expect(htmlRenderFrameHeight(plain, 728, null), 2000);
    expect(htmlRenderFrameHeight(sales, 728, null), 400);
    expect(htmlRenderFrameHeight(sales, 700, null), 400);
    expect(htmlRenderFrameHeight(sales, 728, 30), 80);
    expect(htmlRenderFrameHeight(sales, 728, 25000), 20000);
    expect(htmlRenderFrameHeight(sales, 728, 612.2), 613);
  });

  group('HtmlRenderRow', () {
    late List<String> shown;
    late ValueChanged<double> reportHeight;

    Widget view(HtmlRenderPage page) {
      shown.add(page.html);
      reportHeight = page.onHeight;
      return Text(page.html, key: const Key('render page'));
    }

    Future<void> show(
      WidgetTester tester,
      Future<String> Function() load,
    ) async {
      shown = [];
      await pumpApp(
        tester,
        Scaffold(
          body: SingleChildScrollView(
            child: SizedBox(
              width: 728,
              child: HtmlRenderRow(render: sales, load: load, view: view),
            ),
          ),
        ),
      );
    }

    double frameHeight(WidgetTester tester) =>
        tester.getSize(find.byKey(const Key('html render frame'))).height;

    testWidgets(
      'a render shows its page at the measured height, then at the height '
      'the page reports',
      (tester) async {
        final page = Completer<String>();
        await show(tester, () => page.future);
        expect(frameHeight(tester), 400);
        page.complete('<p>Q1</p>');
        await tester.pumpAndSettle();
        expect(shown.last, '<p>Q1</p>');
        reportHeight(640);
        await tester.pumpAndSettle();
        expect(frameHeight(tester), 640);
      },
    );

    testWidgets('a page that cannot be read says so', (tester) async {
      await show(tester, () async => throw StateError('gone'));
      await tester.pumpAndSettle();
      expectOne(find.text('Unable to load Sales chart'));
    });

    testWidgets('Open full screen shows the page with zoom', (tester) async {
      await show(tester, () async => '<p>Q1</p>');
      await tester.pumpAndSettle();
      await tap(tester, find.byTooltip('Open full screen'));
      expectOne(find.text('Sales chart'));
      expectOne(find.text('100%'));
      await tap(tester, find.byTooltip('Zoom in'));
      expectOne(find.text('125%'));
      await tap(tester, find.byTooltip('Reset zoom'));
      expectOne(find.text('100%'));
      final dialogHeight = reportHeight;
      await tap(tester, find.byTooltip('Close'));
      expectNone(find.text('100%'));
      dialogHeight(500);
      await tester.pump();
      expect(tester.takeException(), isNull);
    });
  });
}
