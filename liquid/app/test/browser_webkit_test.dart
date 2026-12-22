import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/browser/browser_engine.dart';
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
    final asked = {'view': -1, 'url': 'https://id.dev/', 'window': true};
    expect(await native('popup', asked), isNull);
    engine.requests.listen((request) {
      final popup = request as BrowserPopup;
      expect(popup.url, Uri.parse('https://id.dev/'));
      expect(popup.asking, Uri.parse('https://a.dev/'));
      popup
        ..place = popup.window ? BrowserPlace.window : null
        ..remote = true
        ..relayPort = 5173;
    });
    asked['asking'] = 'https://a.dev/';
    expect(await native('popup', asked), {
      'place': 'window',
      'remote': true,
      'relay': 5173,
    });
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
    dialogs.single.answer((accept: true, text: 'Grace', silence: true));
    expect(await first, {'accept': true, 'text': 'Grace', 'silence': true});
    const refused = {'accept': false, 'text': '', 'silence': false};
    final second = native('dialog', asked);
    await pumpEventQueue();
    await native('dialogEnded', {});
    expect(await second, refused);
    final third = native('dialog', asked);
    await pumpEventQueue();
    engine.dispose();
    expect(await third, refused);
  });

  test('a page another page opened keeps its own view, loads the address it '
      'was opened with letter for letter and can close itself', () async {
    late BrowserEngine opened;
    engine.requests.listen((request) {
      final popup = (request as BrowserPopup)..place = BrowserPlace.tab;
      opened = popup.engine((_, {finished = false}) {});
    });
    const url = 'https://id.dev/%7eada';
    calls.clear();
    await native('popup', {'view': -7, 'url': url, 'window': false});
    expect(calls, isEmpty);
    await opened.load(Uri.parse(url));
    expect(calls.single.arguments, {'id': -7, 'url': url});
    final asks = <BrowserRequest>[];
    opened.requests.listen(asks.add);
    id = -7;
    await native('closed', {});
    expect(asks.single, isA<BrowserLeft>());
    opened.dispose();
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
      refused.load(Uri.parse('https://a.dev/')),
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
