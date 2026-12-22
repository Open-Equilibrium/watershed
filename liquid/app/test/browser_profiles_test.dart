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
      calls.add((call.method, args?['profile'] as String?));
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
    await tester.testTextInput.receiveAction(TextInputAction.done);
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
    await key(tester, LogicalKeyboardKey.escape);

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
