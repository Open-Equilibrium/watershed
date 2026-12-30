import 'dart:io';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/theme/glass.dart';
import 'package:liquid/src/workspace/web/web_embed_view.dart';
import 'package:liquid/src/workspace/web/web_embeds.dart';
import 'package:liquid/src/workspace/web/web_engine.dart';
import 'package:liquid/src/workspace/web/web_reach.dart';
import 'package:liquid/src/workspace/workspace_state.dart';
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
      if (call.method == fails) throw PlatformException(code: 'web');
      return null;
    });
    addTearDown(() {
      messenger.setMockMethodCallHandler(_channel, null);
      WebEngine.here = Platform.isMacOS;
      WebEngine.view = view;
      Links.browse = browse;
      lookUp = look;
    });
  });

  Future<Object?> say(
    WidgetTester tester,
    String what,
    int id, [
    Map<String, Object?> more = const {},
  ]) async {
    Object? answer;
    await messenger.handlePlatformMessage(
      _channel.name,
      _codec.encodeMethodCall(MethodCall(what, {'id': id, ...more})),
      (data) => answer = _codec.decodeEnvelope(data!),
    );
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

  WebEmbed embed([int line = 0]) =>
      kit.workspace.webEmbeds.under(kit.page, paragraph(line))!;

  Future<void> press(WidgetTester tester, Finder what) async {
    await tester.tap(what);
    await tester.pumpAndSettle();
  }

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
    final loads = calls('load').length;
    expect(await may(tester, id, 'http://news.example/'), false);
    expect(embed().note, 'This website offers no encrypted connection.');
    expect(calls('load'), hasLength(loads));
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
    final area = kit.workspace.open.value!.area;
    final other = kit.change(mutation(.createPage, area: area, text: 'Other'));
    kit.workspace.open.value = OpenPage(area, other.page!);
    await tester.pumpAndSettle();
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
    kit.change(
      mutation(
        .pasteMarkdown,
        page: kit.page,
        view: kit.workspace.currentPage.value!.at(0)!.id,
        at: 6,
        text: '[the guide](https://docs.example/a)',
      ),
    );
    await tester.pumpAndSettle();
    kit.core.applied.clear();
    await tester.tapAt(
      lineField(tester).rectOf(const TextRange(start: 6, end: 9))!.center,
      buttons: kSecondaryButton,
    );
    await tester.pumpAndSettle();
    await press(tester, find.text('Open here'));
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
  });
}
