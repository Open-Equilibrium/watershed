import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/browser_address_text.dart';
import 'package:liquid/src/agent/browser_annotation_box.dart';
import 'package:liquid/src/agent/browser_tab.dart';
import 'package:liquid/src/browser/browser_defaults.dart';
import 'package:liquid/src/browser/browser_engine.dart';
import 'package:liquid/src/browser/browser_failure.dart';
import 'package:liquid/src/browser/browser_history.dart';
import 'package:liquid/src/browser/browser_pick.dart';
import 'package:liquid/src/browser/browser_profiles.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/details.dart';
import 'package:liquid/src/theme/icons.dart';
import 'package:liquid/src/workspace/document_find.dart';

import 'fake_backend.dart';
import 'file_clipboard.dart';
import 'fake_browser.dart';
import 'focus_kit.dart';

void main() {
  late FakeBrowserEngine engine;
  late BrowserPage page;
  late List<String> errors;
  late List<Uri> opened;
  late List<BrowserPickSubmitted> annotated;
  late List<String> notes;
  final askedAgain = <String>[];
  late BrowserHistory history;
  late List<String> attached;
  late List<(int, Uri)> captured;
  var floats = 0;
  final servers = ValueNotifier<List<BridgeLocalServer>>(const []);

  BrowserPage newPage() =>
      BrowserPage((report, _) => FakeBrowserEngine(report));

  BrowserTab tabFor(
    BrowserPage shown, {
    bool remote = false,
    FakeSession? relay,
  }) => BrowserTab(
    page: shown,
    remote: remote,
    relay: relay,
    history: history,
    servers: servers,
    onError: errors.add,
    onInfo: notes.add,
    onOpenInBrowser: opened.add,
    onAnnotate: annotated.add,
    saveCapture: (bytes, url) async {
      captured.add((bytes.length, url));
      return '/app/browser-artifacts/browser-screenshot-${url.host}.png';
    },
    onAttach: attached.add,
    onFloat: () => floats++,
    defaults: BrowserDefaults(
      profiles: const BrowserProfiles().withPlain('default', 'huts.example'),
    ),
    onAskAgain: askedAgain.add,
  );

  Future<void> showTab(
    WidgetTester tester,
    BrowserPage shown, {
    bool remote = false,
    FakeSession? relay,
  }) => pumpApp(
    tester,
    Scaffold(
      body: tabFor(shown, remote: remote, relay: relay),
    ),
  );

  Future<void> show(
    WidgetTester tester, {
    bool remote = false,
    FakeSession? relay,
    Widget? beside,
  }) async {
    await tester.binding.setSurfaceSize(const Size(900, 600));
    errors = [];
    notes = [];
    attached = [];
    captured = [];
    opened = [];
    annotated = [];
    history = BrowserHistory();
    servers.value = const [];
    page = BrowserPage((report, _) => engine = FakeBrowserEngine(report));
    await pumpApp(
      tester,
      Scaffold(
        body: Column(
          children: [
            Expanded(
              child: tabFor(page, remote: remote, relay: relay),
            ),
            ?beside,
          ],
        ),
      ),
    );
  }

  String zoomLabel(WidgetTester tester) =>
      tester.widget<Text>(find.byKey(const Key('zoom percent'))).data!;

  String indicatorLabel(WidgetTester tester) => tester
      .widget<Text>(
        find.descendant(
          of: find.byKey(const Key('zoom indicator')),
          matching: find.byType(Text),
        ),
      )
      .data!;

  Future<void> openMenu(WidgetTester tester) =>
      tap(tester, find.byKey(const Key('browser menu')));

  Future<void> sendCommand(
    WidgetTester tester,
    LogicalKeyboardKey key, {
    bool shift = false,
  }) async {
    await tester.sendKeyDownEvent(.metaLeft);
    if (shift) await tester.sendKeyDownEvent(.shiftLeft);
    await tester.sendKeyEvent(key);
    if (shift) await tester.sendKeyUpEvent(.shiftLeft);
    await tester.sendKeyUpEvent(.metaLeft);
    await tester.pumpAndSettle();
  }

  Future<void> typeAddress(WidgetTester tester, String text) async {
    await tap(tester, find.byKey(const Key('browser address')));
    await tester.enterText(find.byKey(const Key('browser address')), text);
    await tester.testTextInput.receiveAction(.go);
    await tester.pumpAndSettle();
  }

  Future<void> choose(WidgetTester tester, String label) async {
    await openMenu(tester);
    await tap(tester, find.text(label));
  }

  Future<void> openExample(
    WidgetTester tester, {
    bool device = false,
    bool annotate = false,
  }) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    if (device) await choose(tester, 'Show device toolbar');
    if (annotate) await tap(tester, find.byKey(const Key('browser annotate')));
  }

  testWidgets('an address without a scheme may fall back to HTTP, also after a '
      'failure, and a near one goes there at once', (tester) async {
    await show(tester);
    await typeAddress(tester, 'huts.example');
    expect(engine.loads.last, Uri.parse('https://huts.example'));
    expect(engine.guesses.last, isTrue);
    engine.navigated(
      BrowserStatus(
        wished: engine.loads.last,
        failure: const BrowserFailure('ERR_INTERNET_DISCONNECTED', 'offline'),
      ),
    );
    await tester.pumpAndSettle();
    await tap(tester, find.text('Reload'));
    expect(engine.loads, hasLength(2));
    expect(engine.guesses.last, isTrue);
    await typeAddress(tester, 'https://huts.example');
    expect(engine.guesses.last, isFalse);
    engine.failed(engine.loads.last, code: -1004);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Reload'));
    expect(engine.loads, hasLength(4));
    expect(engine.guesses.last, isFalse);
    await typeAddress(tester, '192.168.1.20:8123/home');
    expect(engine.loads.last, Uri.parse('http://192.168.1.20:8123/home'));
    expect(engine.guesses.last, isFalse);
    await typeAddress(tester, '192.168.1.20:443');
    expect(engine.loads.last, Uri.parse('https://192.168.1.20'));
    expect(engine.guesses.last, isFalse);
    await typeAddress(tester, 'box.tail1234.ts.net');
    expect(engine.loads.last, Uri.parse('https://box.tail1234.ts.net'));
    expect(engine.guesses.last, isTrue);
    await typeAddress(tester, 'box.tail1234.ts.net:8080');
    expect(engine.loads.last, Uri.parse('http://box.tail1234.ts.net:8080'));
    expect(engine.guesses.last, isFalse);
  });

  testWidgets('Open in system browser opens what the tab shows, or what an '
      'open question is about', (tester) async {
    await show(tester);
    engine.navigated(BrowserStatus(url: Uri.parse('https://a.example/')));
    await tester.pumpAndSettle();
    final button = find.byTooltip('Open in system browser');
    await tap(tester, button);
    engine.ask(
      BrowserDialog(
        kind: .unencrypted,
        host: 'huts.example',
        text: 'Others can read it.',
        title: 'huts.example is not encrypted',
        action: 'Load anyway',
        url: Uri.parse('http://huts.example/in'),
      ),
    );
    await tester.pumpAndSettle();
    await tap(tester, button);
    await tap(tester, find.text('Cancel'));
    await tap(tester, button);
    expect(
      [for (final url in opened) '$url'],
      ['https://a.example/', 'http://huts.example/in', 'https://a.example/'],
    );
  });

  testWidgets('the address field says Not secure for HTTP outside this '
      'computer', (tester) async {
    await show(tester);
    for (final (address, marked) in [
      ('http://huts.example/', true),
      ('http://192.168.1.20/', true),
      ('https://huts.example/', false),
      ('http://localhost:5173/', false),
    ]) {
      engine.navigated(BrowserStatus(url: Uri.parse(address)));
      await tester.pumpAndSettle();
      expect(
        find.text('Not secure'),
        marked ? findsOneWidget : findsNothing,
        reason: address,
      );
    }
  });

  testWidgets('the menu takes the permission of the shown website back', (
    tester,
  ) async {
    await show(tester);
    engine.navigated(BrowserStatus(url: Uri.parse('http://www.huts.example/')));
    await openMenu(tester);
    expectNone(find.textContaining('Ask again for'));
    await key(tester, .escape);
    engine.navigated(BrowserStatus(url: Uri.parse('http://huts.example/')));
    await choose(tester, 'Ask again for huts.example');
    expect(askedAgain, ['huts.example']);
  });

  testWidgets('the … menu hard reloads an open page past the cache, and clears '
      'cookies and the cache without reloading', (tester) async {
    await show(tester);
    await choose(tester, 'Hard reload');
    expect(engine.hardReloads, 0);
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    await typeAddress(tester, 'example.com');
    await choose(tester, 'Hard reload');
    expect((engine.hardReloads, engine.cacheClears), (1, 0));
    await choose(tester, 'Clear cookies');
    await choose(tester, 'Clear cache');
    expect(
      (engine.cookieClears, engine.cacheClears, engine.hardReloads),
      (1, 1, 1),
    );
  });

  testWidgets(
    'Open DevTools opens the inspector, or says where Safari has it',
    (tester) async {
      await openExample(tester);
      await choose(tester, 'Open DevTools');
      expect(engine.inspections, 1);
      expect(notes, isEmpty);
      engine.opensInspector = false;
      await choose(tester, 'Open DevTools');
      expect(notes.single, contains("Safari's Develop menu"));
      engine.inspectError = UnsupportedError('macOS 13.2');
      await choose(tester, 'Open DevTools');
      expect(notes, hasLength(1));
      expect(errors.single, startsWith('Could not open DevTools'));
    },
  );

  bool pageShown() =>
      find.byKey(const Key('browser view')).evaluate().isNotEmpty;

  testWidgets('Open separate preview window moves the page into its own '
      'window once the Browser has let go of it, and Close brings it '
      'back', (tester) async {
    await openExample(tester);
    engine.navigated(
      BrowserStatus(url: Uri.parse('https://example.com'), title: 'Example'),
    );
    final shownWhenAsked = <bool>[];
    engine.onSeparate = (open) => shownWhenAsked.add(pageShown());
    await choose(tester, 'Open separate preview window');
    expect(engine.separates, [(true, 'Example')]);
    expect(shownWhenAsked, [false]);
    expect(pageShown(), isFalse);
    expectOne(find.text('This page is open in a separate preview window.'));

    await openMenu(tester);
    await tap(tester, find.text('Close separate preview window').last);
    expect(engine.separates.last, (false, null));
    expect(pageShown(), isTrue);
  });

  testWidgets('closing the separate window brings the page back, and the '
      'placeholder\'s button closes it too', (tester) async {
    await openExample(tester);
    await choose(tester, 'Open separate preview window');
    engine.closeSeparate();
    await tester.pumpAndSettle();
    expect(pageShown(), isTrue);
    expect(engine.separates, hasLength(1));

    await choose(tester, 'Open separate preview window');
    await tap(
      tester,
      find.widgetWithText(GhostButton, 'Close separate preview window'),
    );
    expect(engine.separates.last, (false, null));
    expect(pageShown(), isTrue);
  });

  testWidgets('a separate window that cannot open leaves the page in the '
      'Browser and says so', (tester) async {
    await openExample(tester);
    engine.separateError = StateError('no view');
    await choose(tester, 'Open separate preview window');
    expect(pageShown(), isTrue);
    expect(
      errors.single,
      startsWith(
        'Could not open the separate preview '
        'window',
      ),
    );
  });

  testWidgets('a page in a separate window ends pick mode and cannot be '
      'annotated, and disposing the page closes its window', (tester) async {
    await openExample(tester, annotate: true);
    await choose(tester, 'Open separate preview window');
    expect(page.picking, isFalse);
    expect(engine.stopPicks, 1);
    await tap(tester, find.byKey(const Key('browser annotate')));
    expect(page.picking, isFalse);

    await tester.pumpWidget(const SizedBox());
    page.dispose();
    expect(engine.separates.last, (false, null));
  });

  testWidgets('⌘R reloads and ⌘L selects the address, from the Browser and '
      'from the page', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com/docs');
    await tap(tester, find.byKey(const Key('browser address')));
    await sendCommand(tester, .keyR);
    expect(engine.reloads, 1);
    engine.postFromPage('reload');
    await tester.pumpAndSettle();
    expect(engine.reloads, 2);
    final address = tester.widget<TextField>(
      find.byKey(const Key('browser address')),
    );
    address.focusNode!.unfocus();
    await tester.pumpAndSettle();
    engine.postFromPage('address');
    await tester.pumpAndSettle();
    expect(address.focusNode!.hasFocus, isTrue);
    expect(
      address.controller!.selection,
      TextSelection(
        baseOffset: 0,
        extentOffset: address.controller!.text.length,
      ),
    );
  });

  testWidgets('a page that cannot load shows T3\'s This site can\'t be '
      'reached with the host and reason, and Reload asks for it again', (
    tester,
  ) async {
    await show(tester);
    await typeAddress(tester, 'localhost:3000');
    final url = Uri.parse('http://localhost:3000');
    engine.failed(url, code: -1004, description: 'Could not connect');
    await tester.pumpAndSettle();
    expectOne(find.text('This site can’t be reached'));
    expectOne(find.text('localhost:3000: Connection refused.'));
    expectOne(find.text('ERR_CONNECTION_REFUSED'));
    expectNone(find.text('Confirming the dev server is running'));
    await tap(tester, find.text('Details'));
    expectOne(find.text('Confirming the dev server is running'));
    await tap(tester, find.text('Reload'));
    expect(engine.loads, [url, url]);
    engine.navigated(BrowserStatus(url: url, loading: true));
    await tester.pumpAndSettle();
    expectNone(find.text('This site can’t be reached'));
  });

  testWidgets('a download no one asked for waits for Save, and at most three '
      'wait', (tester) async {
    await show(tester);
    await typeAddress(tester, 'a.dev');
    Uri file(int number) => Uri.parse('https://a.dev/$number.zip');
    for (var number = 1; number <= 4; number++) {
      engine.ask(BrowserOffer(file(number), '$number.zip'));
    }
    await tester.pumpAndSettle();
    expectNone(find.text('The page wants to download 1.zip.'));
    expect(find.text('Save'), findsNWidgets(3));
    expect(engine.downloads, isEmpty);
    await tap(tester, find.text('Dismiss').first);
    await tap(tester, find.text('Save').first);
    expect(engine.downloads, [file(3)]);
    expect(find.text('Save'), findsOneWidget);
  });

  testWidgets('the keyboard goes to the page after an address, a find and '
      'Escape', (tester) async {
    await show(tester);
    await typeAddress(tester, 'a.dev');
    expect(engine.focuses, 1);
    engine.navigated(BrowserStatus(url: Uri.parse('https://a.dev')));
    await tester.pump();
    engine.postFromPage('find');
    await tester.pumpAndSettle();
    await key(tester, .escape);
    expect(engine.focuses, 2);
    engine.postFromPage('address');
    await tester.pumpAndSettle();
    await key(tester, .escape);
    expect(engine.focuses, 3);
  });

  testWidgets('a page that cannot be reached offers the agent host’s browser '
      'where a thread has one', (tester) async {
    var moves = 0;
    final page = BrowserPage((report, _) => engine = FakeBrowserEngine(report));
    addTearDown(page.dispose);
    await pumpApp(
      tester,
      Scaffold(
        body: BrowserTab(
          page: page,
          remote: false,
          history: BrowserHistory(),
          servers: ValueNotifier(const []),
          onError: (_) {},
          onInfo: (_) {},
          onOpenInBrowser: (_) {},
          onAnnotate: (_) {},
          onMoveToServer: () => moves++,
        ),
      ),
    );
    engine.failed(Uri.parse('http://db.internal'), code: -1003);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Details'));
    expectOne(
      find.text(
        'Opening it in the agent host’s browser, which reaches its network',
      ),
    );
    await tap(tester, find.text(openInServerBrowser));
    expect(moves, 1);
  });

  testWidgets('the empty Browser lists recently used pages and the thread\'s '
      'local servers, and opens or forgets one', (tester) async {
    await show(tester);
    expectOne(
      find.text(
        'Type a URL above, or run a dev script. Local servers this thread '
        'starts will show up here automatically.',
      ),
    );
    history
      ..visit(
        Uri.parse('https://example.com/docs'),
        'Docs',
        .now(),
        profile: 'default',
      )
      ..visit(
        Uri.parse('https://example.com/'),
        null,
        .now(),
        profile: 'default',
      );
    servers.value = const [
      BridgeLocalServer(
        host: 'localhost',
        port: 5173,
        url: 'http://localhost:5173/',
        process: 'vite',
        terminal: true,
      ),
    ];
    await tester.pumpAndSettle();
    expectOne(find.text('Recently used'));
    expectOne(find.text('Docs'));
    expectOne(find.text('example.com'));
    expectOne(find.text('Local servers'));
    expectOne(find.text('vite'));
    expectOne(find.text('localhost:5173'));
    await tap(tester, find.byTooltip('Remove example.com from history'));
    expectNone(find.text('example.com'));
    await tap(tester, find.text('vite'));
    expect(engine.loads, [Uri.parse('http://localhost:5173/')]);
  });

  testWidgets('a page that finishes loading is remembered as recently used', (
    tester,
  ) async {
    await show(tester);
    await typeAddress(tester, 'example.com/docs');
    final docs = Uri.parse('https://example.com/docs');
    engine.finished(BrowserStatus(url: docs, title: 'Docs'));
    await tester.pumpAndSettle();
    expect(history.recent('default').single.url, docs);
    expect(history.recent('default').single.title, 'Docs');
    engine.finished(BrowserStatus(url: Uri.parse('about:blank')));
    await tester.pumpAndSettle();
    expect(history.recent('default').single.url, docs);
  });

  testWidgets(
    'the Annotate button starts and stops pick mode, and leaving the Browser ends it',
    (tester) async {
      await openExample(tester);
      final annotate = find.byKey(const Key('browser annotate'));
      expect(
        tester.widget<LiquidIconButton>(annotate).tooltip,
        'Annotate elements, regions, and drawings',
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
      await tap(tester, annotate);
      await tester.pumpWidget(const SizedBox());
      await tester.pumpAndSettle();
      expect(engine.stopPicks, 2);
    },
  );

  testWidgets('pick mode shows T3\'s tools; a tool asks the page, and the '
      'tool the page reports is the one shown on', (tester) async {
    await openExample(tester);
    expectNone(find.byTooltip('Select elements (V)'));
    await tap(tester, find.byKey(const Key('browser annotate')));
    for (final tip in [
      'Select elements (V)',
      'Draw a region or marquee-select elements (R)',
      'Draw freehand (D)',
      'Remove an annotation target (E)',
    ]) {
      expectOne(find.byTooltip(tip));
    }
    GhostButton tool(String label) => tester.widget<GhostButton>(
      find.ancestor(of: find.text(label), matching: find.byType(GhostButton)),
    );
    expect(tool('Select').on, isTrue);
    await tap(tester, find.text('Region'));
    expect(engine.tools, [BrowserPickTool.marquee]);
    engine.postPick(pickSelection(elements: [], tool: 'marquee'));
    await tester.pumpAndSettle();
    expect(tool('Region').on, isTrue);
    expect(tool('Select').on, isFalse);
  });

  testWidgets('a marked region or drawing alone opens the comment box, which '
      'counts them as T3 does', (tester) async {
    await openExample(tester, annotate: true);
    engine.postPick(
      pickSelection(
        elements: [],
        regions: [pickedRect, pickedRect],
        strokes: [pickedRect],
      ),
    );
    await tester.pumpAndSettle();
    expectOne(find.text('2 marked regions, 1 drawing'));
    await tester.pump(browserAnnotationArmDelay);
    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();
    expect(annotated.single.annotation.regionCount, 2);
    expect(annotated.single.annotation.strokeCount, 1);
  });

  testWidgets('Escape cancels pick mode from the Browser, from the page and '
      'from the comment box', (tester) async {
    await openExample(tester);
    final annotate = find.byKey(const Key('browser annotate'));
    await tap(tester, annotate);
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    expect(engine.stopPicks, 1);
    expect(tester.widget<LiquidIconButton>(annotate).on, isFalse);

    await tap(tester, annotate);
    engine.postPick('{"type":"cancel"}');
    await tester.pumpAndSettle();
    expect(tester.widget<LiquidIconButton>(annotate).on, isFalse);

    await tap(tester, annotate);
    engine.postPick(pickSelection());
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const Key('browser annotation comment')),
      'Not this.',
    );
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    expect(engine.stopPicks, 2);
    expect(annotated, isEmpty);
    expectNone(find.byKey(const Key('browser annotation comment')));
  });

  testWidgets(
    'a picked element opens a comment box with focus, Enter attaches a '
    'comment, and Cmd-Enter sends one',
    (tester) async {
      await openExample(tester, annotate: true);
      final comment = find.byKey(const Key('browser annotation comment'));
      expectNone(comment);
      engine.postPick(pickSelection());
      await tester.pumpAndSettle();
      expectOne(comment);
      final field = tester.widget<EditableText>(
        find.descendant(of: comment, matching: find.byType(EditableText)),
      );
      expect(field.focusNode.hasFocus, isTrue);
      await tester.enterText(comment, 'Make this larger.');
      await tester.sendKeyEvent(.enter);
      await tester.pumpAndSettle();
      expect(annotated.single.annotation.comment, 'Make this larger.');
      expect(annotated.single.send, isFalse);
      expectNone(comment);
      await tap(tester, find.byKey(const Key('browser annotate')));
      engine.postPick(pickSelection());
      await tester.pumpAndSettle();
      await tester.enterText(comment, 'Make this larger.');
      await sendCommand(tester, .enter);
      expect(annotated.last.send, isTrue);
    },
  );

  testWidgets('the comment box ignores Attach and Enter until it has been '
      'shown for a moment, and again after each new selection', (tester) async {
    await openExample(tester, annotate: true);
    engine.postPick(pickSelection());
    await tester.pump();
    await tester.pump();
    await tester.enterText(
      find.byKey(const Key('browser annotation comment')),
      'First.',
    );
    await tester.sendKeyEvent(.enter);
    await tester.tap(find.byKey(const Key('browser annotation attach')));
    expect(annotated, isEmpty);

    await tester.pump(browserAnnotationArmDelay);
    await tester.sendKeyEvent(.enter);
    expect(annotated.single.annotation.comment, 'First.');

    await tap(tester, find.byKey(const Key('browser annotate')));
    engine.postPick(pickSelection(elements: [pickedElement(tag: 'p')]));
    await tester.pump();
    await tester.pump();
    await tester.enterText(
      find.byKey(const Key('browser annotation comment')),
      'Second.',
    );
    await tester.sendKeyEvent(.enter);
    expect(annotated, hasLength(1));
    await tester.pump(browserAnnotationArmDelay);
    await tester.sendKeyEvent(.enter);
    expect(annotated.last.annotation.comment, 'Second.');
    expect(annotated.last.annotation.elements.single.tagName, 'p');
  });

  testWidgets('the comment box offers Attach only, with T3\'s hint, and '
      'lists each picked element by its tag and text', (tester) async {
    await openExample(tester, annotate: true);
    engine.postPick(
      pickSelection(
        elements: [
          {
            'tagName': 'button',
            'htmlPreview': '<button class="primary">Save   changes</button>',
            'rect': {'x': 8, 'y': 16, 'width': 90, 'height': 30},
          },
          pickedElement(tag: 'h1'),
        ],
      ),
    );
    await tester.pumpAndSettle();
    final box = find.byKey(const Key('browser annotation box'));
    expectNone(
      find.descendant(
        of: box,
        matching: find.byKey(const Key('browser annotation send')),
      ),
    );
    expectOne(
      find.descendant(
        of: box,
        matching: find.byTooltip(
          'Attach annotation and screenshot (Enter). Send with Cmd/Ctrl+Enter.',
        ),
      ),
    );
    for (final text in ['button', 'Save changes', 'h1', 'Docs']) {
      expectOne(find.descendant(of: box, matching: find.text(text)));
    }
  });

  testWidgets('Expand annotation editor opens T3\'s style panel, filled from '
      'the first element, and each edit asks the page', (tester) async {
    await openExample(tester, annotate: true);
    engine.postPick(
      pickSelection(
        style: {
          'font-size': '16px',
          'font-weight': '700',
          'color': 'rgb(17, 17, 17)',
          'padding': '4px 8px',
        },
      ),
    );
    await tester.pumpAndSettle();
    expectNone(find.text('Font size'));
    await tap(tester, find.byTooltip('Expand annotation editor'));
    for (final label in [
      'Font',
      'Font size',
      'Font weight',
      'Line height',
      'Text color',
      'Background',
      'Opacity',
      'Radius',
      'Border color',
      'Border width',
      'Width',
      'Height',
      'Padding',
      'Margin',
      'Gap',
    ]) {
      expectOne(find.text(label));
    }
    Finder field(String label) => find.byKey(Key('browser style $label'));
    expect(tester.widget<TextField>(field('Font size')).controller!.text, '16');
    expect(
      tester.widget<TextField>(field('Text color')).controller!.text,
      'rgb(17, 17, 17)',
    );
    await tester.enterText(field('Font size'), '24');
    await tester.enterText(field('Border width'), '2');
    await tester.enterText(field('Width'), '400');
    expect(engine.styles, [
      ('font-size', '24px'),
      ('border-style', 'solid'),
      ('border-width', '2px'),
      ('width', '400px'),
      ('height', '80px'),
    ]);
    await tester.ensureVisible(find.byTooltip('Lock aspect ratio'));
    await tap(tester, find.byTooltip('Lock aspect ratio'));
    await tester.enterText(field('Width'), '300');
    expect(engine.styles.last, ('width', '300px'));
  });

  testWidgets('the style panel needs a selected element', (tester) async {
    await openExample(tester, annotate: true);
    engine.postPick(pickSelection(elements: [], regions: [pickedRect]));
    await tester.pumpAndSettle();
    expectNone(find.byTooltip('Expand annotation editor'));
    await tester.tap(find.byTooltip('Select an element first.'));
    await tester.pumpAndSettle();
    expectNone(find.text('Font size'));
  });

  testWidgets('Attach reads Capturing… while the screenshot is taken', (
    tester,
  ) async {
    await openExample(tester, annotate: true);
    engine.postPick(pickSelection());
    await tester.pumpAndSettle();
    engine.snapshotGate = Completer();
    await tester.pump(browserAnnotationArmDelay);
    await tester.sendKeyEvent(.enter);
    await tester.pump();
    expectOne(find.text('Capturing…'));
    expect(annotated, isEmpty);
    engine.snapshotGate!.complete();
    await tester.pumpAndSettle();
    expect(annotated.single.screenshot, isNotEmpty);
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
    await showTab(tester, newPage(), remote: true, relay: second);
    expect(first.calls, ['preview open 3000', 'preview close']);
    expect(second.calls, isEmpty);
  });

  testWidgets('a loopback page reopens its thread relay before it loads again, '
      'when the thread or the tab is returned to, and on Refresh', (
    tester,
  ) async {
    final first = FakeSession();
    await show(tester, remote: true, relay: first);
    await typeAddress(tester, 'localhost:3000');
    await showTab(
      tester,
      newPage(),
      remote: true,
      relay: FakeSession(id: 'thread-2'),
    );
    final back = FakeSession();
    await showTab(tester, page, remote: true, relay: back);
    expect(back.calls, ['preview open 3000']);
    expect(engine.loads, hasLength(2));

    engine.navigated(BrowserStatus(url: Uri.parse('http://localhost:3000')));
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('browser refresh')));
    expect(back.calls, ['preview open 3000', 'preview open 3000']);
    expect(engine.loads, hasLength(3));

    await tester.pumpWidget(const SizedBox());
    final again = FakeSession();
    await showTab(tester, page, remote: true, relay: again);
    expect(again.calls, ['preview open 3000']);
    expect(engine.loads, hasLength(4));
  });

  testWidgets('a revived Browser page shows its loopback address and opens '
      'its thread relay only on Open, before its own localhost is reached', (
    tester,
  ) async {
    await show(tester);
    final relay = FakeSession();
    final revived = BrowserPage(
      (report, _) => engine = FakeBrowserEngine(report),
    );
    revived.restore((
      url: Uri.parse('http://localhost:3000'),
      zoom: 1.0,
      viewport: null,
      appearance: .system,
      muted: false,
      profile: 'default',
      reach: null,
    ));
    await showTab(tester, revived, remote: true, relay: relay);
    final again = FakeSession();
    await showTab(tester, revived, remote: true, relay: again);
    engine.postFromPage('reload');
    await tester.pumpAndSettle();
    expect([...relay.calls, ...again.calls], isEmpty);
    expect(engine.loads, isEmpty);
    expect(
      tester
          .widget<TextField>(find.byKey(const Key('browser address')))
          .controller!
          .text,
      'http://localhost:3000',
    );
    expectOne(find.textContaining('localhost:3000 runs on'));

    final opening = again.gates['preview open'] = Completer<void>();
    await tap(tester, find.text('Open'));
    expect(engine.loads, isEmpty);
    opening.complete();
    await tester.pumpAndSettle();
    expect(again.calls, ['preview open 3000']);
    expect(engine.loads, [Uri.parse('http://localhost:3000')]);
    expectNone(find.text('Open'));
  });

  testWidgets('a page that moves itself to another port of the agent host '
      'opens no relay on a reconnect or its own reload, and Refresh does', (
    tester,
  ) async {
    await show(tester, remote: true, relay: FakeSession());
    await typeAddress(tester, 'localhost:3000');
    engine.navigated(
      BrowserStatus(url: Uri.parse('http://localhost:9200/_shutdown')),
    );
    await tester.pumpAndSettle();
    final relay = FakeSession();
    await showTab(tester, page, remote: true, relay: relay);
    engine.postFromPage('reload');
    await tester.pumpAndSettle();
    expect(relay.calls, isEmpty);
    expect(engine.loads, [Uri.parse('http://localhost:3000')]);

    await tap(tester, find.byKey(const Key('browser refresh')));
    expect(relay.calls, ['preview open 9200']);
    expect(engine.loads.last, Uri.parse('http://localhost:9200/_shutdown'));
  });

  testWidgets('a hard reload through the relay opens the relay first and goes '
      'past the cache', (tester) async {
    final relay = FakeSession();
    await show(tester, remote: true, relay: relay);
    await typeAddress(tester, 'localhost:3000');
    engine.navigated(BrowserStatus(url: Uri.parse('http://localhost:3000')));
    await tester.pumpAndSettle();
    relay.calls.clear();
    final loads = engine.loads.length;
    final opening = relay.gates['preview open'] = Completer<void>();
    await choose(tester, 'Hard reload');
    expect(engine.hardReloads, 0);
    opening.complete();
    await tester.pumpAndSettle();
    expect(relay.calls, ['preview open 3000']);
    expect((engine.hardReloads, engine.loads.length), (1, loads));
  });

  testWidgets('a hard reload of a page that failed loads it instead of the '
      'page still drawn', (tester) async {
    final relay = FakeSession();
    await show(tester, remote: true, relay: relay);
    await typeAddress(tester, 'example.com');
    engine.commits = false;
    final app = Uri.parse('http://localhost:3000');
    await typeAddress(tester, 'localhost:3000');
    engine.failed(app, code: -1004);
    await tester.pumpAndSettle();
    await choose(tester, 'Hard reload');
    expect((engine.hardReloads, engine.loads.length), (0, 3));
    expect(engine.loads.last, app);
    engine.navigated(BrowserStatus(url: app));
    engine.failed(app, code: -1004);
    await tester.pumpAndSettle();
    await choose(tester, 'Hard reload');
    expect((engine.hardReloads, engine.loads.length), (0, 4));
    expect(engine.byPerson, everyElement(isTrue));
  });

  testWidgets('only an address the person opened is loaded as the person’s, '
      'also when its relay comes back before it shows', (tester) async {
    await show(tester, remote: true, relay: FakeSession());
    engine.commits = false;
    await typeAddress(tester, 'example.com');
    engine.navigated(BrowserStatus(url: Uri.parse('https://example.com/')));
    await typeAddress(tester, 'localhost:3000');
    expect(engine.byPerson, [true, true]);
    final app = Uri.parse('http://localhost:3000');
    engine.navigated(
      BrowserStatus(url: Uri.parse('https://example.com/'), wished: app),
    );
    await tester.pumpAndSettle();
    await showTab(tester, page, remote: true, relay: FakeSession());
    expect(engine.byPerson, [true, true, true]);
    engine.navigated(BrowserStatus(url: app));
    await tester.pumpAndSettle();
    await showTab(tester, page, remote: true, relay: FakeSession());
    expect(engine.byPerson, [true, true, true, false]);
    page.openWhenShown(Uri.parse('https://a.dev'), mayRelay: false);
    await tester.pumpAndSettle();
    expect(engine.byPerson.last, isFalse);
    engine.failed(Uri.parse('https://a.dev/'), code: -1004);
    await tester.pumpAndSettle();
    engine.postFromPage('reload');
    await tester.pumpAndSettle();
    expect((engine.byPerson.last, engine.loads.length), (true, 6));
  });

  testWidgets('a tab keeps its port until the person opens another address, '
      'and a hard reload opens only the address it was pressed on', (
    tester,
  ) async {
    await show(tester, remote: true, relay: FakeSession());
    await typeAddress(tester, 'localhost:3000');
    await typeAddress(tester, 'example.com');
    engine.navigated(BrowserStatus(url: Uri.parse('http://localhost:3000')));
    await tester.pumpAndSettle();
    final relay = FakeSession();
    await showTab(tester, page, remote: true, relay: relay);
    expect(relay.calls, isEmpty);

    await typeAddress(tester, 'example.com');
    await choose(tester, 'Hard reload');
    engine.navigated(BrowserStatus(url: Uri.parse('http://localhost:9200')));
    await tester.pumpAndSettle();
    expect(relay.calls, isEmpty);
    await choose(tester, 'Hard reload');
    expect(relay.calls, ['preview open 9200']);
  });

  testWidgets('a link to a port of a web page does not allow that port of the '
      'agent host', (tester) async {
    await show(tester, remote: true, relay: FakeSession());
    page.openWhenShown(Uri.parse('https://a.dev:9200'), mayRelay: true);
    await tester.pumpAndSettle();
    engine.navigated(BrowserStatus(url: Uri.parse('http://localhost:9200')));
    await tester.pumpAndSettle();
    final relay = FakeSession();
    await showTab(tester, page, remote: true, relay: relay);
    expect(relay.calls, isEmpty);
  });

  testWidgets('a relay that does not open leaves Open to press again', (
    tester,
  ) async {
    await show(tester);
    final relay = FakeSession()
      ..failures['preview open'] = 'Port 3000 is taken';
    final revived = BrowserPage(
      (report, _) => engine = FakeBrowserEngine(report),
    );
    revived.restore((
      url: Uri.parse('http://localhost:3000'),
      zoom: 1.0,
      viewport: null,
      appearance: .system,
      muted: false,
      profile: 'default',
      reach: null,
    ));
    await showTab(tester, revived, remote: true, relay: relay);
    await tap(tester, find.text('Open'));
    expect(errors.single, contains('Port 3000 is taken'));
    expect(engine.loads, isEmpty);
    await tap(tester, find.text('Open'));
    expect(engine.loads, [Uri.parse('http://localhost:3000')]);
  });

  testWidgets('a localhost page of this computer opens no relay when its tab '
      'passes to an agent host', (tester) async {
    await show(tester);
    await typeAddress(tester, 'localhost:3000');
    final relay = FakeSession();
    await showTab(tester, page, remote: true, relay: relay);
    expect(relay.calls, isEmpty);
    expect(engine.loads, [Uri.parse('http://localhost:3000')]);
  });

  testWidgets('a page moved here while its tab shows opens its loopback '
      'address through the thread relay', (tester) async {
    final relay = FakeSession();
    await show(tester, remote: true, relay: relay);
    final opening = Completer<void>();
    relay.gates['preview open'] = opening;
    page.openWhenShown(Uri.parse('http://localhost:3000'), mayRelay: true);
    await tester.pump();
    page.setViewport((
      width: 800,
      height: 600,
      preset: null,
      aspectRatio: null,
    ));
    await tester.pump();
    opening.complete();
    await tester.pumpAndSettle();
    expect(relay.calls, ['preview open 3000']);
    expect(engine.loads, [Uri.parse('http://localhost:3000')]);
  });

  testWidgets('an address whose page is not drawn looks different, and one '
      'only typed goes when the field is left', (tester) async {
    await show(tester);
    engine.commits = false;
    final field = find.byKey(const Key('browser address'));
    String shown() => tester
        .widget<BrowserAddressText>(find.byType(BrowserAddressText).first)
        .address;
    Color? color() => tester
        .widget<BrowserAddressText>(find.byType(BrowserAddressText).first)
        .style
        ?.color;
    await typeAddress(tester, 'example.com');
    expect(shown(), 'https://example.com');
    expectOne(find.text('Opening'));
    final wished = color();
    engine.navigated(
      BrowserStatus(wished: Uri.parse('https://example.com/'), loading: true),
    );
    await tester.pump();
    expectOne(find.text('Opening'));
    engine.navigated(BrowserStatus(url: Uri.parse('https://example.com/')));
    await tester.pumpAndSettle();
    expectNone(find.text('Opening'));
    expect(color(), isNot(wished));

    await tap(tester, field);
    await tester.enterText(field, 'bank.dev');
    tester.widget<TextField>(field).focusNode!.unfocus();
    await tester.pumpAndSettle();
    expect(shown(), 'https://example.com/');

    engine.failed(Uri.parse('https://gone.dev/'), code: -1004);
    await tester.pumpAndSettle();
    expect(shown(), 'https://gone.dev/');
    expectOne(find.text('Not open'));
  });

  testWidgets('a revived Browser page loads its address when its tab opens', (
    tester,
  ) async {
    await show(tester);
    final revived = BrowserPage(
      (report, _) => engine = FakeBrowserEngine(report),
    );
    revived.restore((
      url: Uri.parse('https://example.com'),
      zoom: 1.0,
      viewport: null,
      appearance: .system,
      muted: false,
      profile: 'default',
      reach: null,
    ));
    await showTab(tester, revived);
    expect(engine.loads, [Uri.parse('https://example.com')]);
    expect(
      tester
          .widget<TextField>(find.byKey(const Key('browser address')))
          .controller!
          .text,
      'https://example.com',
    );
  });

  testWidgets('a relay that opens after its thread was left is closed, and '
      'the page does not load in the thread it went to', (tester) async {
    final first = FakeSession();
    await show(tester, remote: true, relay: first);
    final left = engine;
    final opening = Completer<void>();
    first.gates['preview open'] = opening;
    await typeAddress(tester, 'localhost:3000');
    FakeBrowserEngine? other;
    final next = BrowserPage((report, _) => other = FakeBrowserEngine(report));
    await showTab(
      tester,
      next,
      remote: true,
      relay: FakeSession(id: 'thread-2'),
    );
    opening.complete();
    await tester.pumpAndSettle();
    expect(first.calls, ['preview open 3000', 'preview close']);
    expect(left.loads, isEmpty);
    expect(other!.loads, isEmpty);
  });

  testWidgets(
    'while a page loads, reduced motion keeps Stop and progress still, '
    'and Stop ends the load, keeping the address it was asked for',
    (tester) async {
      await show(tester);
      engine.commits = false;
      await typeAddress(tester, 'example.com');
      expectOne(find.byTooltip('Stop'));
      final progress = find.byKey(const Key('browser progress'));
      final spin = find.descendant(
        of: find.byKey(const Key('browser refresh')),
        matching: find.byType(RotationTransition),
      );
      for (var pass = 0; pass < 2; pass++) {
        expect(tester.widget<LinearProgressIndicator>(progress).value, 0.9);
        expect(tester.widget<RotationTransition>(spin).turns.value, 0);
        await tester.pump(const Duration(seconds: 2));
      }
      expectOne(progress);
      await tap(tester, find.byKey(const Key('browser refresh')));
      expect(engine.stops, 1);
      engine.navigated(const BrowserStatus());
      await tester.pumpAndSettle();
      expect(page.status.url, isNull);
      expect(page.status.wished, Uri.parse('https://example.com'));
      engine.navigated(BrowserStatus(url: Uri.parse('https://example.com')));
      await tester.pumpAndSettle();
      expectOne(find.byTooltip('Refresh'));
      expectNone(find.byKey(const Key('browser progress')));
    },
  );

  testWidgets('Back and Forward work only with history, and Refresh reloads '
      'the page', (tester) async {
    await openExample(tester);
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

  testWidgets('the … menu zooms one T3 step at a time, shows each percent for '
      'a moment, Reset zoom returns to 100%, and zoom stops at 25% and 500%', (
    tester,
  ) async {
    await openExample(tester);
    await openMenu(tester);
    await tap(tester, find.byTooltip('Zoom in'));
    expect(indicatorLabel(tester), '110%');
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
    for (var press = 0; press < 9; press++) {
      await tap(tester, find.byTooltip('Zoom out'));
    }
    expect(zoomLabel(tester), '25%');
    for (var press = 0; press < 20; press++) {
      await tap(tester, find.byTooltip('Zoom in'));
    }
    expect(zoomLabel(tester), '500%');
    await tester.pump(const Duration(seconds: 2));
    await tester.pumpAndSettle();
    expectNone(find.byKey(const Key('zoom indicator')));
  });

  testWidgets(
    '⌘=, ⌘- and ⌘0 zoom the page only while focus is in the Browser, and '
    'a page keeps its zoom when it finishes loading',
    (tester) async {
      await show(tester, beside: const TextField(key: Key('outside field')));
      await typeAddress(tester, 'example.com');
      await tap(tester, find.byKey(const Key('outside field')));
      await sendCommand(tester, .equal);
      expect(engine.zooms, isEmpty);

      await tap(tester, find.byKey(const Key('browser address')));
      await sendCommand(tester, .equal);
      expect(engine.zooms, [1.1]);
      await sendCommand(tester, .minus);
      expect(engine.zooms, [1.1, 1.0]);
      await sendCommand(tester, .equal);
      engine.finished(BrowserStatus(url: Uri.parse('https://example.com')));
      await tester.pumpAndSettle();
      expect(engine.zooms, [1.1, 1.0, 1.1, 1.1]);
      await sendCommand(tester, .digit0);
      expect(engine.zooms.last, 1.0);
    },
  );

  testWidgets('each thread keeps its own zoom and device toolbar', (
    tester,
  ) async {
    await openExample(tester);
    await openMenu(tester);
    await tap(tester, find.byTooltip('Zoom in'));
    await tap(tester, find.text('Show device toolbar'));

    await showTab(tester, newPage());
    expectNone(find.byKey(const Key('zoom indicator')));
    expectNone(find.byKey(const Key('browser device toolbar')));
    await openMenu(tester);
    expect(zoomLabel(tester), '100%');
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();

    await showTab(tester, page);
    await openMenu(tester);
    expect(zoomLabel(tester), '110%');
    expectOne(find.byKey(const Key('browser device toolbar')));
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

  testWidgets('Find on page in the … menu opens a bar named Find in page that '
      'announces the current match of the total', (tester) async {
    await openExample(tester);
    engine.matchCount = 3;
    await openFind(tester);
    expectOne(find.bySemanticsLabel('Find in page'));
    expectOne(find.byTooltip('Close find'));
    await findFor(tester, 'needle');
    expectOne(find.text('1/3'));
    expect(
      tester.getSemantics(find.text('1/3')),
      matchesSemantics(isLiveRegion: true),
    );
    expect(engine.finds, [('needle', BrowserFindStep.fresh)]);
  });

  testWidgets('the … menu is named Preview menu, with a vertical ellipsis, '
      'and its Find on page row shows ⌘F without an icon', (tester) async {
    await openExample(tester);
    expectOne(find.bySemanticsLabel('Preview menu'));
    expect(
      tester
          .widget<Icon>(
            find.descendant(
              of: find.byKey(const Key('browser menu')),
              matching: find.byType(Icon),
            ),
          )
          .icon,
      LucideIcons.ellipsisVertical,
    );
    await openMenu(tester);
    expectOne(find.text('⌘F'));
    expectNone(
      find.descendant(
        of: find.byKey(const Key('browser find')),
        matching: find.byType(Icon),
      ),
    );
  });

  testWidgets('Enter steps to the next match and Shift+Enter to the previous '
      'one; a query without a match reads 0/0 with its step buttons off', (
    tester,
  ) async {
    await openExample(tester);
    engine.matchCount = 3;
    await openFind(tester);
    await findFor(tester, 'needle');
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    expectOne(find.text('2/3'));
    await tester.sendKeyDownEvent(.shiftLeft);
    await tester.testTextInput.receiveAction(.done);
    await tester.sendKeyUpEvent(.shiftLeft);
    await tester.pumpAndSettle();
    expectOne(find.text('1/3'));
    engine.matchCount = 0;
    await findFor(tester, 'nothing');
    expectOne(find.text('0/0'));
    expect(stepButton(tester, 'document find next').onPressed, isNull);
    expect(stepButton(tester, 'document find previous').onPressed, isNull);
  });

  testWidgets('a page action the engine fails is shown as an error', (
    tester,
  ) async {
    await openExample(tester);
    engine.findError = StateError('no document');
    await openFind(tester);
    await findFor(tester, 'needle');
    expect(errors.single, startsWith('Could not find on the page'));
  });

  testWidgets(
    'Escape, switching to another thread and leaving the Browser each '
    'close the find bar and clear its match',
    (tester) async {
      await openExample(tester);
      engine.matchCount = 2;
      await openFind(tester);
      await findFor(tester, 'needle');
      await tester.sendKeyEvent(.escape);
      await tester.pumpAndSettle();
      expectNone(find.byType(DocumentFind));
      expect(engine.clears, 1);

      await openFind(tester);
      await findFor(tester, 'needle');
      await showTab(tester, newPage());
      expectNone(find.byType(DocumentFind));
      expect(engine.clears, 2);

      await showTab(tester, page);
      await openFind(tester);
      await findFor(tester, 'needle');
      await pumpApp(tester, const Scaffold(body: SizedBox()));
      expect(engine.clears, 3);
    },
  );

  testWidgets('⌘F opens the find bar only in a loaded page, and only while '
      'focus is in the Browser', (tester) async {
    await show(tester, beside: const TextField(key: Key('outside field')));
    await tap(tester, find.byKey(const Key('browser address')));
    await sendCommand(tester, .keyF);
    expectNone(find.byType(DocumentFind));
    await typeAddress(tester, 'example.com');
    await tap(tester, find.byKey(const Key('outside field')));
    await sendCommand(tester, .keyF);
    expectNone(find.byType(DocumentFind));
    await tap(tester, find.byKey(const Key('browser address')));
    await sendCommand(tester, .keyF);
    expectOne(find.byType(DocumentFind));
  });

  testWidgets('the page can zoom and find from its own keys, and any other '
      'message it posts does nothing', (tester) async {
    await openExample(tester);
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

  testWidgets('⌘F takes focus into the new find field, and again while the bar '
      'is open focuses it and selects its query', (tester) async {
    await openExample(tester);
    engine.matchCount = 2;
    await tap(tester, find.byKey(const Key('browser address')));
    await sendCommand(tester, .keyF);
    EditableText field() => tester.widget<EditableText>(
      find.descendant(of: findField(), matching: find.byType(EditableText)),
    );
    expect(field().focusNode.hasFocus, isTrue);
    await findFor(tester, 'needle');
    await tap(tester, find.byKey(const Key('browser address')));
    await sendCommand(tester, .keyF);
    expect(field().focusNode.hasFocus, isTrue);
    expect(
      field().controller.selection,
      const TextSelection(baseOffset: 0, extentOffset: 6),
    );
  });

  Size drawnSize(WidgetTester tester) =>
      tester.getSize(find.byKey(const Key('browser view')));

  Size pageSize(WidgetTester tester) {
    final drawn = drawnSize(tester);
    final width = engine.layouts.lastOrNull;
    if (width == null) return drawn;
    final height = drawn.height * width / drawn.width;
    return Size(width, height.roundToDouble());
  }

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
    await openExample(tester, device: true);
    expectOne(find.byKey(const Key('browser device toolbar')));
    expectOne(find.bySemanticsLabel('Browser device toolbar'));
    expectOne(find.bySemanticsLabel('Browser device preset'));
    expect(
      tester
          .getSemantics(
            find.bySemanticsLabel(
              'Resize browser viewport from right edge. Use arrow keys to resize.',
            ),
          )
          .getSemanticsData()
          .flagsCollection
          .isButton,
      isTrue,
    );
    expect(pageSize(tester), const Size(880, 514));
    await choose(tester, 'Hide device toolbar');
    expectNone(find.byKey(const Key('browser device toolbar')));
    expect(pageSize(tester), const Size(900, 562));
  });

  testWidgets('the device toolbar names its sizes only when it is at least '
      '560 points wide', (tester) async {
    await openExample(tester, device: true);
    expectOne(find.text('Dimensions'));
    await tester.binding.setSurfaceSize(const Size(559, 600));
    await tester.pumpAndSettle();
    expectNone(find.text('Dimensions'));
    await tester.binding.setSurfaceSize(const Size(560, 600));
    await tester.pumpAndSettle();
    expectOne(find.text('Dimensions'));
  });

  testWidgets('the comment box is docked at the bottom right of the Browser, '
      '352 points wide, and a picked element does not move it', (tester) async {
    await openExample(tester, annotate: true);
    engine.postPick(
      pickSelection(
        elements: [
          pickedElement(rect: {'x': 40, 'y': 60, 'width': 120, 'height': 40}),
        ],
      ),
    );
    await tester.pumpAndSettle();
    final first = tester.getRect(
      find.byKey(const Key('browser annotation box')),
    );
    engine.postPick(
      pickSelection(
        elements: [
          pickedElement(rect: {'x': 600, 'y': 20, 'width': 200, 'height': 40}),
        ],
      ),
    );
    await tester.pumpAndSettle();
    final view = tester.getRect(find.byKey(const Key('browser view')));
    final moved = tester.getRect(
      find.byKey(const Key('browser annotation box')),
    );
    expect(moved.topLeft, first.topLeft);
    expect(moved.width, 352);
    expect(moved.right, view.right - 8);
    expect(moved.bottom, view.bottom - 8);
  });

  testWidgets('the docked comment box stays put while a device frame is '
      'resized', (tester) async {
    await openExample(tester, device: true);
    await tap(tester, find.byKey(const Key('browser annotate')));
    engine.postPick(pickSelection());
    await tester.pumpAndSettle();
    final before = tester.getRect(
      find.byKey(const Key('browser annotation box')),
    );
    await tester.drag(
      find.byKey(const Key('viewport resize east')),
      const Offset(200, 0),
    );
    await tester.pumpAndSettle();
    final after = tester.getRect(
      find.byKey(const Key('browser annotation box')),
    );
    expect(after.topLeft, before.topLeft);
    expect(after.size, before.size);
  });

  testWidgets('a preset larger than the panel is scaled to fit, and dragging '
      'an edge moves that edge with the pointer', (tester) async {
    await openExample(tester, device: true);
    await tap(tester, find.byKey(const Key('device preset')));
    await tap(tester, find.text('iPad Pro'));
    final view = find.byKey(const Key('browser view'));
    Rect rail(String edge) =>
        tester.getRect(find.byKey(Key('viewport resize $edge rail')));
    final before = tester.getRect(view);
    expect(before.height, 514);
    expect(before.width, closeTo(514 * 1024 / 1366, 0.5));
    expect(engine.layouts.last, 1024);
    expect(rail('east').left, closeTo(before.right, 0.5));
    expect(rail('west').right, closeTo(before.left, 0.5));

    await tester.dragFrom(rail('east').center, const Offset(60, 0));
    await tester.pumpAndSettle();
    final wider = tester.getRect(view);
    expect(wider.right - before.right, closeTo(60, 1));
    expect(before.left - wider.left, closeTo(60, 1));
    expect(fieldText(tester, 'viewport height'), '1366');
    expect(
      engine.layouts.last,
      double.parse(fieldText(tester, 'viewport width')),
    );
    await tester.dragFrom(rail('west').center, const Offset(60, 0));
    await tester.pumpAndSettle();
    expect(tester.getRect(view).width, closeTo(before.width, 1));
  });

  testWidgets('a device preset lays the page out at its size, Rotate swaps '
      'its width and height and keeps the preset, and Responsive keeps that '
      'size', (tester) async {
    await openExample(tester, device: true);
    await tap(tester, find.byKey(const Key('device preset')));
    await tap(tester, find.text('iPhone SE'));
    expect(pageSize(tester), const Size(375, 667));
    expect(drawnSize(tester).height, 514);
    await tap(tester, find.byTooltip('Rotate viewport'));
    expect(pageSize(tester), const Size(667, 375));
    expectOne(find.text('iPhone SE'));
    await tap(tester, find.byKey(const Key('device preset')));
    await tap(tester, find.text('Responsive'));
    expect(pageSize(tester), const Size(667, 375));
    expectOne(find.text('Responsive'));
  });

  testWidgets('a typed width and height size the page on Enter, and a size out '
      'of range is refused', (tester) async {
    await show(tester, beside: const TextField(key: Key('outside field')));
    await typeAddress(tester, 'example.com');
    await choose(tester, 'Show device toolbar');
    await tap(tester, find.byKey(const Key('viewport width')));
    await tester.enterText(find.byKey(const Key('viewport width')), '800');
    await tap(tester, find.byKey(const Key('viewport height')));
    await tester.enterText(find.byKey(const Key('viewport height')), '600');
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    expect(pageSize(tester), const Size(800, 600));

    await tap(tester, find.byKey(const Key('viewport width')));
    await tester.enterText(find.byKey(const Key('viewport width')), '100');
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    expect(pageSize(tester), const Size(800, 600));
    expect(fieldText(tester, 'viewport width'), '800');

    await tap(tester, find.byKey(const Key('viewport width')));
    await tester.enterText(find.byKey(const Key('viewport width')), '700');
    await tap(tester, find.byKey(const Key('viewport height')));
    await tester.enterText(find.byKey(const Key('viewport height')), '600');
    await tap(tester, find.byKey(const Key('outside field')));
    expect(pageSize(tester), const Size(700, 600));
  });

  Future<void> typeField(WidgetTester tester, String key, String text) async {
    await tap(tester, find.byKey(Key(key)));
    await tester.enterText(find.byKey(Key(key)), text);
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
  }

  Future<void> showSized(
    WidgetTester tester,
    String width,
    String height,
  ) async {
    await typeAddress(tester, 'example.com');
    await choose(tester, 'Show device toolbar');
    await typeField(tester, 'viewport width', width);
    await typeField(tester, 'viewport height', height);
  }

  testWidgets(
    'the aspect-ratio lock keeps the ratio when a typed width changes '
    'the height, and Rotate turns the locked ratio with the page',
    (tester) async {
      await show(tester);
      await showSized(tester, '800', '600');
      expectOne(find.bySemanticsLabel('Lock viewport aspect ratio'));
      await tap(tester, find.byTooltip('Lock aspect ratio'));
      expectOne(find.bySemanticsLabel('Unlock viewport aspect ratio'));
      await typeField(tester, 'viewport width', '400');
      expect(fieldText(tester, 'viewport height'), '300');
      expect(pageSize(tester), const Size(400, 300));
      await tap(tester, find.byTooltip('Rotate viewport'));
      await typeField(tester, 'viewport width', '600');
      expect(fieldText(tester, 'viewport height'), '800');
    },
  );

  testWidgets('the aspect-ratio lock keeps a typed width that is not applied '
      'yet, and the ratio it locks uses that width', (tester) async {
    await show(tester);
    await showSized(tester, '800', '600');
    await tap(tester, find.byKey(const Key('viewport width')));
    await tester.enterText(find.byKey(const Key('viewport width')), '400');
    await tap(tester, find.byTooltip('Lock aspect ratio'));
    expect(fieldText(tester, 'viewport width'), '400');
    await typeField(tester, 'viewport height', '900');
    expect(fieldText(tester, 'viewport width'), '600');
  });

  testWidgets('a preset chosen under the lock locks the preset\'s ratio', (
    tester,
  ) async {
    await openExample(tester, device: true);
    await tap(tester, find.byTooltip('Lock aspect ratio'));
    await tap(tester, find.byKey(const Key('device preset')));
    await tap(tester, find.text('iPad Mini'));
    await typeField(tester, 'viewport width', '300');
    expect(fieldText(tester, 'viewport height'), '400');
  });

  testWidgets('zoom enlarges a device frame that keeps its size in pixels, '
      'until it fills the panel', (tester) async {
    await show(tester);
    await showSized(tester, '400', '300');
    expect(drawnSize(tester), const Size(400, 300));
    await page.zoomIn();
    await tester.pumpAndSettle();
    expect(drawnSize(tester).width, closeTo(440, 0.5));
    expect(engine.layouts.last, closeTo(440, 0.001));
    expect(fieldText(tester, 'viewport width'), '400');
    for (var i = 0; i < 6; i++) {
      await page.zoomIn();
      await tester.pumpAndSettle();
    }
    expect(drawnSize(tester).height, closeTo(514, 0.5));
    await choose(tester, 'Hide device toolbar');
    expect(engine.layouts.last, isNull);
  });

  testWidgets('hiding the device toolbar, from its Close button or the … menu, '
      'releases the lock', (tester) async {
    await show(tester);
    await showSized(tester, '800', '600');
    await tap(tester, find.byTooltip('Lock aspect ratio'));
    await tap(tester, find.byTooltip('Close device toolbar'));
    expectNone(find.byKey(const Key('browser device toolbar')));
    await choose(tester, 'Show device toolbar');
    expectOne(find.byTooltip('Lock aspect ratio'));

    await tap(tester, find.byTooltip('Lock aspect ratio'));
    await choose(tester, 'Hide device toolbar');
    await choose(tester, 'Show device toolbar');
    expectOne(find.byTooltip('Lock aspect ratio'));
  });

  testWidgets('dragging an edge resizes the page within 240 to 3840 pixels, '
      'and the preset becomes Responsive', (tester) async {
    await openExample(tester, device: true);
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
    await openExample(tester, device: true);
    await tabTo(tester, find.byKey(const Key('viewport resize east')));
    await tester.sendKeyEvent(.arrowRight);
    await tester.pump();
    expect(fieldText(tester, 'viewport width'), '890');
    expectOne(find.text('890 × 514'));
    await tester.sendKeyDownEvent(.shiftLeft);
    await tester.sendKeyEvent(.arrowLeft);
    await tester.sendKeyUpEvent(.shiftLeft);
    await tester.pump();
    expect(fieldText(tester, 'viewport width'), '840');
    expectOne(find.text('840 × 514'));
    await tester.pump(const Duration(seconds: 1));
    expectNone(find.text('840 × 514'));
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

  testWidgets('a drag shows the viewport size over the page until it is '
      'released', (tester) async {
    await openExample(tester, device: true);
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

  testWidgets(
    'Capture screenshot saves the page and offers Attach to chat and Copy '
    'path, and a failed capture says so',
    (tester) async {
      await show(tester);
      await page.load(Uri.parse('https://example.com/docs'), person: true);
      await tester.pumpAndSettle();
      final copied = recordClipboard(tester);
      await tap(tester, find.byTooltip('Capture screenshot'));
      expect(engine.snapshots, 1);
      expect(captured, [(4, Uri.parse('https://example.com/docs'))]);
      expectOne(find.text('Screenshot saved'));
      await tap(tester, find.text('Copy path'));
      expect(copied, [
        '/app/browser-artifacts/browser-screenshot-example.com.png',
      ]);
      expectOne(find.text('Copied!'));
      await tap(tester, find.text('Attach to chat'));
      expect(attached, [
        '/app/browser-artifacts/browser-screenshot-example.com.png',
      ]);
      engine.snapshotError = StateError('no view');
      await tap(tester, find.byTooltip('Capture screenshot'));
      expect(errors.single, startsWith('Could not capture a screenshot'));
    },
  );

  testWidgets('Appearance sets the page to System, Light or Dark and keeps it '
      'for a parked page', (tester) async {
    await show(tester);
    await page.load(Uri.parse('https://example.com/docs'), person: true);
    await tester.pumpAndSettle();
    await tap(tester, find.byTooltip('More'));
    await tap(tester, find.text('Appearance'));
    await tap(tester, find.text('Dark'));
    expect(engine.appearances, [BrowserAppearance.dark]);
    expect(page.appearance, BrowserAppearance.dark);
    expect(page.memo.appearance, BrowserAppearance.dark);
    final again = BrowserPage((report, _) => engine = FakeBrowserEngine(report))
      ..restore(page.memo);
    addTearDown(again.dispose);
    expect(engine.appearances, [BrowserAppearance.dark]);
  });

  testWidgets('Float preview over chat hands the page to the floating player', (
    tester,
  ) async {
    floats = 0;
    await show(tester);
    await page.load(Uri.parse('https://example.com/docs'), person: true);
    await tester.pumpAndSettle();
    await tap(tester, find.byTooltip('Float preview over chat'));
    expect(floats, 1);
  });

  testWidgets('a page through the preview relay does not float', (
    tester,
  ) async {
    floats = 0;
    await show(tester, remote: true, relay: FakeSession());
    await page.load(Uri.parse('http://localhost:5173/'), person: true);
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('browser float')));
    expect(floats, 0);
  });

  testWidgets('a screenshot notice stays with the page it was taken of', (
    tester,
  ) async {
    await show(tester);
    await showTab(tester, page);
    await page.load(Uri.parse('https://example.com/docs'), person: true);
    await tester.pumpAndSettle();
    await tap(tester, find.byTooltip('Capture screenshot'));
    expectOne(find.text('Screenshot saved'));
    final other = newPage();
    addTearDown(other.dispose);
    await showTab(tester, other);
    expectNone(find.text('Screenshot saved'));
  });

  testWidgets('a screenshot that finishes after the page changed adds no '
      'notice to the other page and lets that one be captured', (tester) async {
    await show(tester);
    await showTab(tester, page);
    await page.load(Uri.parse('https://example.com/docs'), person: true);
    await tester.pumpAndSettle();
    final capturing = engine.snapshotGate = Completer<void>();
    await tester.tap(find.byTooltip('Capture screenshot'));
    await tester.pump();
    final other = newPage();
    addTearDown(other.dispose);
    await other.load(Uri.parse('https://example.com/other'), person: true);
    await showTab(tester, other);
    capturing.complete();
    await tester.pumpAndSettle();
    expect(captured, [(4, Uri.parse('https://example.com/docs'))]);
    expectNone(find.text('Screenshot saved'));
    await tap(tester, find.byTooltip('Capture screenshot'));
    expectOne(find.text('Screenshot saved'));
  });

  for (final (name, replace) in [('page', true), ('relay', false)]) {
    testWidgets('a hard reload whose relay opens after the $name changed '
        'reloads nothing', (tester) async {
      await show(tester);
      final relay = FakeSession();
      await showTab(tester, page, remote: true, relay: relay);
      await typeAddress(tester, 'localhost:3000');
      engine.navigated(BrowserStatus(url: Uri.parse('http://localhost:3000')));
      await tester.pumpAndSettle();
      final loads = engine.loads.length;
      final opening = relay.gates['preview open'] = Completer<void>();
      await choose(tester, 'Hard reload');
      late FakeBrowserEngine otherEngine;
      final other = BrowserPage(
        (report, _) => otherEngine = FakeBrowserEngine(report),
      );
      addTearDown(other.dispose);
      await other.load(Uri.parse('https://example.com/other'), person: true);
      await showTab(
        tester,
        replace ? other : page,
        remote: true,
        relay: replace ? relay : FakeSession(),
      );
      opening.complete();
      await tester.pumpAndSettle();
      expect((engine.hardReloads, otherEngine.hardReloads), (0, 0));
      if (replace) expect(engine.loads, hasLength(loads));
    });
  }
}
