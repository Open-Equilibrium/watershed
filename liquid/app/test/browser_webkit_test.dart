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

  Future<void> native(String method, Map<String, Object?> told) =>
      messenger.handlePlatformMessage(
        channel.name,
        channel.codec.encodeMethodCall(MethodCall(method, {'id': id, ...told})),
        null,
      );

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
    );
    id = (calls.single.arguments as Map<Object?, Object?>)['id']! as int;
    addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
  });

  test('a page tells its address while it loads and its title once it is '
      'there', () async {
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
      expect(told.last.$1.url, Uri.parse('http://localhost:1/'));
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

  test('a closed page hears nothing more', () async {
    engine.dispose();
    await status(url: 'https://a.dev/', loading: true);
    expect(told, isEmpty);
    expect(calls.last.method, 'close');
  });
}
