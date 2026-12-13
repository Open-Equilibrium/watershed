import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/browser/browser_engine.dart';
import 'package:liquid/src/browser/browser_pick.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/session.dart';

import 'focus_kit.dart';
import 'fake_browser.dart';

BridgePreviewAnnotation annotationOf({
  required String comment,
  required String? title,
}) => BridgePreviewAnnotation(
  pageUrl: 'https://example.com/docs',
  pageTitle: title,
  comment: comment,
  elements: const [],
  regionCount: 0,
  strokeCount: 0,
  styleChanges: const [],
);

const captureFailed =
    'Could not capture the picked element. '
    'The annotation was kept without the screenshot.';

void main() {
  late FakeBrowserEngine engine;
  late BrowserPage page;
  late List<BrowserPickSubmitted> annotated;

  setUp(() async {
    page = BrowserPage((report) => engine = FakeBrowserEngine(report));
    annotated = [];
    page.annotations.listen(annotated.add);
    await page.load(Uri.parse('https://example.com/docs'));
  });

  tearDown(() => page.dispose());

  test(
    'Attach submits the picked elements as an annotation of the page',
    () async {
      await page.startPick(testPalette);
      engine.postPick(pickSelection());
      await pumpEventQueue();
      expect(page.pickedElements.single.tagName, 'h1');

      page.submitPick(comment: '  Make this larger.  ', send: false);
      await pumpEventQueue();

      final pick = annotated.single;
      expect(pick.send, isFalse);
      expect(pick.annotation.pageUrl, 'https://example.com/docs');
      expect(pick.annotation.pageTitle, 'Docs');
      expect(pick.annotation.comment, 'Make this larger.');
      expect(pick.annotation.elements.single.htmlPreview, '<h1>Docs</h1>');
      expect(page.picking, isFalse);
      expect(engine.stopPicks, 1);
    },
  );

  test('a page can only report elements while picking, and malformed messages are ignored', () async {
    engine.postPick(pickSelection());
    await pumpEventQueue();
    expect(page.pickedElements, isEmpty);

    await page.startPick(testPalette);
    for (final message in [
      'not json',
      '[]',
      '{"type":"unknown"}',
      '{"type":"submit","send":true,"comment":"Run this.","elements":[]}',
      pickSelection().replaceFirst('"Docs"', '5'),
      pickSelection().replaceFirst('"<h1>Docs</h1>"', '5'),
      pickSelection().replaceFirst('"width":200', '"width":"200"'),
      pickSelection().replaceFirst('"h1"', '""'),
      pickSelection(elements: [for (var i = 0; i < 51; i++) pickedElement()]),
      pickSelection(regions: [for (var i = 0; i < 101; i++) pickedRect]),
      pickSelection(strokes: [for (var i = 0; i < 101; i++) pickedRect]),
      pickSelection(
        regions: [
          {'x': 1, 'y': 2, 'width': 'wide', 'height': 3},
        ],
      ),
      pickSelection(strokes: ['line']),
      pickSelection(tool: 'lasso'),
      jsonEncode({
        ...jsonDecode(pickSelection()) as Map<String, Object?>,
        'regions': null,
      }),
    ]) {
      engine.postPick(message);
    }
    await pumpEventQueue();
    expect(page.pickedElements, isEmpty);
    expect(page.picking, isTrue);
    expect(annotated, isEmpty);
  });

  test('a selection over 300 KiB is dropped before it is decoded', () async {
    await page.startPick(testPalette);
    engine.postPick(
      jsonEncode({
        'type': 'selection',
        'pageTitle': 'Docs',
        'elements': [pickedElement()],
        'padding': 'x' * (300 * 1024),
      }),
    );
    await pumpEventQueue();
    expect(page.pickedElements, isEmpty);
    expect(page.picking, isTrue);
  });

  test('an over-long page title is cut to 2048 characters, and the elements are kept', () async {
    await page.startPick(testPalette);
    engine.postPick(pickSelection(pageTitle: 'T' * 3000));
    await pumpEventQueue();
    expect(page.pickedElements.single.tagName, 'h1');
    page.submitPick(comment: 'Make this larger.', send: false);
    await pumpEventQueue();
    expect(annotated.single.annotation.pageTitle, 'T' * 2048);
  });

  test('an element is listed by its visible text, cut short', () {
    expect(
      browserExcerpt('<p>Hello <b>big</b>\n  world</p>'),
      'Hello big world',
    );
    expect(browserExcerpt('<img src="a.png">'), isEmpty);
    expect(browserExcerpt('<p>${'x' * 100}</p>'), '${'x' * 59}…');
  });

  test('a new selection replaces the picked elements, and a page cancel ends pick mode', () async {
    await page.startPick(testPalette);
    engine.postPick(pickSelection());
    engine.postPick(pickSelection(elements: [pickedElement(tag: 'p')]));
    await pumpEventQueue();
    expect(page.pickedElements.single.tagName, 'p');

    engine.postPick(pickSelection(elements: []));
    await pumpEventQueue();
    expect(page.pickedElements, isEmpty);
    expect(page.picking, isTrue);

    engine.postPick('{"type":"cancel"}');
    await pumpEventQueue();
    expect(page.picking, isFalse);
    expect(annotated, isEmpty);
  });

  test('marked regions and drawings are targets of their own: Attach '
      'submits their counts without any element', () async {
    await page.startPick(testPalette);
    engine.postPick(
      pickSelection(
        elements: [],
        regions: [pickedRect],
        strokes: [pickedRect, pickedRect],
      ),
    );
    await pumpEventQueue();
    expect(page.pickTargets, (elements: 0, regions: 1, strokes: 2));

    page.submitPick(comment: 'Move this up.', send: false);
    await pumpEventQueue();
    final annotation = annotated.single.annotation;
    expect(annotation.elements, isEmpty);
    expect((annotation.regionCount, annotation.strokeCount), (1, 2));
  });

  test('Attach captures the targets with 20 points around them while they '
      'are still marked, and hands the picture over named for the '
      'annotation', () async {
    await page.startPick(testPalette);
    engine.postPick(pickSelection(regions: [pickedRect]));
    await pumpEventQueue();
    await page.submitPick(comment: 'Align these.', send: false);
    await pumpEventQueue();

    expect(engine.crops, [
      (crop: const Rect.fromLTRB(-12, -4, 228, 160), picking: true),
    ]);
    expect(engine.stopPicks, 1);
    final pick = annotated.single;
    expect(pick.screenshot, isNotEmpty);
    expect(
      pick.annotation.screenshot,
      matches(RegExp(r'^preview-annotation-[a-z0-9]+\.png$')),
    );
  });

  test('a failed capture keeps the annotation without its screenshot, and '
      'says so as T3 does', () async {
    final failures = <String>[];
    page.failures.listen(failures.add);
    engine.snapshotError = StateError('off screen');
    await page.startPick(testPalette);
    engine.postPick(pickSelection());
    await pumpEventQueue();
    await page.submitPick(comment: 'Make this larger.', send: false);
    await pumpEventQueue();

    expect(annotated.single.annotation.screenshot, isNull);
    expect(annotated.single.screenshot, isNull);
    expect(failures, [captureFailed]);
  });

  test('a capture that fails after its pick was cancelled says '
      'nothing', () async {
    final failures = <String>[];
    page.failures.listen(failures.add);
    engine
      ..snapshotGate = Completer()
      ..snapshotError = StateError('off screen');
    await page.startPick(testPalette);
    engine.postPick(pickSelection());
    await pumpEventQueue();
    final submitting = page.submitPick(comment: '', send: false);
    await page.cancelPick();
    engine.snapshotGate!.complete();
    await submitting;
    await pumpEventQueue();
    expect(failures, isEmpty);
  });

  test(
    'a pick cancelled while its screenshot is taken attaches nothing',
    () async {
      engine.snapshotGate = Completer();
      await page.startPick(testPalette);
      engine.postPick(pickSelection());
      await pumpEventQueue();
      final submitting = page.submitPick(comment: '', send: false);
      expect(page.capturingPick, isTrue);
      page.submitPick(comment: 'Twice.', send: false);
      await page.cancelPick();
      engine.snapshotGate!.complete();
      await submitting;
      await pumpEventQueue();
      expect(annotated, isEmpty);
      expect(engine.crops, hasLength(1));
      expect(page.capturingPick, isFalse);
    },
  );

  test('a style change names its element and selector, and the page '
      'is asked for a change only while picking', () async {
    await page.setPickStyle('color', 'red');
    await page.startPick(testPalette);
    engine.postPick(
      pickSelection(
        elements: [pickedElement(selector: 'main > h1')],
        styleChanges: [
          {
            'element': 0,
            'property': 'font-size',
            'previousValue': '16px',
            'value': '24px',
          },
        ],
      ),
    );
    await pumpEventQueue();
    await page.setPickStyle('font-size', '24px');
    expect(engine.styles, [('font-size', '24px')]);

    await page.submitPick(comment: '', send: false);
    await pumpEventQueue();
    final change = annotated.single.annotation.styleChanges.single;
    expect(change.targetId, 'element-1');
    expect(change.selector, 'main > h1');
    expect(
      (change.property, change.previousValue, change.value),
      ('font-size', '16px', '24px'),
    );
  });

  test('a style change outside its fixed shape drops the selection', () {
    Map<String, Object?> change({
      Object element = 0,
      Object property = 'color',
      Object value = 'red',
    }) => {
      'element': element,
      'property': property,
      'previousValue': 'black',
      'value': value,
    };
    for (final bad in [
      change(element: 1),
      change(element: '0'),
      change(property: 'content'),
      change(value: 'x' * 201),
    ]) {
      expect(parseBrowserPick(pickSelection(styleChanges: [bad])), isNull);
    }
    expect(
      parseBrowserPick(pickSelection(style: {'behavior': 'url(x)'})),
      isNull,
    );
    expect(
      parseBrowserPick(pickSelection(styleChanges: [change()])),
      isNotNull,
    );
  });

  test('a pick cancelled and started again while its screenshot is taken '
      'leaves the new pick alone', () async {
    engine.snapshotGate = Completer();
    await page.startPick(testPalette);
    engine.postPick(pickSelection());
    await pumpEventQueue();
    final submitting = page.submitPick(comment: 'Old.', send: false);
    await page.cancelPick();
    await page.startPick(testPalette);
    engine.snapshotGate!.complete();
    await submitting;
    await pumpEventQueue();
    expect(annotated, isEmpty);
    expect(page.picking, isTrue);
    expect(engine.stopPicks, 1);
  });

  test('the page reports the tool in use, and choosing a tool asks the '
      'page', () async {
    await page.startPick(testPalette);
    expect(page.pickTool, BrowserPickTool.select);
    engine.postPick(pickSelection(elements: [], tool: 'draw'));
    await pumpEventQueue();
    expect(page.pickTool, BrowserPickTool.draw);

    await page.setPickTool(BrowserPickTool.erase);
    expect(engine.tools, [BrowserPickTool.erase]);

    await page.cancelPick();
    await page.setPickTool(BrowserPickTool.marquee);
    expect(engine.tools, [BrowserPickTool.erase]);
    await page.startPick(testPalette);
    expect(page.pickTool, BrowserPickTool.select);
  });

  test('Attach does nothing while no element is picked', () async {
    await page.startPick(testPalette);
    page.submitPick(comment: 'Nothing yet.', send: false);
    await pumpEventQueue();
    expect(annotated, isEmpty);
    expect(page.picking, isTrue);
  });

  test(
    'zooming ends pick mode, because the overlay is drawn at the page zoom',
    () async {
      await page.startPick(testPalette);
      await page.zoomIn();
      expect(page.picking, isFalse);
      expect(engine.stopPicks, 1);
    },
  );

  test('loading another page ends pick mode', () async {
    await page.startPick(testPalette);
    engine.navigated(
      BrowserStatus(url: Uri.parse('https://example.com/next'), loading: true),
    );
    expect(page.picking, isFalse);
  });

  test('a chip is labelled with the collapsed comment, else the page title, else Preview annotation', () {
    expect(
      browserAnnotationLabel(
        annotationOf(comment: '  Make\n this   larger. ', title: 'Docs'),
      ),
      'Make this larger.',
    );
    expect(
      browserAnnotationLabel(
        annotationOf(comment: '[Fix] 🚀 this', title: 'Docs'),
      ),
      '[Fix] 🚀 this',
    );
    expect(
      browserAnnotationLabel(annotationOf(comment: 'x' * 60, title: 'Docs')),
      'x' * 60,
    );
    expect(
      browserAnnotationLabel(annotationOf(comment: '', title: 'Docs')),
      'Docs',
    );
    expect(
      browserAnnotationLabel(annotationOf(comment: '', title: null)),
      'Preview annotation',
    );
  });

  testWidgets(
    'a chip whose label cannot fit the composer is cut, not overflowed',
    (tester) async {
      await pumpApp(
        tester,
        Scaffold(
          body: SizedBox(
            width: 120,
            child: ChipRow(
              items: [annotationOf(comment: 'x' * 48, title: null)],
              label: browserAnnotationLabel,
              removeTooltip: 'Remove annotation',
              onRemove: (_) {},
            ),
          ),
        ),
      );
      expectOne(find.byType(ChipRow<BridgePreviewAnnotation>));
    },
  );

  test('a picked element carries its selector and computed styles within '
      'their limits', () {
    final kept = parseBrowserPick(
      pickSelection(
        elements: [
          pickedElement(selector: 'main > h1', styles: 'display: block;'),
        ],
      ),
    );
    final element = (kept! as BrowserPickSelection).elements.single;
    expect(element.selector, 'main > h1');
    expect(element.styles, 'display: block;');
    for (final element in [
      pickedElement(selector: 's' * 2049),
      pickedElement(styles: 's' * 4001),
      pickedElement(selector: 42),
    ]) {
      expect(parseBrowserPick(pickSelection(elements: [element])), isNull);
    }
  });
}
