import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/browser_tab.dart';
import 'package:liquid/src/browser/browser_engine.dart';
import 'package:liquid/src/browser/browser_pick.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/workspace/document_find.dart';

import 'fake_backend.dart';
import 'fake_browser.dart';
import 'focus_kit.dart';

void main() {
  late FakeBrowserEngine engine;
  late BrowserPage page;
  late List<String> errors;
  late List<Uri> opened;
  late List<BrowserPickSubmitted> annotated;

  Future<void> show(
    WidgetTester tester, {
    bool remote = false,
    FakeSession? relay,
    bool motion = false,
    Widget? beside,
  }) async {
    await tester.binding.setSurfaceSize(const Size(900, 600));
    errors = [];
    opened = [];
    annotated = [];
    page = BrowserPage((report) => engine = FakeBrowserEngine(report));
    await pumpApp(
      tester,
      Scaffold(
        body: Column(
          children: [
            Expanded(
              child: BrowserTab(
                page: page,
                remote: remote,
                relay: relay,
                onError: errors.add,
                onOpenInBrowser: opened.add,
                onAnnotate: annotated.add,
              ),
            ),
            ?beside,
          ],
        ),
      ),
      motion: motion,
    );
  }

  String zoomLabel(WidgetTester tester) =>
      tester.widget<Text>(find.byKey(const Key('zoom percent'))).data!;

  Future<void> openMenu(WidgetTester tester) =>
      tap(tester, find.byKey(const Key('browser menu')));

  Future<void> sendCommand(
    WidgetTester tester,
    LogicalKeyboardKey key, {
    bool shift = false,
  }) async {
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    if (shift) await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyEvent(key);
    if (shift) await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pumpAndSettle();
  }

  RotationTransition refreshGlyph(WidgetTester tester) =>
      tester.widget<RotationTransition>(
        find.descendant(
          of: find.byKey(const Key('browser refresh')),
          matching: find.byType(RotationTransition),
        ),
      );

  Future<void> typeAddress(WidgetTester tester, String text) async {
    await tap(tester, find.byKey(const Key('browser address')));
    await tester.enterText(find.byKey(const Key('browser address')), text);
    await tester.testTextInput.receiveAction(TextInputAction.go);
    await tester.pumpAndSettle();
  }

  testWidgets('the Annotate button starts and stops pick mode', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    final annotate = find.byKey(const Key('browser annotate'));
    expect(
      tester.widget<LiquidIconButton>(annotate).tooltip,
      'Annotate elements',
    );
    await tap(tester, annotate);
    expect(engine.picks, hasLength(1));
    expect(tester.widget<LiquidIconButton>(annotate).on, isTrue);
    expect(
      tester.widget<LiquidIconButton>(annotate).tooltip,
      'Cancel annotation (Esc)',
    );
    await tap(tester, annotate);
    expect(engine.stopPicks, 1);
    expect(tester.widget<LiquidIconButton>(annotate).on, isFalse);
  });

  testWidgets('Escape cancels pick mode, in the Browser and from the page', (
    tester,
  ) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    final annotate = find.byKey(const Key('browser annotate'));
    await tap(tester, annotate);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(engine.stopPicks, 1);
    expect(tester.widget<LiquidIconButton>(annotate).on, isFalse);
    await tap(tester, annotate);
    engine.postPick('{"type":"cancel"}');
    await tester.pumpAndSettle();
    expect(tester.widget<LiquidIconButton>(annotate).on, isFalse);
  });

  testWidgets(
    'a picked element opens a comment box, and Enter attaches the comment',
    (tester) async {
      await show(tester);
      await typeAddress(tester, 'example.com');
      await tap(tester, find.byKey(const Key('browser annotate')));
      final comment = find.byKey(const Key('browser annotation comment'));
      expect(comment, findsNothing);
      engine.postPick(pickSelection());
      await tester.pumpAndSettle();
      expect(comment, findsOneWidget);
      await tester.enterText(comment, 'Make this larger.');
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(annotated.single.annotation.comment, 'Make this larger.');
      expect(annotated.single.send, isFalse);
      expect(comment, findsNothing);
    },
  );

  testWidgets('the comment box takes focus when the first element is picked', (
    tester,
  ) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await tap(tester, find.byKey(const Key('browser annotate')));
    engine.postPick(pickSelection());
    await tester.pumpAndSettle();
    final field = tester.widget<EditableText>(
      find.descendant(
        of: find.byKey(const Key('browser annotation comment')),
        matching: find.byType(EditableText),
      ),
    );
    expect(field.focusNode.hasFocus, isTrue);
  });

  testWidgets('Cmd-Enter in the comment box sends the annotation at once', (
    tester,
  ) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await tap(tester, find.byKey(const Key('browser annotate')));
    engine.postPick(pickSelection());
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const Key('browser annotation comment')),
      'Make this larger.',
    );
    await sendCommand(tester, LogicalKeyboardKey.enter);
    expect(annotated.single.annotation.comment, 'Make this larger.');
    expect(annotated.single.send, isTrue);
  });

  testWidgets('the Send button sends the annotation at once', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await tap(tester, find.byKey(const Key('browser annotate')));
    engine.postPick(pickSelection());
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('browser annotation send')));
    expect(annotated.single.send, isTrue);
    expect(engine.stopPicks, 1);
  });

  testWidgets('Escape in the comment box cancels pick mode', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await tap(tester, find.byKey(const Key('browser annotate')));
    engine.postPick(pickSelection());
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const Key('browser annotation comment')),
      'Not this.',
    );
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(engine.stopPicks, 1);
    expect(annotated, isEmpty);
    expect(find.byKey(const Key('browser annotation comment')), findsNothing);
  });

  testWidgets('leaving the Browser ends pick mode', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await tap(tester, find.byKey(const Key('browser annotate')));
    await tester.pumpWidget(const SizedBox());
    await tester.pumpAndSettle();
    expect(engine.stopPicks, 1);
  });

  testWidgets('a refused address is a notice and loads nothing', (
    tester,
  ) async {
    await show(tester);
    await typeAddress(tester, 'javascript:alert(1)');
    expect(engine.loads, isEmpty);
    expect(errors, hasLength(1));
  });

  testWidgets('switching to another thread closes the relay of the first', (
    tester,
  ) async {
    final first = FakeSession();
    final second = FakeSession(id: 'thread-2');
    await show(tester, remote: true, relay: first);
    await typeAddress(tester, 'localhost:3000');
    final other = BrowserPage((report) => FakeBrowserEngine(report));
    await pumpApp(
      tester,
      Scaffold(
        body: BrowserTab(
          page: other,
          remote: true,
          relay: second,
          onError: errors.add,
          onOpenInBrowser: opened.add,
          onAnnotate: annotated.add,
        ),
      ),
    );
    expect(first.calls, ['preview open 3000', 'preview close']);
    expect(second.calls, isEmpty);
  });

  testWidgets('a loopback page reopens its thread relay before it loads again, '
      'when the thread is returned to and on Refresh', (tester) async {
    final first = FakeSession();
    await show(tester, remote: true, relay: first);
    await typeAddress(tester, 'localhost:3000');
    final other = BrowserPage((report) => FakeBrowserEngine(report));
    await pumpApp(
      tester,
      Scaffold(
        body: BrowserTab(
          page: other,
          remote: true,
          relay: FakeSession(id: 'thread-2'),
          onError: errors.add,
          onOpenInBrowser: opened.add,
          onAnnotate: annotated.add,
        ),
      ),
    );
    final back = FakeSession();
    await pumpApp(
      tester,
      Scaffold(
        body: BrowserTab(
          page: page,
          remote: true,
          relay: back,
          onError: errors.add,
          onOpenInBrowser: opened.add,
          onAnnotate: annotated.add,
        ),
      ),
    );
    expect(back.calls, ['preview open 3000']);
    expect(engine.loads, hasLength(2));

    engine.navigated(BrowserStatus(url: Uri.parse('http://localhost:3000')));
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('browser refresh')));
    expect(back.calls, ['preview open 3000', 'preview open 3000']);
    expect(engine.loads, hasLength(3));
  });

  testWidgets('while a page loads, Refresh becomes Stop under a progress line, '
      'and Stop ends the load', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    expectOne(find.byTooltip('Stop'));
    expectOne(find.byKey(const Key('browser progress')));
    await tap(tester, find.byKey(const Key('browser refresh')));
    expect(engine.stops, 1);
    engine.navigated(BrowserStatus(url: Uri.parse('https://example.com')));
    await tester.pumpAndSettle();
    expectOne(find.byTooltip('Refresh'));
    expectNone(find.byKey(const Key('browser progress')));
  });

  testWidgets('Stop before a page answers keeps the address it was asked for', (
    tester,
  ) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await tap(tester, find.byKey(const Key('browser refresh')));
    engine.navigated(const BrowserStatus());
    await tester.pumpAndSettle();
    expect(page.status.url, Uri.parse('https://example.com'));
    expect(
      tester
          .widget<LiquidIconButton>(find.byKey(const Key('browser refresh')))
          .onPressed,
      isNotNull,
    );
  });

  testWidgets('while a page loads, the refresh glyph turns', (tester) async {
    await show(tester, motion: true);
    await page.load(Uri.parse('https://example.com'));
    await tester.pump();
    final start = refreshGlyph(tester).turns.value;
    await tester.pump(const Duration(milliseconds: 300));
    expect(refreshGlyph(tester).turns.value, isNot(start));
  });

  testWidgets('under reduced motion the refresh glyph and the progress line '
      'hold still while a page loads', (tester) async {
    await show(tester);
    await page.load(Uri.parse('https://example.com'));
    await tester.pump();
    final start = refreshGlyph(tester).turns.value;
    await tester.pump(const Duration(milliseconds: 300));
    expect(refreshGlyph(tester).turns.value, start);
    expect(
      tester
          .widget<LinearProgressIndicator>(
            find.byKey(const Key('browser progress')),
          )
          .value,
      0.9,
    );
  });

  testWidgets('Back and Forward work only with history, and Refresh reloads '
      'the page', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await tap(tester, find.byKey(const Key('browser back')));
    expect(engine.backs, 0);

    engine.navigated(
      BrowserStatus(url: Uri.parse('https://example.com'), canGoBack: true),
    );
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('browser back')));
    expect(engine.backs, 1);
    await tap(tester, find.byKey(const Key('browser forward')));
    expect(engine.forwards, 0);
    await tap(tester, find.byKey(const Key('browser refresh')));
    expect(engine.reloads, 1);
  });

  testWidgets('the … menu zooms one T3 step at a time, and Reset zoom returns '
      'to 100%', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await openMenu(tester);
    await tap(tester, find.byTooltip('Zoom in'));
    await tap(tester, find.byTooltip('Zoom in'));
    expect(zoomLabel(tester), '125%');
    await tap(tester, find.byTooltip('Zoom out'));
    await tap(tester, find.byTooltip('Zoom out'));
    await tap(tester, find.byTooltip('Zoom out'));
    expect(zoomLabel(tester), '90%');
    expect(engine.zooms, [1.1, 1.25, 1.1, 1.0, 0.9]);
    await tap(tester, find.byTooltip('Reset zoom'));
    expect(zoomLabel(tester), '100%');
    expect(engine.zooms.last, 1.0);
  });

  testWidgets('zoom stops at 25% and 500%', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await openMenu(tester);
    for (var press = 0; press < 9; press++) {
      await tap(tester, find.byTooltip('Zoom out'));
    }
    expect(zoomLabel(tester), '25%');
    for (var press = 0; press < 20; press++) {
      await tap(tester, find.byTooltip('Zoom in'));
    }
    expect(zoomLabel(tester), '500%');
  });

  testWidgets(
    '⌘=, ⌘- and ⌘0 zoom the page only while focus is in the Browser',
    (tester) async {
      await show(tester, beside: const TextField(key: Key('outside field')));
      await typeAddress(tester, 'example.com');
      await tap(tester, find.byKey(const Key('outside field')));
      await sendCommand(tester, LogicalKeyboardKey.equal);
      expect(engine.zooms, isEmpty);

      await tap(tester, find.byKey(const Key('browser address')));
      await sendCommand(tester, LogicalKeyboardKey.equal);
      expect(engine.zooms, [1.1]);
      await sendCommand(tester, LogicalKeyboardKey.minus);
      expect(engine.zooms, [1.1, 1.0]);
      await sendCommand(tester, LogicalKeyboardKey.equal);
      await sendCommand(tester, LogicalKeyboardKey.digit0);
      expect(engine.zooms.last, 1.0);
    },
  );

  testWidgets('a zoom change shows its percent for 1.5 seconds', (
    tester,
  ) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await openMenu(tester);
    await tap(tester, find.byTooltip('Zoom in'));
    expect(
      tester
          .widget<Text>(
            find.descendant(
              of: find.byKey(const Key('zoom indicator')),
              matching: find.byType(Text),
            ),
          )
          .data,
      '110%',
    );
    await tester.pump(const Duration(milliseconds: 1500));
    await tester.pumpAndSettle();
    expectNone(find.byKey(const Key('zoom indicator')));
  });

  testWidgets('a page keeps its zoom when it finishes loading', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await openMenu(tester);
    await tap(tester, find.byTooltip('Zoom in'));
    engine.navigated(BrowserStatus(url: Uri.parse('https://example.com')));
    await tester.pumpAndSettle();
    expect(engine.zooms, [1.1, 1.1]);
  });

  testWidgets('each thread keeps its own zoom', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await openMenu(tester);
    await tap(tester, find.byTooltip('Zoom in'));
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();

    final other = BrowserPage((report) => FakeBrowserEngine(report));
    await pumpApp(
      tester,
      Scaffold(
        body: BrowserTab(
          page: other,
          remote: false,
          onError: errors.add,
          onOpenInBrowser: opened.add,
          onAnnotate: annotated.add,
        ),
      ),
    );
    expectNone(find.byKey(const Key('zoom indicator')));
    await openMenu(tester);
    expect(zoomLabel(tester), '100%');
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();

    await pumpApp(
      tester,
      Scaffold(
        body: BrowserTab(
          page: page,
          remote: false,
          onError: errors.add,
          onOpenInBrowser: opened.add,
          onAnnotate: annotated.add,
        ),
      ),
    );
    await openMenu(tester);
    expect(zoomLabel(tester), '110%');
  });

  Finder findField() => find.descendant(
    of: find.byType(DocumentFind),
    matching: find.byType(TextField),
  );

  Future<void> openFind(WidgetTester tester) async {
    await openMenu(tester);
    await tap(tester, find.byKey(const Key('browser find')));
  }

  Future<void> findFor(WidgetTester tester, String query) async {
    await tester.enterText(findField(), query);
    await tester.pumpAndSettle();
  }

  LiquidIconButton stepButton(WidgetTester tester, String key) =>
      tester.widget<LiquidIconButton>(find.byKey(Key(key)));

  testWidgets('Find on page in the … menu opens a bar that shows the current '
      'match of the total', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    engine.matchCount = 3;
    await openFind(tester);
    await findFor(tester, 'needle');
    expectOne(find.byType(DocumentFind));
    expectOne(find.text('1/3'));
    expect(engine.finds, [('needle', BrowserFindStep.fresh)]);
  });

  testWidgets('Enter steps to the next match and Shift+Enter to the previous '
      'one', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    engine.matchCount = 3;
    await openFind(tester);
    await findFor(tester, 'needle');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expectOne(find.text('2/3'));
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.pumpAndSettle();
    expectOne(find.text('1/3'));
  });

  testWidgets(
    'a query without a match reads 0/0 and its step buttons are off',
    (tester) async {
      await show(tester);
      await typeAddress(tester, 'example.com');
      await openFind(tester);
      await findFor(tester, 'nothing');
      expectOne(find.text('0/0'));
      expect(stepButton(tester, 'document find next').onPressed, isNull);
      expect(stepButton(tester, 'document find previous').onPressed, isNull);
    },
  );

  testWidgets('Escape closes the find bar and clears its match', (
    tester,
  ) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    engine.matchCount = 2;
    await openFind(tester);
    await findFor(tester, 'needle');
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expectNone(find.byType(DocumentFind));
    expect(engine.clears, 1);
  });

  testWidgets('switching to another thread closes the find bar and clears its '
      'match', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    engine.matchCount = 2;
    await openFind(tester);
    await findFor(tester, 'needle');
    final other = BrowserPage((report) => FakeBrowserEngine(report));
    await pumpApp(
      tester,
      Scaffold(
        body: BrowserTab(
          page: other,
          remote: false,
          onError: errors.add,
          onOpenInBrowser: opened.add,
          onAnnotate: annotated.add,
        ),
      ),
    );
    expectNone(find.byType(DocumentFind));
    expect(engine.clears, 1);
  });

  testWidgets(
    'leaving the Browser tab closes the find bar and clears its match',
    (tester) async {
      await show(tester);
      await typeAddress(tester, 'example.com');
      engine.matchCount = 2;
      await openFind(tester);
      await findFor(tester, 'needle');
      await pumpApp(tester, const Scaffold(body: SizedBox()));
      expect(engine.clears, 1);
    },
  );

  testWidgets('⌘F opens the find bar only while focus is in the Browser', (
    tester,
  ) async {
    await show(tester, beside: const TextField(key: Key('outside field')));
    await typeAddress(tester, 'example.com');
    await tap(tester, find.byKey(const Key('outside field')));
    await sendCommand(tester, LogicalKeyboardKey.keyF);
    expectNone(find.byType(DocumentFind));
    await tap(tester, find.byKey(const Key('browser address')));
    await sendCommand(tester, LogicalKeyboardKey.keyF);
    expectOne(find.byType(DocumentFind));
  });

  testWidgets('⌘F does nothing before a page loads', (tester) async {
    await show(tester);
    await tap(tester, find.byKey(const Key('browser address')));
    await sendCommand(tester, LogicalKeyboardKey.keyF);
    expectNone(find.byType(DocumentFind));
  });

  testWidgets('a count with no match is shown in the danger colour', (
    tester,
  ) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await openFind(tester);
    await findFor(tester, 'nothing');
    expect(
      tester.widget<Text>(find.text('0/0')).style?.color,
      tester.element(find.byType(DocumentFind)).ws.danger,
    );
  });

  testWidgets('the page can zoom and find from its own keys, and any other '
      'message it posts does nothing', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    engine.postFromPage('zoom-in');
    await tester.pumpAndSettle();
    expect(engine.zooms, [1.1]);
    engine.postFromPage('find');
    await tester.pumpAndSettle();
    expectOne(find.byType(DocumentFind));
    for (final message in [
      'zoom-in ',
      'load https://example.com/other',
      'javascript:alert(1)',
    ]) {
      engine.postFromPage(message);
    }
    await tester.pumpAndSettle();
    expect(engine.zooms, [1.1]);
    expect(engine.loads, hasLength(1));
  });

  testWidgets(
    '⌘F again while the bar is open focuses it and selects its query',
    (tester) async {
      await show(tester);
      await typeAddress(tester, 'example.com');
      engine.matchCount = 2;
      await openFind(tester);
      await findFor(tester, 'needle');
      await tap(tester, find.byKey(const Key('browser address')));
      await sendCommand(tester, LogicalKeyboardKey.keyF);
      final field = tester.widget<EditableText>(
        find.descendant(of: findField(), matching: find.byType(EditableText)),
      );
      expect(field.focusNode.hasFocus, isTrue);
      expect(
        field.controller.selection,
        const TextSelection(baseOffset: 0, extentOffset: 6),
      );
    },
  );

  Future<void> showDeviceToolbar(WidgetTester tester) async {
    await openMenu(tester);
    await tap(tester, find.text('Show device toolbar'));
  }

  Size pageSize(WidgetTester tester) =>
      tester.getSize(find.byKey(const Key('browser view')));

  String fieldText(WidgetTester tester, String key) => tester
      .widget<EditableText>(
        find.descendant(
          of: find.byKey(Key(key)),
          matching: find.byType(EditableText),
        ),
      )
      .controller
      .text;

  testWidgets('the … menu shows T3\'s device toolbar, which sizes the page to '
      'the panel, and hides it again', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await showDeviceToolbar(tester);
    expectOne(find.byKey(const Key('browser device toolbar')));
    expect(pageSize(tester), const Size(880, 514));
    await openMenu(tester);
    await tap(tester, find.text('Hide device toolbar'));
    expectNone(find.byKey(const Key('browser device toolbar')));
    expect(pageSize(tester), const Size(900, 562));
  });

  testWidgets(
    'with the device toolbar on, the comment box sits beside the picked element at the page\'s size',
    (tester) async {
      await show(tester);
      await typeAddress(tester, 'example.com');
      await showDeviceToolbar(tester);
      await tap(tester, find.byKey(const Key('device preset')));
      await tap(tester, find.text('iPhone 12 Pro'));
      await tap(tester, find.byKey(const Key('browser annotate')));
      engine.postPick(
        pickSelection(
          elements: [
            pickedElement(rect: {'x': 40, 'y': 60, 'width': 120, 'height': 40}),
          ],
        ),
      );
      await tester.pumpAndSettle();
      final view = tester.getRect(find.byKey(const Key('browser view')));
      final scale = view.width / 390;
      final element = Rect.fromLTWH(
        view.left + 40 * scale,
        view.top + 60 * scale,
        120 * scale,
        40 * scale,
      );
      final box = tester.getRect(
        find.byKey(const Key('browser annotation box')),
      );
      expect(box.left, closeTo(element.right + 8, 0.5));
      expect(box.top, closeTo(element.top, 0.5));
    },
  );

  testWidgets('a preset larger than the panel is shown at its size and '
      'scrolls, instead of scaling', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await showDeviceToolbar(tester);
    await tap(tester, find.byKey(const Key('device preset')));
    await tap(tester, find.text('iPad Pro'));
    final before = tester.getRect(find.byKey(const Key('browser view')));
    expect(before.size, const Size(1024, 1366));
    await tester.dragFrom(const Offset(800, 450), const Offset(0, -200));
    await tester.pumpAndSettle();
    final scrolled = tester.getRect(find.byKey(const Key('browser view')));
    expect(before.top - scrolled.top, closeTo(200, 20));
    expect(scrolled.size, before.size);
  });

  testWidgets('the comment box follows a device frame that scrolls', (
    tester,
  ) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await showDeviceToolbar(tester);
    await tap(tester, find.byKey(const Key('device preset')));
    await tap(tester, find.text('iPad Pro'));
    await tap(tester, find.byKey(const Key('browser annotate')));
    engine.postPick(
      pickSelection(
        elements: [
          pickedElement(rect: {'x': 40, 'y': 300, 'width': 120, 'height': 40}),
        ],
      ),
    );
    await tester.pumpAndSettle();
    final pageBefore = tester.getTopLeft(find.byKey(const Key('browser view')));
    final before = tester.getTopLeft(
      find.byKey(const Key('browser annotation box')),
    );
    await tester.dragFrom(const Offset(800, 450), const Offset(0, -100));
    await tester.pumpAndSettle();
    final pageAfter = tester.getTopLeft(find.byKey(const Key('browser view')));
    final after = tester.getTopLeft(
      find.byKey(const Key('browser annotation box')),
    );
    expect(pageBefore.dy - pageAfter.dy, greaterThan(50));
    expect(before.dy - after.dy, closeTo(pageBefore.dy - pageAfter.dy, 0.5));
    expect(after.dx, closeTo(before.dx, 0.5));
  });

  testWidgets('the resize handles stay on the frame edges while it scrolls', (
    tester,
  ) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await showDeviceToolbar(tester);
    await tap(tester, find.byKey(const Key('device preset')));
    await tap(tester, find.text('iPad Pro'));
    final before = tester.getRect(find.byKey(const Key('browser view')));
    await tester.dragFrom(const Offset(800, 450), const Offset(-150, 0));
    await tester.pumpAndSettle();
    final page = tester.getRect(find.byKey(const Key('browser view')));
    expect(page.left, lessThan(before.left));
    expect(
      tester.getRect(find.byKey(const Key('viewport resize east rail'))).left,
      closeTo(page.right, 0.5),
    );
  });

  testWidgets('a west drag on a frame larger than the panel moves its west '
      'edge with the pointer, and back, and keeps the east edge in place', (
    tester,
  ) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await showDeviceToolbar(tester);
    await tap(tester, find.byKey(const Key('device preset')));
    await tap(tester, find.text('iPad Pro'));
    final before = tester.getRect(find.byKey(const Key('browser view')));
    final west = tester.getRect(
      find.byKey(const Key('viewport resize west rail')),
    );
    await tester.dragFrom(Offset(west.center.dx, 300), const Offset(60, 0));
    await tester.pumpAndSettle();
    final inward = tester.getRect(find.byKey(const Key('browser view')));
    expect(inward.left - before.left, closeTo(60, 0.5));
    expect(inward.right, closeTo(before.right, 0.5));
    final back = tester.getRect(
      find.byKey(const Key('viewport resize west rail')),
    );
    await tester.dragFrom(Offset(back.center.dx, 300), const Offset(-60, 0));
    await tester.pumpAndSettle();
    final outward = tester.getRect(find.byKey(const Key('browser view')));
    expect(outward.left, closeTo(before.left, 0.5));
    expect(outward.right, closeTo(before.right, 0.5));
  });

  testWidgets('a device preset lays the page out at its size, and Responsive '
      'keeps that size', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await showDeviceToolbar(tester);
    await tap(tester, find.byKey(const Key('device preset')));
    await tap(tester, find.text('iPhone SE'));
    expect(pageSize(tester), const Size(375, 667));
    expect(tester.getRect(find.byKey(const Key('browser view'))).height, 667);
    await tap(tester, find.byKey(const Key('device preset')));
    await tap(tester, find.text('Responsive'));
    expect(pageSize(tester), const Size(375, 667));
    expectOne(find.text('Responsive'));
  });

  testWidgets('a typed width and height size the page on Enter, and a size out '
      'of range is refused', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await showDeviceToolbar(tester);
    await tap(tester, find.byKey(const Key('viewport width')));
    await tester.enterText(find.byKey(const Key('viewport width')), '800');
    await tap(tester, find.byKey(const Key('viewport height')));
    await tester.enterText(find.byKey(const Key('viewport height')), '600');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(pageSize(tester), const Size(800, 600));

    await tap(tester, find.byKey(const Key('viewport width')));
    await tester.enterText(find.byKey(const Key('viewport width')), '100');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(pageSize(tester), const Size(800, 600));
    expect(fieldText(tester, 'viewport width'), '800');
  });

  testWidgets('leaving the size fields applies a typed size', (tester) async {
    await show(tester, beside: const TextField(key: Key('outside field')));
    await typeAddress(tester, 'example.com');
    await showDeviceToolbar(tester);
    await tap(tester, find.byKey(const Key('viewport width')));
    await tester.enterText(find.byKey(const Key('viewport width')), '700');
    await tap(tester, find.byKey(const Key('viewport height')));
    await tester.enterText(find.byKey(const Key('viewport height')), '600');
    await tap(tester, find.byKey(const Key('outside field')));
    expect(pageSize(tester), const Size(700, 600));
  });

  testWidgets(
    'Rotate swaps the page\'s width and height and keeps its preset',
    (tester) async {
      await show(tester);
      await typeAddress(tester, 'example.com');
      await showDeviceToolbar(tester);
      await tap(tester, find.byKey(const Key('device preset')));
      await tap(tester, find.text('iPhone SE'));
      await tap(tester, find.byTooltip('Rotate viewport'));
      expect(pageSize(tester), const Size(667, 375));
      expectOne(find.text('iPhone SE'));
    },
  );

  testWidgets('the device toolbar\'s Close button hides it', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await showDeviceToolbar(tester);
    await tap(tester, find.byTooltip('Close device toolbar'));
    expectNone(find.byKey(const Key('browser device toolbar')));
    expect(pageSize(tester), const Size(900, 562));
  });

  testWidgets('each thread keeps its own device toolbar', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await showDeviceToolbar(tester);
    final other = BrowserPage((report) => FakeBrowserEngine(report));
    await pumpApp(
      tester,
      Scaffold(
        body: BrowserTab(
          page: other,
          remote: false,
          onError: errors.add,
          onOpenInBrowser: opened.add,
          onAnnotate: annotated.add,
        ),
      ),
    );
    expectNone(find.byKey(const Key('browser device toolbar')));
    await pumpApp(
      tester,
      Scaffold(
        body: BrowserTab(
          page: page,
          remote: false,
          onError: errors.add,
          onOpenInBrowser: opened.add,
          onAnnotate: annotated.add,
        ),
      ),
    );
    expectOne(find.byKey(const Key('browser device toolbar')));
  });

  Future<void> typeField(WidgetTester tester, String key, String text) async {
    await tap(tester, find.byKey(Key(key)));
    await tester.enterText(find.byKey(Key(key)), text);
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
  }

  Future<void> showSized(
    WidgetTester tester,
    String width,
    String height,
  ) async {
    await typeAddress(tester, 'example.com');
    await showDeviceToolbar(tester);
    await typeField(tester, 'viewport width', width);
    await typeField(tester, 'viewport height', height);
  }

  testWidgets(
    'the aspect-ratio lock keeps the ratio when a typed width changes '
    'the height',
    (tester) async {
      await show(tester);
      await showSized(tester, '800', '600');
      await tap(tester, find.byTooltip('Lock aspect ratio'));
      await typeField(tester, 'viewport width', '400');
      expect(fieldText(tester, 'viewport height'), '300');
      expect(pageSize(tester), const Size(400, 300));
    },
  );

  testWidgets('Rotate turns the locked ratio with the page', (tester) async {
    await show(tester);
    await showSized(tester, '800', '600');
    await tap(tester, find.byTooltip('Lock aspect ratio'));
    await tap(tester, find.byTooltip('Rotate viewport'));
    await typeField(tester, 'viewport width', '300');
    expect(fieldText(tester, 'viewport height'), '400');
  });

  testWidgets('a preset chosen under the lock locks the preset\'s ratio', (
    tester,
  ) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await showDeviceToolbar(tester);
    await tap(tester, find.byTooltip('Lock aspect ratio'));
    await tap(tester, find.byKey(const Key('device preset')));
    await tap(tester, find.text('iPad Mini'));
    await typeField(tester, 'viewport width', '300');
    expect(fieldText(tester, 'viewport height'), '400');
  });

  testWidgets('hiding the device toolbar releases the lock', (tester) async {
    await show(tester);
    await showSized(tester, '800', '600');
    await tap(tester, find.byTooltip('Lock aspect ratio'));
    await tap(tester, find.byTooltip('Close device toolbar'));
    await showDeviceToolbar(tester);
    expectOne(find.byTooltip('Lock aspect ratio'));
  });

  testWidgets('dragging an edge resizes the page within 240 to 3840 pixels, '
      'and the preset becomes Responsive', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await showDeviceToolbar(tester);
    await tap(tester, find.byKey(const Key('device preset')));
    await tap(tester, find.text('iPhone SE'));
    await tester.drag(
      find.byKey(const Key('viewport resize east')),
      const Offset(3500, 0),
    );
    await tester.pumpAndSettle();
    expect(fieldText(tester, 'viewport width'), '3840');
    expectOne(find.text('Responsive'));
    await tester.drag(
      find.byKey(const Key('viewport resize west')),
      const Offset(5000, 0),
    );
    await tester.pumpAndSettle();
    expect(fieldText(tester, 'viewport width'), '240');
  });

  testWidgets('an arrow key on a focused edge handle steps the page by 10 '
      'pixels, or by 50 with Shift', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await showDeviceToolbar(tester);
    await tabTo(tester, find.byKey(const Key('viewport resize east')));
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await tester.pump();
    expect(fieldText(tester, 'viewport width'), '890');
    expectOne(find.text('890 × 514'));
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowLeft);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.pump();
    expect(fieldText(tester, 'viewport width'), '840');
    expectOne(find.text('840 × 514'));
    await tester.pump(const Duration(milliseconds: 150));
    expectNone(find.text('840 × 514'));
  });

  testWidgets('an arrow key on a focused west handle of a frame larger than '
      'the panel moves the west edge by the step, and the east edge stays', (
    tester,
  ) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await showDeviceToolbar(tester);
    await tap(tester, find.byKey(const Key('device preset')));
    await tap(tester, find.text('iPad Pro'));
    final before = tester.getRect(find.byKey(const Key('browser view')));
    await tabTo(tester, find.byKey(const Key('viewport resize west')));
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await tester.pumpAndSettle();
    final after = tester.getRect(find.byKey(const Key('browser view')));
    expect(after.left - before.left, closeTo(10, 0.5));
    expect(after.right, closeTo(before.right, 0.5));
  });

  testWidgets('a drag under the aspect-ratio lock keeps the ratio', (
    tester,
  ) async {
    await show(tester);
    await showSized(tester, '640', '480');
    await tap(tester, find.byTooltip('Lock aspect ratio'));
    await tester.drag(
      find.byKey(const Key('viewport resize southEast')),
      const Offset(200, 0),
    );
    await tester.pumpAndSettle();
    final width = int.parse(fieldText(tester, 'viewport width'));
    final height = int.parse(fieldText(tester, 'viewport height'));
    expect(width, greaterThan(640));
    expect(width / height, closeTo(4 / 3, 0.01));
  });

  testWidgets('after a drag resizes the page, the comment box still sits '
      'beside the picked element', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await showDeviceToolbar(tester);
    await tap(tester, find.byKey(const Key('browser annotate')));
    engine.postPick(
      pickSelection(
        elements: [
          pickedElement(rect: {'x': 40, 'y': 60, 'width': 120, 'height': 40}),
        ],
      ),
    );
    await tester.pumpAndSettle();
    await tester.drag(
      find.byKey(const Key('viewport resize east')),
      const Offset(200, 0),
    );
    await tester.pumpAndSettle();
    final view = tester.getRect(find.byKey(const Key('browser view')));
    final scale = view.width / 1080;
    final element = Rect.fromLTWH(
      view.left + 40 * scale,
      view.top + 60 * scale,
      120 * scale,
      40 * scale,
    );
    final box = tester.getRect(find.byKey(const Key('browser annotation box')));
    expect(box.left, closeTo(element.right + 8, 0.5));
    expect(box.top, closeTo(element.top, 0.5));
  });

  testWidgets('an inward east drag at the far end of a scrolled frame moves '
      'its east edge with the pointer', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await showDeviceToolbar(tester);
    await tap(tester, find.byKey(const Key('device preset')));
    await tap(tester, find.text('iPad Pro'));
    await tester.dragFrom(const Offset(800, 450), const Offset(-300, 0));
    await tester.pumpAndSettle();
    final before = tester.getRect(find.byKey(const Key('browser view')));
    final east = tester.getRect(
      find.byKey(const Key('viewport resize east rail')),
    );
    await tester.dragFrom(Offset(east.center.dx, 300), const Offset(-60, 0));
    await tester.pumpAndSettle();
    final after = tester.getRect(find.byKey(const Key('browser view')));
    expect(after.right - before.right, closeTo(-60, 0.5));
    expect(after.left, closeTo(before.left, 0.5));
  });

  testWidgets('an inward south drag at the far end of a scrolled frame moves '
      'its south edge with the pointer', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await showDeviceToolbar(tester);
    await tap(tester, find.byKey(const Key('device preset')));
    await tap(tester, find.text('iPad Pro'));
    await tester.dragFrom(const Offset(800, 450), const Offset(0, -1000));
    await tester.pumpAndSettle();
    final before = tester.getRect(find.byKey(const Key('browser view')));
    final south = tester.getRect(
      find.byKey(const Key('viewport resize south rail')),
    );
    await tester.dragFrom(south.center, const Offset(0, -60));
    await tester.pumpAndSettle();
    final after = tester.getRect(find.byKey(const Key('browser view')));
    expect(after.bottom - before.bottom, closeTo(-60, 0.5));
    expect(after.top, closeTo(before.top, 0.5));
  });

  testWidgets('an east drag on a frame larger than the panel moves its east '
      'edge with the pointer', (tester) async {
    await show(tester);
    await showSized(tester, '900', '400');
    await tester.dragFrom(const Offset(800, 300), const Offset(-100, 0));
    await tester.pumpAndSettle();
    final before = tester.getRect(find.byKey(const Key('browser view')));
    final east = tester.getRect(
      find.byKey(const Key('viewport resize east rail')),
    );
    await tester.dragFrom(east.center, const Offset(30, 0));
    await tester.pumpAndSettle();
    final after = tester.getRect(find.byKey(const Key('browser view')));
    expect(after.right - before.right, closeTo(30, 0.5));
    expect(after.left, closeTo(before.left, 0.5));
  });

  Future<void> tabToWithoutSettling(WidgetTester tester, Finder target) async {
    final inside = find.descendant(of: target, matching: find.byType(Focus));
    for (var press = 0; press < 30; press++) {
      final focus = FocusManager.instance.primaryFocus?.context;
      if (focus != null && inside.evaluate().contains(focus)) return;
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pump();
    }
    fail('Tab never reached $target');
  }

  Color? railFill(WidgetTester tester, String edge) =>
      (tester
                  .widget<Container>(
                    find.byKey(Key('viewport resize $edge rail')),
                  )
                  .decoration
              as BoxDecoration)
          .color;

  Color gripColour(WidgetTester tester, String edge) =>
      (tester
                  .widget<DecoratedBox>(
                    find
                        .descendant(
                          of: find.byKey(Key('viewport resize $edge grip')),
                          matching: find.byType(DecoratedBox),
                        )
                        .first,
                  )
                  .decoration
              as BoxDecoration)
          .color!;

  testWidgets('a drag shows the viewport size over the page until it is '
      'released', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await showDeviceToolbar(tester);
    final gesture = await tester.startGesture(
      tester.getCenter(find.byKey(const Key('viewport resize east'))),
    );
    await gesture.moveBy(const Offset(200, 0));
    await tester.pump();
    expectOne(find.text('1080 × 514'));
    await gesture.up();
    await tester.pumpAndSettle();
    expectNone(find.text('1080 × 514'));
  });

  testWidgets('a focused handle fills its rail with a faint tint', (
    tester,
  ) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await showDeviceToolbar(tester);
    expect(railFill(tester, 'east'), isNull);
    await tabToWithoutSettling(
      tester,
      find.byKey(const Key('viewport resize east')),
    );
    await tester.pump();
    expect(
      railFill(tester, 'east'),
      WsPalette.light.text.withValues(alpha: 0.04),
    );
  });

  testWidgets('under reduced motion a focused grip turns its full colour at '
      'once', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await showDeviceToolbar(tester);
    await tabToWithoutSettling(
      tester,
      find.byKey(const Key('viewport resize east')),
    );
    await tester.pump();
    expect(gripColour(tester, 'east'), WsPalette.light.text);
  });

  testWidgets('with motion, a focused grip takes 150 ms to reach its full '
      'colour', (tester) async {
    await show(tester, motion: true);
    engine.navigated(BrowserStatus(url: Uri.parse('https://example.com')));
    await tester.pumpAndSettle();
    await showDeviceToolbar(tester);
    await tabToWithoutSettling(
      tester,
      find.byKey(const Key('viewport resize east')),
    );
    await tester.pump();
    expect(gripColour(tester, 'east'), isNot(WsPalette.light.text));
    await tester.pump(const Duration(milliseconds: 150));
    expect(gripColour(tester, 'east'), WsPalette.light.text);
  });
}
