import 'dart:io';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/glass.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/web_linux.dart';
import 'package:liquid/src/workspace/web/web_embed_view.dart';
import 'package:liquid/src/workspace/web/web_embeds.dart';
import 'package:liquid/src/workspace/web/web_engine.dart';
import 'package:liquid/src/workspace/web/web_reach.dart';
import 'package:liquid/src/workspace/workspace_state.dart';
import 'package:liquid/src/workspace/section_block.dart' show readBackPause;
import 'package:liquid/src/workspace/section/section_links.dart';
import 'package:liquid/src/workspace/section/section_model.dart';

import 'capabilities_kit.dart';
import 'core_kit.dart';
import 'line_kit.dart';

const _codec = StandardMethodCodec();
const _channel = MethodChannel('liquid/web');

void main() {
  final kit = CoreKit();
  final messenger =
      TestWidgetsFlutterBinding.ensureInitialized().defaultBinaryMessenger;
  final asked = <(String, Map<Object?, Object?>)>[];
  final browsed = <String>[];
  String? fails;

  List<Object?> calls(String method, [String key = 'id']) => [
    for (final (name, args) in asked)
      if (name == method) args[key],
  ];

  setUp(() {
    asked.clear();
    browsed.clear();
    fails = null;
    final (view, look, browse) = (WebEngine.view, lookUp, Links.browse);
    WebEngine.here = true;
    WebEngine.view = (id) {
      expect(calls('open'), contains(id));
      return Text('page $id');
    };
    Links.browse = (url) async => browsed.add(url);
    lookUp = (host) async => switch (host) {
      'gone.example' => throw const SocketException('no such name'),
      _ when host.contains('inside') => [InternetAddress('10.0.0.7')],
      _ => [InternetAddress.tryParse(host) ?? InternetAddress('203.0.113.7')],
    };
    messenger.setMockMethodCallHandler(_channel, (call) async {
      asked.add((call.method, call.arguments as Map<Object?, Object?>));
      if (fails == 'unavailable' && call.method == 'open') {
        throw PlatformException(code: 'unavailable');
      }
      if (call.method == fails) throw PlatformException(code: 'web');
      return null;
    });
    addTearDown(() {
      messenger.setMockMethodCallHandler(_channel, null);
      WebEngine.here = Platform.isMacOS || Platform.isLinux;
      WebEngine.view = view;
      Links.browse = browse;
      lookUp = look;
    });
  });

  Future<Object?> send(String what, int id, Map<String, Object?> more) async {
    Object? answer;
    await messenger.handlePlatformMessage(
      _channel.name,
      _codec.encodeMethodCall(MethodCall(what, {'id': id, ...more})),
      (data) => answer = _codec.decodeEnvelope(data!),
    );
    return answer;
  }

  Future<Object?> say(
    WidgetTester tester,
    String what,
    int id, [
    Map<String, Object?> more = const {},
  ]) async {
    final answer = await send(what, id, more);
    await tester.pumpAndSettle();
    return answer;
  }

  Future<Object?> may(
    WidgetTester tester,
    int id,
    String url, {
    bool main = true,
  }) => say(tester, 'may', id, {'url': url, 'main': main});

  String section([int at = 0]) =>
      kit.workspace.currentPage.value!.at(at)!.block;

  String paragraph(int line) => kit.core
      .now(
        (bridge) => bridge.query(
          query: query(.section, page: kit.page, block: section()),
        ),
      )
      .section[line]
      .id;

  Future<int> open(WidgetTester tester, String url, [int line = 0]) async {
    await kit.workspace.webEmbeds.openHere(
      kit.page,
      section(),
      paragraph(line),
      (title: 'CRM', url: url),
    );
    await tester.pumpAndSettle();
    return calls('open').last! as int;
  }

  Future<BridgeApplied> add(WidgetTester tester, String url) async {
    final added = kit.change(
      mutation(
        .addEmbed,
        page: kit.page,
        embed: Embed(name: 'Stock', address: url),
      ),
    );
    await tester.pumpAndSettle();
    return added;
  }

  Future<int> load(WidgetTester tester) async {
    await tester.tap(find.text('Load'));
    await tester.pumpAndSettle();
    return calls('open').last! as int;
  }

  WebEmbed embed([int line = 0]) =>
      kit.workspace.webEmbeds.under(kit.page, paragraph(line))!;

  Future<void> press(WidgetTester tester, Finder what) async {
    await tester.tap(what);
    await tester.pumpAndSettle();
  }

  Future<void> link(WidgetTester tester, String url) async {
    kit.change(
      mutation(
        .pasteMarkdown,
        page: kit.page,
        view: kit.workspace.currentPage.value!.at(0)!.id,
        at: 6,
        text: '[the guide]($url)',
      ),
    );
    await tester.pumpAndSettle();
  }

  Future<void> onLink(WidgetTester tester, String choice) async {
    await tester.tapAt(
      lineField(tester).rectOf(const TextRange(start: 6, end: 9))!.center,
      buttons: kSecondaryButton,
    );
    await tester.pumpAndSettle();
    await press(tester, find.text(choice));
  }

  Future<void> showOther(WidgetTester tester) async {
    final area = kit.workspace.open.value!.area;
    final other = kit.change(mutation(.createPage, area: area, text: 'Other'));
    kit.workspace.open.value = OpenPage(area, other.page!);
    await tester.pumpAndSettle();
  }

  testWidgets('only a visible website can ask and leaving cancels', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Read')]);
    const url = 'https://news.example/';
    var id = await open(tester, url);
    await say(tester, 'at', id, {'url': url});
    Future<Object?> ask(String kind, {bool pressed = false}) =>
        send('dialog', id, {
          'kind': kind,
          'message': 'Continue?',
          'before': 'Initial',
          'pressed': pressed,
        });

    final first = ask('confirm');
    await tester.pumpAndSettle();
    expect(
      find.descendant(
        of: find.byType(Dialog),
        matching: find.textContaining('news.example'),
      ),
      findsOneWidget,
    );
    expect(find.text('Continue?'), findsOneWidget);
    expect(await ask('alert'), isNull);
    await press(tester, find.text('OK'));
    expect(await first, '');
    final next = ask('confirm', pressed: true);
    await tester.pumpAndSettle();
    expect(find.byType(Checkbox), findsNothing);
    await press(tester, find.text('Cancel'));
    expect(await next, isNull);
    final second = ask('prompt');
    await tester.pumpAndSettle();
    expect(find.text('Initial'), findsOneWidget);
    await press(tester, find.byType(Checkbox));
    await press(tester, find.text('OK'));
    expect(await second, 'Initial');
    expect(await ask('confirm'), isNull);
    await say(tester, 'at', id, {'url': url, 'committed': true});
    final closing = ask('alert');
    await tester.pumpAndSettle();
    expect(find.text('Continue?'), findsOneWidget);
    await kit.workspace.webEmbeds.close(embed());
    await tester.pumpAndSettle();
    expect(await closing, isNull);
    id = await open(tester, url);
    await say(tester, 'at', id, {'url': url});
    final last = ask('alert');
    await tester.pumpAndSettle();
    expect(find.text('Continue?'), findsOneWidget);
    await showOther(tester);
    expect(await last, isNull);
    expect(find.text('Continue?'), findsNothing);
    expect(await ask('confirm'), isNull);
  });

  testWidgets('a Linux website takes input in Full screen', (tester) async {
    WebEngine.view = (id) => LinuxWebView(id, key: ValueKey(id));
    await kit.show(tester, const [TextPart('Read ')], app: true);
    await add(tester, 'https://docs.example/');
    final id = await load(tester);
    expect(calls('place', 'covered').last, false);
    await press(tester, find.byTooltip('Full screen'));
    expect(calls('place', 'covered').last, false);
    expect(calls('place', 'hole').last, calls('place', 'page').last);
    await say(tester, 'at', id, {
      'url': 'https://docs.example/b',
      'back': true,
    });
    await press(tester, find.byTooltip('Back'));
    expect(find.text('Done'), findsOneWidget);
    await press(tester, find.byTooltip('More actions').last);
    await press(tester, find.text('Reload'));
    expect(calls('reload'), [id]);
    expect(calls('place', 'covered').last, false);
    await press(tester, find.text('Done'));
    expect(find.byTooltip('Full screen'), findsOneWidget);
  });

  testWidgets('a clipped Linux website leaves menus and dialogs clickable', (
    tester,
  ) async {
    final scroll = ScrollController();
    addTearDown(scroll.dispose);
    var width = 400.0;
    Widget area({bool covered = false, int id = 1}) => MaterialApp(
      theme: liquidTheme(.light),
      home: Stack(
        children: [
          SizedBox(
            width: width,
            height: 240,
            child: SingleChildScrollView(
              controller: scroll,
              child: SizedBox(
                height: 480,
                child: LinuxWebView(id, key: ValueKey(id)),
              ),
            ),
          ),
          IndexedStack(
            index: covered ? 0 : null,
            children: const [WebCover(child: SizedBox(width: 80, height: 20))],
          ),
        ],
      ),
    );
    Object? whenPainted;
    tester.binding.addPostFrameCallback((_) {
      tester.binding.addPostFrameCallback((_) {
        whenPainted = calls('place', 'page').last;
      });
    });
    await tester.pumpWidget(area());
    expect(calls('place', 'covered').last, false);
    scroll.jumpTo(90);
    await tester.pump();
    expect(whenPainted, [0, -90, 400, 480]);
    expect(calls('place', 'page').last, [0, -90, 400, 480]);
    expect(calls('place', 'hole').last, [0, 0, 400, 240]);
    scroll.jumpTo(159.5);
    await tester.pump();
    expect(calls('place', 'page').last, [0, -159, 400, 480]);
    width = 650;
    await tester.pumpWidget(area());
    expect(calls('place', 'page').last, [0, -159, 650, 480]);
    await tester.pumpWidget(area(covered: true));
    expect(calls('place', 'covered').last, true);
    await tester.pumpWidget(area(id: 2));
    expect(calls('place').last, 2);
    expect(calls('place', 'covered').last, false);
    await tester.pumpWidget(const SizedBox());
    expect(calls('place', 'hole').last, [0, 0, 0, 0]);
  });

  test('tells the internet, the own network and this device apart', () async {
    lookUp = (host) async => [
      for (final address in host.split(' ')) InternetAddress(address),
    ];
    for (final (reach, hosts) in <(WebReach, List<String>)>[
      (.internet, ['203.0.113.7', '172.32.0.1', '100.128.0.1', '2606:4700::1']),
      (
        .own,
        ['10.1.2.3', '172.16.0.1', '192.168.1.1', '100.64.0.1', 'fd00::1'],
      ),
      (.own, ['::ffff:10.0.0.1', '203.0.113.7 10.0.0.1', '64:ff9b::a00:1']),
      (.own, ['2002:a00:1::1']),
      (.never, ['127.0.0.1', '0.0.0.0', '169.254.169.254', '224.0.0.1', '::1']),
      (.never, ['fe80::1', '::ffff:127.0.0.1', '10.0.0.1 127.0.0.2', '::']),
      (.never, ['localhost', 'a.localhost', 'LOCALHOST.']),
    ]) {
      for (final host in hosts) {
        expect(await reachOf(host), reach, reason: host);
      }
    }
  });

  testWidgets('an unavailable engine leaves the browser as the only option', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Sales')]);
    fails = 'unavailable';
    await open(tester, 'https://news.example/');
    expect(embed().refused, isTrue);
    expect(calls('load'), isEmpty);
  });

  testWidgets('a network change retries a failed embed until closed', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Sales')]);
    const url = 'https://gone.example/';
    final id = await open(tester, url);
    expect(await may(tester, id, url), false);
    WebEmbeds.networkChanged();
    await tester.pumpAndSettle();
    expect(calls('load', 'url'), [url, url]);
    await say(tester, 'offline', embed().id!, {'why': 'offline'});
    expect(embed().id, isNull);
    WebEmbeds.networkChanged();
    await tester.pumpAndSettle();
    await may(tester, embed().id!, url);
    await kit.workspace.webEmbeds.close(embed());
    WebEmbeds.networkChanged();
    await tester.pumpAndSettle();
    expect(calls('load', 'url'), [url, url, url]);
  });

  testWidgets('a reload reports failed lookup and clears it on commit', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Sales')]);
    const url = 'https://gone.example/';
    final id = await open(tester, url);
    await say(tester, 'at', id, {'url': url});
    expect(await say(tester, 'may', id, {'url': url, 'reload': true}), false);
    expect(embed().note, contains('gone.example'));
    await say(tester, 'at', id, {'url': url});
    expect(embed().note, isNotNull);
    await say(tester, 'at', id, {'url': url, 'committed': true});
    expect(embed().note, isNull);
    expect(embed().elsewhere, isNull);
  });

  testWidgets('only encrypted websites of the internet are loaded', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Sales')]);
    const refused = [
      'http://192.168.1.1/',
      'https://192.168.1.1/',
      'https://10.0.0.1:8443/',
      'https://[fd00::1]/',
      'https://inside.example/',
      'http://127.0.0.1/',
      'https://localhost/',
      'https://localhost./',
      'https://gone.example/',
    ];
    for (final url in refused) {
      var id = await open(tester, url);
      expect(await may(tester, id, url), false, reason: url);
      expect(calls('close'), contains(id));
      expect(embed().note, isNotNull);
      id = await open(tester, 'https://news.example/');
      expect(await may(tester, id, 'https://news.example/'), true);
      expect(await may(tester, id, url, main: false), false, reason: url);
      expect(await may(tester, id, url), false, reason: 'redirect to $url');
      expect(embed().id, null);
      expect(calls('load', 'url').last, 'https://news.example/');
    }
    final id = await open(tester, 'http://news.example/');
    expect(await may(tester, id, 'http://news.example/'), false);
    expect(calls('load', 'url').last, 'https://news.example/');
    expect(await may(tester, id, 'https://news.example/'), true);
    expect(await may(tester, id, 'http://ads.example/', main: false), false);
    await say(tester, 'at', id, {'url': 'https://news.example/'});
    expect(await may(tester, id, 'http://192.168.1.1/'), false);
    expect(embed().note, contains('Only your browser opens it'));
    expect(embed().id, id);
    expect(
      await say(tester, 'may', id, {
        'url': 'http://inside.example/',
        'main': false,
        'pressed': true,
      }),
      false,
    );
    expect(embed().asks, isNull);
    expect(embed().elsewhere, 'http://inside.example/');
    expect(await may(tester, id, 'https://other.example/', main: false), true);
    await say(tester, 'upload', id, {'url': 'https://other.example/'});
    expect(embed().note, contains('choose a file'));
    expect(embed().elsewhere, 'https://other.example/');
    final loads = calls('load').length;
    expect(await may(tester, id, 'http://news.example/'), false);
    expect(embed().note, contains('no encrypted connection'));
    expect(calls('load'), hasLength(loads));
    await say(tester, 'may', id, {
      'url': 'http://news.example/',
      'main': true,
      'pressed': true,
    });
    expect(calls('load'), hasLength(loads + 1));
    expect(await may(tester, id, 'http://news.example/'), false);
    expect(calls('load'), hasLength(loads + 1));
  });

  testWidgets('at most three run, cookies clear all, and the tab ends them', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('a\nb\nc\nd')]);
    final web = kit.workspace.webEmbeds;
    final ids = [
      for (var line = 0; line < 4; line++)
        await open(tester, 'https://$line.example/', line),
    ];
    expect(calls('close'), [ids.first]);
    expect(embed().note, contains('three web pages run at a time'));
    final [store] = {...calls('open', 'store')}.toList();
    expect(store, startsWith('6C697175-6964-7765-'));
    expect(
      kit.core.now((bridge) => bridge.remembered(key: 'web store')),
      store,
    );
    final clearing = web.clearCookies(embed());
    expect(embed(1).note, null);
    await clearing;
    expect(calls('close'), ids);
    expect(asked.last.$1, 'clear');
    expect(asked.last.$2['store'], store);
    for (final line in [0, 1, 3]) {
      expect(embed(line).note, contains('website data are cleared'));
    }
    fails = 'clear';
    await web.clearCookies(embed());
    expect(embed().note, startsWith('Liquid could not clear the cookies'));
    await web.load(embed(1));
    web
      ..keep({kit.page, 'other'})
      ..keep({'other'});
    expect(calls('close'), hasLength(5));
    expect(web.under(kit.page, paragraph(0)), null);
  });

  testWidgets('a website ends with its paragraph, also behind another Page', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('a\nb\n\nc')]);
    final (page, text) = (kit.page, section());
    final view = kit.workspace.currentPage.value!.at(0)!.id;
    final ids = [
      for (final line in [0, 1, 3])
        await open(tester, 'https://$line.example/', line),
    ];
    final kept = embed(3);
    await showOther(tester);
    expect(calls('close'), isEmpty);
    kit.change(
      mutation(
        .editSection,
        page: page,
        block: text,
        edits: [edit(.splice, at: 1, end: 3)],
      ),
    );
    await tester.pumpAndSettle();
    expect(calls('close'), [ids[1]]);
    kit.change(mutation(.breakSection, page: page, view: view, at: 2));
    await tester.pumpAndSettle();
    expect(kept.id, ids.last);
    await kit.workspace.webEmbeds.openHere(page, text, 'gone', (
      title: 'Gone',
      url: 'https://gone.example/',
    ));
    await tester.pumpAndSettle();
    expect(calls('close').last, calls('open').last);
    kit.change(mutation(.deletePage, page: page));
    await tester.pumpAndSettle();
    expect(calls('close').toSet(), calls('open').toSet());
  });

  testWidgets('a website on a Page outside the tabs ends when one leaves it', (
    tester,
  ) async {
    final kit = CapsKit();
    await kit.show(
      tester,
      arrange: (core) => core.writeInto('Writing style', 'Read'),
    );
    final web = kit.workspace.webEmbeds;
    final style = kit.core.idOf('Writing style');
    Future<Object?> openOn(String page) async {
      final view = kit.core.ask(.views, page: page).views.first;
      final text = kit.core.ask(.section, page: page, block: view.block);
      await web.openHere(page, view.block, text.section.first.id, (
        title: 'CRM',
        url: 'https://crm.example/',
      ));
      await tester.pumpAndSettle();
      return calls('open').last;
    }

    for (final leave in [inSidebar('Code review'), find.text('Library')]) {
      await press(tester, find.byTooltip('Capabilities'));
      await press(tester, inSidebar('Writing style'));
      final id = await openOn(style);
      expect(calls('close'), isNot(contains(id)));
      await press(tester, leave);
      expect(calls('close'), contains(id));
    }
  });

  testWidgets('a link opens here for oneself, with the true host on top', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Read ')]);
    await link(tester, 'https://docs.example/a');
    kit.core.applied.clear();
    await onLink(tester, 'Open here');
    final id = calls('open').single! as int;
    expect(calls('load', 'url'), ['https://docs.example/a']);
    expect(find.text('docs.example · only for you'), findsOneWidget);
    final long = '${'docs.example.' * 6}evil.example';
    await may(tester, id, 'https://xn--docs.example/a');
    expect(find.text('xn--docs.example · only for you'), findsOneWidget);
    await say(tester, 'at', id, {'url': 'https://$long/', 'back': true});
    expect(find.textContaining('.evil.example · only for you'), findsOneWidget);
    await press(tester, find.byTooltip('Back'));
    expect(calls('back'), [id]);

    await say(tester, 'out', id, {'url': 'https://docs.example/new'});
    expect(browsed, ['https://docs.example/new']);
    const file = {'url': 'https://docs.example/f', 'file': 'a.csv'};
    await say(tester, 'out', id, file);
    expect(browsed, hasLength(1));
    expect(find.text('“a.csv” is not saved here.'), findsOneWidget);
    await press(tester, find.text('Open in browser'));
    expect(browsed.last, file['url']);
    for (final url in ['blob:https://docs.example/id', 'data:text/plain,x']) {
      await say(tester, 'out', id, {...file, 'url': url});
      await press(tester, find.text('Open in browser'));
      expect(browsed.last, 'https://$long/');
    }

    expect(webPagesShown.value, 1);
    await press(tester, find.byTooltip('Full screen'));
    expect(find.text('page $id'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.text('Done'), findsNothing);
    await press(tester, find.byTooltip('Full screen'));
    await say(tester, 'left', id);
    expect(find.text('Done'), findsNothing);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    expect(calls('focus'), [id]);
    await say(tester, 'gone', id, {'why': 'memory'});
    expect(calls('close'), [id]);
    expect(await may(tester, id, 'https://docs.example/a'), false);
    await press(tester, find.text('Load'));
    expect(calls('open'), hasLength(2));
    await press(tester, find.byTooltip('Close the web page'));
    expect(find.byType(WebEmbedView), findsNothing);
    expect(webPagesShown.value, 0);
    expect(kit.core.applied, isEmpty);

    await onLink(tester, 'Show as embed');
    expect(find.byType(WebEmbedBlock), findsOneWidget);
    expect(find.text('the guide'), findsOneWidget);
    expect(calls('open'), hasLength(2));
    await load(tester);
    expect(calls('load', 'url').last, 'https://docs.example/a');
  });

  testWidgets('reopening a Page leaves no space for a closed website', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Sales')]);
    final page = kit.workspace.open.value!;
    final block = await add(tester, 'https://crm.example/a');
    await load(tester);
    await tester.pump(const Duration(seconds: 2));
    await showOther(tester);
    kit.workspace.webEmbeds.keep({});
    kit.workspace.open.value = page;
    await tester.pumpAndSettle();
    expect(find.text('Load'), findsOneWidget);
    final below =
        tester.getBottomLeft(find.byType(WebEmbedView)) + const Offset(10, 50);
    expect(kit.workspace.currentPage.value!.blockAt(below), isNot(block.view));
  });

  testWidgets('a website keeps running in the smallest window and beside the '
      'outline, and ends with its Page', (tester) async {
    await kit.show(tester, const [TextPart('Plan\nDays\nFood\nRest')]);
    for (var line = 0; line < 3; line++) {
      editorOf(tester, 0).model.restyle(line, .heading1);
    }
    final page = kit.page;
    final days = await open(tester, 'https://days.example/', 1);
    final shown = embed(1);
    await add(tester, 'https://crm.example/a');
    final ids = [days, await load(tester)];
    for (final size in const [Size(400, 360), Size(1400, 900)]) {
      await tester.binding.setSurfaceSize(size);
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      kit.workspace.webEmbeds.fill(shown, full: true);
      await tester.pumpAndSettle();
      expect(find.text('Done').hitTestable(), findsOneWidget);
      await press(tester, find.text('Done'));
      expect(calls('close'), isEmpty);
    }
    await tester.pump(readBackPause);
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('outline dash 2')), findsOneWidget);
    kit.change(mutation(.deletePage, page: page));
    await tester.pumpAndSettle();
    expect(calls('close').toSet(), ids.toSet());
  });

  testWidgets('an embed loads after a press and ends when its Block changes', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Sales')]);
    final block = await add(tester, 'https://crm.example/a');
    expect(asked, isEmpty);
    expect(
      find.text('crm.example then sees your internet address.'),
      findsOneWidget,
    );
    final id = await load(tester);
    expect(await may(tester, id, 'https://crm.example/a'), true);
    await say(tester, 'at', id, {'url': 'https://crm.example/a'});
    expect(find.text('crm.example'), findsOneWidget);
    await press(tester, find.byTooltip('Close the web page'));
    expect(calls('close'), [id]);
    expect(find.text('Load'), findsOneWidget);

    final again = await load(tester);
    await press(
      tester,
      find.descendant(
        of: find.byType(WebEmbedView),
        matching: find.byTooltip('More actions'),
      ),
    );
    await press(tester, find.text('Edit address…'));
    final address = find.byKey(const Key('link address'));
    for (final refused in ['mailto:a@crm.example', 'https://me@crm.example']) {
      await tester.enterText(address, refused);
      await press(tester, find.text('Save'));
      expect(find.text(cannotEmbed), findsOneWidget);
    }
    expect(calls('close'), hasLength(1));
    await tester.enterText(address, 'crm.example/b');
    await press(tester, find.text('Save'));
    expect(calls('close'), [id, again]);
    expect(calls('load'), hasLength(2));
    final last = await load(tester);
    expect(calls('load', 'url').last, 'https://crm.example/b');
    kit.change(mutation(.removeView, page: kit.page, view: block.view));
    await tester.pumpAndSettle();
    expect(calls('close'), [id, again, last]);
  });

  testWidgets('an embed ends with its Block or address behind another Page', (
    tester,
  ) async {
    for (final change in [
      (BridgeApplied block) => mutation(
        .setEmbed,
        page: kit.page,
        block: block.block,
        embed: const Embed(name: 'Stock', address: 'https://b.example/'),
      ),
      (BridgeApplied block) =>
          mutation(.removeView, page: kit.page, view: block.view),
    ]) {
      await tester.pumpWidget(const SizedBox());
      await kit.show(tester, const [TextPart('Sales')]);
      final block = await add(tester, 'https://a.example/');
      final id = await load(tester);
      await showOther(tester);
      expect(calls('close'), isNot(contains(id)));
      kit.change(change(block));
      await tester.pumpAndSettle();
      expect(calls('close').last, id);
    }
  });

  testWidgets('an embed loaded again after a failed read ends with its tab', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Sales')]);
    await add(tester, 'https://a.example/');
    final id = await load(tester);
    kit.core.refuseNextQuery = .embed;
    kit.change(mutation(.addSection, page: kit.page, text: 'More'));
    await tester.pumpAndSettle();
    expect(calls('close'), [id]);
    final again = await load(tester);
    kit.workspace.webEmbeds.keep(const {});
    expect(calls('close'), [id, again]);
  });

  testWidgets('a link that cannot be an embed stays, and a notice says why', (
    tester,
  ) async {
    for (final url in [
      'https://me@crm.example/a',
      'https://crm.example/${'a' * 2000}',
    ]) {
      await kit.show(tester, const [TextPart('Read ')]);
      await link(tester, url);
      kit.core.applied.clear();
      final told = <String>[];
      kit.workspace.notify = (_, text, {undo, open, openLabel, until}) =>
          told.add(text);
      await onLink(tester, 'Show as embed');
      expect(told, [cannotEmbed]);
      expect(find.byType(WebEmbedBlock), findsNothing);
      expect(kit.core.applied, isEmpty);
    }
  });

  testWidgets('the own network asks once, and only who entered the address', (
    tester,
  ) async {
    const stock = 'http://192.168.1.20/stock';
    await kit.show(tester, const [TextPart('Sales')]);
    final mine = await add(tester, stock);
    var id = await load(tester);
    expect(await may(tester, id, stock), false);
    expect(find.textContaining('in the network you are in now'), findsOne);
    expect(find.textContaining('not encrypted'), findsOne);
    id = await load(tester);
    expect(calls('load', 'url').last, stock);
    expect(await may(tester, id, stock), true);
    expect(await may(tester, id, '$stock/frame', main: false), false);
    await say(tester, 'at', id, {'url': stock});
    expect(await may(tester, id, '$stock/frame', main: false), true);
    for (final other in ['http://192.168.1.21/', 'http://127.0.0.1/']) {
      expect(await may(tester, id, other, main: false), false, reason: other);
    }
    expect(await may(tester, id, 'https://news.example/'), true);
    await say(tester, 'at', id, {'url': 'https://news.example/'});
    expect(await may(tester, id, '$stock/frame', main: false), false);
    expect(await may(tester, id, 'https://inside.example/'), false);
    expect(find.textContaining('in the network you are in now'), findsOne);
    expect(find.textContaining('not encrypted'), findsNothing);
    await press(tester, find.byTooltip('Close the web page'));
    expect(find.textContaining('in the network you are in now'), findsNothing);
    await load(tester);
    expect(calls('load', 'url').last, stock);

    for (final step in [
      mutation(
        .copyBlock,
        page: kit.page,
        after: mine.view,
        source: kit.page,
        view: mine.view,
      ),
      mutation(.removeView, page: kit.page, view: mine.view),
    ]) {
      kit.change(step);
    }
    await tester.pumpAndSettle();
    id = await load(tester);
    expect(await may(tester, id, stock), false);
    expect(find.textContaining('the person who entered it'), findsOne);
    expect(find.text('Load'), findsNothing);
    expect(find.text('Open in browser'), findsOne);
  });

  testWidgets('a website that moves its own name inside gains nothing', (
    tester,
  ) async {
    const stock = 'http://192.168.1.20/stock';
    const site = 'https://news.example/';
    await kit.show(tester, const [TextPart('Sales')]);
    final mine = await add(tester, stock);
    var id = await load(tester);
    expect(await may(tester, id, stock), false);
    id = await load(tester);
    expect(await may(tester, id, stock), true);
    kit.change(mutation(.removeView, page: kit.page, view: mine.view));
    await add(tester, site);
    id = await load(tester);
    expect(await may(tester, id, site), true);
    await say(tester, 'at', id, {'url': site});
    lookUp = (host) async => [
      InternetAddress(host == 'news.example' ? '10.0.0.9' : host),
    ];
    expect(await may(tester, id, '$stock/frame', main: false), false);
    expect(await may(tester, id, stock), false);
    expect(await may(tester, id, 'http://192.168.1.21/'), false);
    expect(find.textContaining('in the network you are in now'), findsNothing);
  });

  testWidgets('a public address never leads into the own network', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Sales')]);
    await add(tester, 'https://news.example/');
    final id = await load(tester);
    expect(await may(tester, id, 'https://news.example/'), true);
    expect(await may(tester, id, 'http://192.168.1.20/stock'), false);
    expect(find.textContaining('Only your browser opens it'), findsOne);
    expect(find.text('Load'), findsNothing);
  });
}
