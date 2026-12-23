import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/browser/browser_engine.dart';
import 'package:liquid/src/browser/browser_profiles.dart';
import 'package:liquid/src/browser/browser_webkit.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  const channel = MethodChannel('liquid/browser');
  final messenger =
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  late List<MethodCall> calls;
  late List<(BrowserStatus, bool)> told;
  late WebKitBrowserEngine engine;
  late int id;

  Future<Object?> native(String method, Map<String, Object?> told) async {
    Object? answer;
    await messenger.handlePlatformMessage(
      channel.name,
      channel.codec.encodeMethodCall(MethodCall(method, {'id': id, ...told})),
      (reply) => answer = channel.codec.decodeEnvelope(reply!),
    );
    return answer;
  }

  Future<void> status({
    String? url,
    String? title,
    bool loading = false,
    bool finished = false,
    Map<String, Object?> failure = const {},
  }) => native('status', {
    'url': ?url,
    'title': ?title,
    'loading': loading,
    'back': false,
    'forward': false,
    'finished': finished,
    ...failure,
  });

  setUp(() {
    calls = [];
    told = [];
    messenger.setMockMethodCallHandler(channel, (call) async {
      calls.add(call);
      return null;
    });
    engine = WebKitBrowserEngine(
      (status, {finished = false}) => told.add((status, finished)),
      'default',
    );
    id = (calls.single.arguments as Map<Object?, Object?>)['id']! as int;
    addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
  });

  test('a page tells its address while it loads and its title once it is '
      'there', () async {
    await native('status', {'wished': 'https://a.dev/', 'loading': true});
    expect(told.single.$1.url, isNull);
    expect(told.single.$1.wished, Uri.parse('https://a.dev/'));
    told.clear();
    await status(url: 'https://a.dev/', title: 'Before', loading: true);
    expect(told.last.$1.loading, isTrue);
    expect(told.last.$1.title, isNull);
    await status(url: 'https://a.dev/', finished: true);
    await status(url: 'https://a.dev/', title: 'Docs');
    expect(told.last.$1.title, 'Docs');
    expect(told.map((each) => each.$2), [false, true, false]);
  });

  test('a page tells when it plays sound and is muted by its own id', () async {
    final sounds = <bool>[];
    engine.audible.listen(sounds.add);
    await native('audible', {'on': true});
    await engine.mute(on: true);
    expect(calls.last.method, 'mute');
    expect(calls.last.arguments, {'id': id, 'on': true});
    await native('audible', {'on': false});
    expect(sounds, [true, false]);
  });

  test(
    'a failed page keeps its reason and address until the next load',
    () async {
      await status(
        url: 'https://a.dev/',
        finished: true,
        failure: {
          'code': -1004,
          'reason': 'Refused',
          'failed': 'http://localhost:1/',
        },
      );
      expect(told.last.$1.failure?.name, 'ERR_CONNECTION_REFUSED');
      expect(told.last.$1.url, Uri.parse('https://a.dev/'));
      expect(told.last.$1.wished, Uri.parse('http://localhost:1/'));
      await status(url: 'https://a.dev/', title: 'Before');
      expect(told, hasLength(1));
      await status(url: 'https://b.dev/', loading: true);
      expect(told.last.$1.failure, isNull);
    },
  );

  test('the question about an unencrypted website brings its words, and the '
      'answer goes back', () async {
    engine.requests.listen((request) {
      if (request is! BrowserDialog) return;
      expect(request.kind, BrowserDialogKind.unencrypted);
      expect(request.title, 'huts.example is not encrypted');
      expect(request.action, 'Load anyway');
      expect(request.url, Uri.parse('http://huts.example/in'));
      request.answer(accept: true);
    });
    final answer = await native('dialog', {
      'kind': 'unencrypted',
      'host': 'huts.example',
      'text': 'Others can read it.',
      'filled': '',
      'again': false,
      'silence': false,
      'focused': true,
      'title': 'huts.example is not encrypted',
      'action': 'Load anyway',
      'url': 'http://huts.example/in',
    });
    expect((answer! as Map<Object?, Object?>)['accept'], isTrue);
    final allowed = BrowserProfileData.allowed.first;
    await native('allowed', {'profile': 'default', 'host': 'huts.example'});
    expect(await allowed, (profile: 'default', host: 'huts.example'));
  });

  test('a load that was only stopped is no failure', () async {
    await status(
      url: 'https://a.dev/',
      finished: true,
      failure: {'code': -999, 'reason': 'cancelled'},
    );
    expect(told.last.$1.failure, isNull);
    expect(told.last.$1.url, Uri.parse('https://a.dev/'));
  });

  test('a new page is refused unless Liquid gives it a place', () async {
    final asked = {
      'view': -1,
      'url': 'https://id.dev/',
      'window': true,
      'relay': 5173,
    };
    expect(await native('popup', asked), isNull);
    engine.requests.listen((request) {
      final popup = request as BrowserPopup;
      expect(popup.url, Uri.parse('https://id.dev/'));
      expect(popup.asking, Uri.parse('https://a.dev/'));
      expect(popup.relayPort, 5173);
      popup
        ..place = popup.window ? .window : null
        ..remote = true;
    });
    asked['asking'] = 'https://a.dev/';
    expect(await native('popup', asked), {'place': 'window', 'remote': true});
    expect(await native('popup', {...asked, 'window': false}), isNull);
    expect(engine.windows, 1);
    await native('windowClosed', {});
    expect(engine.windows, 0);
  });

  test('a page’s dialog waits for the answer, and is refused once it or its '
      'page ends', () async {
    final asked = {
      'kind': 'prompt',
      'host': 'a.dev',
      'text': 'Name',
      'filled': 'Ada',
      'again': true,
      'silence': false,
      'focused': true,
    };
    final dialogs = <BrowserDialog>[];
    engine.requests.listen((request) => dialogs.add(request as BrowserDialog));
    final first = native('dialog', asked);
    await pumpEventQueue();
    final BrowserDialog(:kind, :host, :text, :filled, :again, :focused) =
        dialogs.single;
    expect(
      (kind, host, text, filled, again, focused),
      (BrowserDialogKind.prompt, 'a.dev', 'Name', 'Ada', true, true),
    );
    dialogs.single
      ..filled = 'Grace'
      ..silence = true
      ..answer(accept: true);
    Map<String, Object?> answer(
      bool accept,
      String text,
      bool silence,
      bool taken,
    ) => {'accept': accept, 'text': text, 'silence': silence, 'taken': taken};
    expect(await first, answer(true, 'Grace', true, false));
    final second = native('dialog', {...asked, 'silence': true});
    await pumpEventQueue();
    expect(dialogs.last.silence, isTrue);
    dialogs.last.filled = 'Gra';
    await native('dialogEnded', {});
    expect(await second, answer(false, 'Gra', true, true));
    final third = native('dialog', asked);
    await pumpEventQueue();
    engine.dispose();
    expect(await third, answer(false, 'Ada', false, false));
  });

  test('a page another page opened keeps its own view, loads the address it '
      'was opened with letter for letter and can close itself', () async {
    late BrowserEngine opened;
    engine.requests.listen((request) {
      final popup = (request as BrowserPopup)..place = .tab;
      opened = popup.engine((_, {finished = false}) {});
    });
    const url = 'https://id.dev/%7eada';
    calls.clear();
    await native('popup', {'view': -7, 'url': url, 'window': false});
    expect(calls, isEmpty);
    await opened.load(Uri.parse(url), person: true);
    expect(calls.single.arguments, {'id': -7, 'url': url, 'person': true});
    final asks = <BrowserRequest>[];
    opened.requests.listen(asks.add);
    id = -7;
    await native('closed', {});
    expect(asks.single, isA<BrowserLeft>());
    opened.dispose();
  });

  test('a view tells how far its page reaches and is told so before it '
      'loads', () async {
    calls.clear();
    unawaited(engine.limit((port: null)));
    unawaited(engine.limit((port: 5173)));
    await engine.load(Uri.parse('https://a.dev/'), person: false);
    expect(calls.map((call) => (call.arguments as Map)..remove('id')), [
      {'reach': <String, Object?>{}},
      {
        'reach': {'port': 5173},
      },
      {'url': 'https://a.dev/', 'person': false},
    ]);
    await status(url: 'https://a.dev/');
    expect(told.last.$1.reach, isNull);
    await status(
      url: 'https://a.dev/',
      failure: {'reach': <String, Object?>{}},
    );
    expect(told.last.$1.reach, (port: null));
    await status(
      url: 'https://a.dev/',
      failure: {
        'reach': {'port': 80},
      },
    );
    expect(told.last.$1.reach, (port: 80));
  });

  test('each address keeps the port told for it', () async {
    Future<(Uri?, BrowserReach)> shown(Map<String, Object?> more) async {
      await status(
        url: 'https://a.dev/',
        failure: {
          'reach': {'port': 80},
          ...more,
        },
      );
      final BrowserStatus(:address, :addressReach) = told.last.$1;
      return (address, addressReach);
    }

    const typed = 'http://localhost:9200/';
    final wished = {
      'wished': typed,
      'wishedReach': {'port': 9200},
    };
    final a = Uri.parse('https://a.dev/');
    expect(await shown(wished), (Uri.parse(typed), (port: 9200)));
    const cancelled = {
      'code': -999,
      'reason': 'cancelled',
      'failed': 'http://localhost:1/',
      'failedReach': {'port': 1},
    };
    expect(await shown({...wished, ...cancelled}), (
      Uri.parse(typed),
      (port: 9200),
    ));
    expect(await shown({...cancelled, 'code': -1004}), (
      Uri.parse('http://localhost:1/'),
      (port: 1),
    ));
    expect(await shown({'code': 9, 'reason': 'stopped'}), (a, (port: 80)));
  });

  test('a refused loopback address reaches the page’s tab', () async {
    final asks = <BrowserRequest>[];
    engine.requests.listen(asks.add);
    await native('request', {
      'kind': 'loopback',
      'url': 'http://localhost:9200/',
    });
    expect(
      (asks.single as BrowserRefused).url,
      Uri.parse('http://localhost:9200/'),
    );
  });

  test('a page opens in its profile, and one that cannot loads nowhere '
      'else', () async {
    expect(calls.single.method, 'open');
    expect(calls.single.arguments, {'id': id, 'profile': 'default'});
    messenger.setMockMethodCallHandler(channel, (call) async {
      calls.add(call);
      if (call.method == 'open') throw PlatformException(code: 'profile');
      return null;
    });
    final refused = WebKitBrowserEngine((_, {finished = false}) {}, 'gone');
    await expectLater(
      refused.load(Uri.parse('https://a.dev/'), person: true),
      throwsA(isA<PlatformException>()),
    );
    expect(calls.map((call) => call.method), isNot(contains('load')));
    refused.dispose();
  });

  test('a closed page hears nothing more', () async {
    engine.dispose();
    await status(url: 'https://a.dev/', loading: true);
    expect(told, isEmpty);
    expect(calls.last.method, 'close');
  });
}
