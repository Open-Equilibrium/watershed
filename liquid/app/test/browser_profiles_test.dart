import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/browser/browser_defaults.dart';
import 'package:liquid/src/browser/browser_history.dart';
import 'package:liquid/src/browser/browser_profiles.dart';
import 'package:liquid/src/settings/client_pages.dart';

import 'focus_kit.dart';

const _work = 'aaaaaaaa-0000-4000-8000-000000000001';
const _home = 'aaaaaaaa-0000-4000-8000-000000000002';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  const channel = MethodChannel('liquid/browser');
  final messenger =
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  late List<(String, String?)> calls;
  late Set<String> refused;
  var here = true;

  setUp(() {
    calls = [];
    refused = {};
    here = true;
    messenger.setMockMethodCallHandler(channel, (call) async {
      final args = call.arguments as Map<Object?, Object?>?;
      if (call.method != 'sites') {
        calls.add((call.method, args?['profile'] as String?));
      }
      if (refused.contains(call.method)) throw PlatformException(code: 'used');
      return call.method == 'hasProfiles' ? here : null;
    });
  });
  tearDown(() {
    messenger.setMockMethodCallHandler(channel, null);
    BrowserProfiles.supported.value = true;
  });

  List<String> names(BrowserProfiles profiles) => [
    for (final profile in profiles.all) profile.name,
  ];

  test('new profiles get names of their own, up to 24', () {
    var profiles = const BrowserProfiles();
    expect(names(profiles), ['Default', 'Incognito']);
    profiles = profiles.withNew().withNew();
    expect(names(profiles).skip(2), ['New profile', 'New profile 2']);
    for (var number = 0; number < 30; number++) {
      profiles = profiles.withNew();
    }
    expect(profiles.own, hasLength(24));
    expect({for (final profile in profiles.own) profile.id}, hasLength(24));
    final first = profiles.own.first.id;
    expect(profiles.renamed(first, ' ' * 9).nameOf(first), 'New profile');
    expect(profiles.renamed(first, 'x' * 99).nameOf(first), 'x' * 48);
  });

  test('profiles survive a round trip, and nothing but a profile of its own '
      'comes out of a changed file', () {
    const saved = BrowserProfiles(
      own: [BrowserProfile(_work, 'Work')],
      start: _work,
      leaving: [_home],
    );
    final read = BrowserProfiles.fromJson(saved.toJson());
    expect(names(read), ['Default', 'Incognito', 'Work']);
    expect(read.start, _work);
    expect(read.leaving, [_home]);
    final changed = BrowserProfiles.fromJson({
      'own': [
        {'id': 'default', 'name': 'Mine'},
        {'id': '../$_home', 'name': 'Path'},
        {'id': _work, 'name': ' '},
        {'id': _home, 'name': 'Home'},
        {'id': _home, 'name': 'Twice'},
        7,
      ],
      'start': 'incognito',
      'leaving': [_home, 'default', 7],
    });
    expect(names(changed), ['Default', 'Incognito', 'Home']);
    expect(changed.start, 'default', reason: 'Incognito never starts pages');
    expect(changed.leaving, isEmpty, reason: 'a kept profile is not deleted');
  });

  test('a removed profile’s data goes at the next start when its pages still '
      'used it', () async {
    const saved = BrowserProfiles(leaving: [_work, _home]);
    final gone = <String>[];
    refused = {'deleteProfile'};
    await BrowserProfileData.start(saved, gone.add);
    expect(gone, isEmpty);
    refused = {};
    await BrowserProfileData.start(saved, gone.add);
    expect(gone, [_work, _home]);
  });

  test('a website allowed in a profile is saved with it, one of Incognito is '
      'not, and WebKit is told of every change', () async {
    final told = <String, Object?>{};
    messenger.setMockMethodCallHandler(channel, (call) async {
      if (call.method != 'sites') return null;
      final args = call.arguments as Map<Object?, Object?>;
      told['${args['profile']}'] = (args['name'], args['hosts']);
      return null;
    });
    final settings = ChatSettingsController(
      const ChatSettings(
        browser: BrowserDefaults(
          profiles: BrowserProfiles(own: [BrowserProfile(_work, 'Work')]),
        ),
      ),
    );
    final listening = settings.keepBrowserPermissions();
    addTearDown(listening.cancel);
    for (final (profile, host) in [
      (_work, 'huts.example'),
      (_work, 'forum.example'),
      (_work, 'huts.example'),
      ('incognito', 'shop.example'),
      (_home, 'gone.example'),
    ]) {
      BrowserProfileData.allow((profile: profile, host: host));
    }
    final profiles = settings.value.browser.profiles;
    expect(profiles.plainOf(_work), ['huts.example', 'forum.example']);
    expect(profiles.plainOf('default'), isEmpty);
    expect(profiles.plainOf('incognito'), ['shop.example']);
    expect(profiles.plainOf(_home), isEmpty);
    await pumpEventQueue();
    expect(told['incognito'].toString(), '(null, [shop.example])');
    expect(told[_work].toString(), '(Work, [huts.example, forum.example])');

    final read = BrowserProfiles.fromJson(profiles.toJson());
    expect(read.plainOf(_work), ['huts.example', 'forum.example']);
    expect(read.plainOf('incognito'), isEmpty);
    expect(profiles.without(_work).plainOf(_work), isEmpty);
    settings.changeBrowserProfiles(
      (profiles) => profiles.withoutPlain('incognito', 'shop.example'),
    );
    await pumpEventQueue();
    expect(told['incognito'].toString(), '(null, [])');
    settings.changeBrowserProfiles((profiles) => profiles.without(_work));
    await pumpEventQueue();
    expect(told[_work].toString(), '(null, [])');
  });

  test('a profile keeps its last 500 allowed websites', () {
    var profiles = const BrowserProfiles();
    for (var number = 0; number < 510; number++) {
      profiles = profiles.withPlain('default', '$number.example');
    }
    expect(profiles.plainOf('default'), hasLength(500));
    expect(profiles.plainOf('default').first, '10.example');
  });

  Future<ChatSettingsController> show(WidgetTester tester) async {
    final settings = ChatSettingsController(
      const ChatSettings(
        browser: BrowserDefaults(
          profiles: BrowserProfiles(own: [BrowserProfile(_work, 'Work')]),
        ),
      ),
    );
    await pumpApp(
      tester,
      Scaffold(body: ChatPane(settings: settings)),
      size: const Size(1000, 2400),
    );
    return settings;
  }

  testWidgets('Settings lists the websites a profile loads unencrypted and '
      'takes one back', (tester) async {
    final settings = await show(tester);
    settings.changeBrowserProfiles(
      (profiles) => profiles
          .withPlain(_work, 'huts.example')
          .withPlain(_work, 'forum.example'),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Work options'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Unencrypted websites'));
    await tester.pumpAndSettle();
    expectOne(find.text('Unencrypted websites in “Work”'));
    await tester.tap(find.byTooltip('Remove huts.example'));
    await tester.pumpAndSettle();
    expectNone(find.text('huts.example'));
    expectOne(find.text('forum.example'));
    expect(settings.value.browser.profiles.plainOf(_work), ['forum.example']);
  });

  testWidgets('Settings adds, renames, chooses, clears and removes a profile', (
    tester,
  ) async {
    final settings = await show(tester);
    BrowserProfiles profiles() => settings.value.browser.profiles;
    Future<void> choose(String profile, String action) async {
      await tap(tester, find.byTooltip('$profile options'));
      await tap(tester, find.text(action));
    }

    await tap(tester, find.text('Add profile'));
    expect(names(profiles()).last, 'New profile');
    await tester.enterText(
      find.widgetWithText(TextField, 'New profile'),
      'Ana',
    );
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    expect(names(profiles()).last, 'Ana');

    await choose('Work', 'Set as default');
    expect(profiles().start, _work);

    await choose('Default', 'Clear cookies and cache');
    expect(calls, isEmpty);
    await tap(tester, find.text('Clear data'));
    expect(calls, [('clearProfile', 'default')]);
    await tap(tester, find.byTooltip('Default options'));
    expectNone(find.text('Remove profile and data'));
    await key(tester, .escape);

    refused = {'clearProfile', 'deleteProfile'};
    await choose('Work', 'Remove profile and data');
    await tap(tester, find.text('Remove profile'));
    expectOne(find.text('Profile data could not be deleted. Try again.'));
    expect(names(profiles()), contains('Work'));
    refused = {'deleteProfile'};
    final history = browserHistories.of('p');
    for (final profile in [_work, 'default']) {
      history.visit(
        Uri.parse('https://a.dev/'),
        null,
        DateTime(2026),
        profile: profile,
      );
    }
    await tap(tester, find.text('Remove profile'));
    expect(history.recent(_work), isEmpty);
    expect(history.recent('default'), hasLength(1));
    expectNone(find.text('Remove “Work”?'));
    expect(names(profiles()), isNot(contains('Work')));
    expect(profiles().start, 'default');
    expect(profiles().leaving, [_work]);
  });

  testWidgets('an older macOS keeps the Browser it has and says why', (
    tester,
  ) async {
    here = false;
    await BrowserProfileData.start(const BrowserProfiles(), (_) {});
    final settings = await show(tester);
    expectOne(find.text(browserProfilesNeed));
    await tester.tap(find.text('Add profile'));
    await tester.pumpAndSettle();
    final profiles = settings.value.browser.profiles.startingWith(_work);
    expect(names(profiles), ['Default']);
    expect(profiles.start, 'default');
    expect(profiles.own, hasLength(1), reason: 'the settings stay as saved');
  });
}
