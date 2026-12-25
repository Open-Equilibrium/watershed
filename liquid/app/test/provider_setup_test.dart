import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/link_address.dart';
import 'package:liquid/src/rust/api/provider_setup.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/settings/providers_pane.dart';
import 'package:liquid/src/system_open.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

const _command = 'npm install -g @openai/codex';
const _signInPage = 'https://auth.example.com/authorize?state=1';

BridgeSetupOffer _offer({
  bool installed = true,
  bool signedIn = false,
  bool canInstall = true,
  bool canSignIn = true,
  bool canSignOut = true,
  BridgeSetupNeed? missing,
  String? installCommand = _command,
}) => BridgeSetupOffer(
  installed: installed,
  signedIn: signedIn,
  canInstall: canInstall,
  canSignIn: canSignIn,
  missing: missing,
  installCommand: installCommand,
  signInCommand: 'codex login',
  docs: 'https://docs.example.com/codex',
  canSignOut: canSignOut,
);

final _notInstalled = _offer(installed: false, missing: .install);
final _signedOut = _offer(missing: .signIn);
final _signedIn = _offer(signedIn: true);

BridgeProviderStatus _status(
  BridgeSetupOffer? setup, {
  String instance = 'codex',
  String driver = 'codex',
  String name = 'Codex',
  bool enabled = true,
  List<String>? models,
  bool removable = false,
  BridgeUnusedHome? unused,
}) => BridgeProviderStatus(
  instance: instance,
  driver: driver,
  name: name,
  enabled: enabled,
  status: .warning,
  headline: 'Needs attention',
  setup: setup,
  customModels: models,
  removable: removable,
  unusedHome: unused,
);

BridgeProviderSetup _installs(
  BridgeInstallPhase phase, {
  int done = 0,
  int? total,
  String? message,
}) => BridgeProviderSetup(
  install: BridgeProviderInstall(
    phase: phase,
    operation: phase == .idle ? null : 'op-1',
    downloadedBytes: done,
    totalBytes: total,
    message: message,
  ),
);

BridgeProviderSetup _signs(
  BridgeSignInPhase phase, {
  String? flow = 'flow-1',
  String? message,
  List<BridgeSignInMethod> methods = const [],
  BridgeSignInStep? step,
}) => BridgeProviderSetup(
  signIn: BridgeProviderSignIn(
    phase: phase,
    flow: flow,
    message: message,
    methods: methods,
    step: step,
  ),
);

BridgeProviderSetup _waits(BridgeSignInStep? step, {String? message}) =>
    _signs(.waiting, step: step, message: message);

BridgeSignInStep _browser({
  bool consent = false,
  String url = _signInPage,
  BridgePastedBack? paste,
}) => BridgeSignInStep(
  kind: .browser,
  id: 'step-1',
  url: url,
  consent: consent,
  paste: paste,
);

const _idleInstall = BridgeInstallPhase.idle;
const _idleSignIn = BridgeSignInPhase.idle;

void main() {
  late FakeAgentHost host;
  late int changes;
  late List<String> opened;
  var openExit = 0;

  setUp(() {
    host = FakeAgentHost();
    changes = 0;
    opened = [];
    openExit = 0;
    runOpener = (program, arguments) async {
      opened.addAll(arguments);
      return ProcessResult(0, openExit, '', '');
    };
  });
  tearDown(() => runOpener = Process.run);

  Future<void> show(
    WidgetTester tester,
    List<BridgeProviderStatus> statuses, {
    BridgeProviderSetup? setup,
    Size size = const Size(1250, 1800),
  }) async {
    host.providerStatusList = statuses;
    if (setup != null) host.setUpNow(statuses.first.instance, setup);
    await pumpApp(
      tester,
      Scaffold(
        body: ProvidersPane(
          host: host,
          place: 'Mac mini',
          onChanged: () => changes++,
        ),
      ),
      size: size,
    );
    await tester.pumpAndSettle();
  }

  Future<void> now(WidgetTester tester, BridgeProviderSetup setup) async {
    host.setUpNow('codex', setup);
    await tester.pumpAndSettle();
  }

  Future<void> press(WidgetTester tester, Finder target) async {
    await tabTo(tester, target);
    await key(tester, .enter);
  }

  Finder button(String label) => find.widgetWithText(SecondaryButton, label);

  bool enabled(WidgetTester tester, String label) =>
      tester
          .getSemantics(find.bySemanticsLabel(label))
          .getSemanticsData()
          .flagsCollection
          .isEnabled
          .toBoolOrNull() ??
      false;

  group('installation', () {
    testWidgets('names what runs and where before a click starts it, and '
        'follows it to the end', (tester) async {
      await show(tester, [
        _status(_notInstalled),
      ], setup: _installs(_idleInstall));
      expectOne(find.text('Not installed.'));
      expectOne(find.text('Runs on Mac mini:'));
      expectOne(find.text(_command));
      expectNone(find.text('Sign in'));
      expect(host.calls, isNot(contains('install codex')));

      await tap(tester, find.text('Install Codex'));
      expect(host.calls, contains('install codex'));
      await now(
        tester,
        _installs(.downloading, done: 12345678, total: 40000000),
      );
      expectOne(find.text('Downloading 12.3 MB of 40.0 MB.'));
      expectNone(find.text('Install Codex'));
      await now(tester, _installs(.extracting));
      expectOne(find.text('Extracting Codex.'));
      await now(tester, _installs(.verifying));
      expectOne(find.text('Checking Codex.'));

      host.providerStatusList = [_status(_signedOut)];
      await now(tester, _installs(.succeeded));
      expect(host.refreshedProviders, ['codex']);
      expect(changes, 1);
      expectOne(find.text('Sign in on Mac mini.'));
      expectNone(find.text(_command));
    });

    testWidgets('can be cancelled, and tells why it failed next to Retry', (
      tester,
    ) async {
      await show(tester, [
        _status(_notInstalled),
      ], setup: _installs(.downloading, done: 1000000));
      expectOne(find.text('Downloading 1.0 MB.'));
      await tap(tester, find.text('Cancel installation'));
      expect(host.calls, contains('cancel install codex op-1'));
      await now(tester, _installs(.cancelled));
      expectOne(find.text('Retry installation'));

      await now(tester, _installs(.failed, message: 'npm: no space left'));
      expectOne(find.text('npm: no space left'));
      await tap(tester, find.text('Retry installation'));
      expect(host.calls, contains('install codex'));
    });

    testWidgets('is offered again when the program is gone after an earlier '
        'installation', (tester) async {
      await show(tester, [
        _status(_notInstalled),
      ], setup: _installs(.succeeded));
      expect(host.refreshedProviders, ['codex']);
      expectOne(find.text('Not installed.'));
      await tap(tester, find.text('Install Codex'));
      expect(host.calls, contains('install codex'));
    });

    testWidgets('asks once while the answer is open and tells a lost one', (
      tester,
    ) async {
      await show(tester, [
        _status(_notInstalled),
      ], setup: _installs(_idleInstall));
      final gate = host.gates['installProvider'] = Completer<void>();
      await tester.tap(find.text('Install Codex'));
      await tester.pump();
      expect(enabled(tester, 'Install Codex on Mac mini'), isFalse);
      gate.completeError('the connection was lost');
      await tester.pumpAndSettle();
      expectOne(find.text('Could not install Codex: the connection was lost'));
      expect(enabled(tester, 'Install Codex on Mac mini'), isTrue);
      await now(tester, _installs(.extracting));
      expectNone(find.textContaining('Could not install'));
    });

    testWidgets('that T3 Code does not offer leads to the documentation', (
      tester,
    ) async {
      await show(tester, [
        _status(
          _offer(installed: false, canInstall: false, installCommand: null),
        ),
      ], setup: _installs(_idleInstall));
      expectOne(find.textContaining('Automatic installation unavailable.'));
      expectNone(find.text('Install Codex'));
      await tap(tester, find.text('Open docs'));
      expect(opened, ['https://docs.example.com/codex']);
    });
  });

  testWidgets('installing and signing in work without the mouse', (
    tester,
  ) async {
    await show(tester, [
      _status(_notInstalled),
    ], setup: _installs(_idleInstall));
    await press(tester, button('Install Codex'));
    expect(host.calls, contains('install codex'));
    await now(tester, _installs(.downloading));
    await press(tester, button('Cancel installation'));
    expect(host.calls, contains('cancel install codex op-1'));

    host.providerStatusList = [_status(_signedOut)];
    await now(tester, _installs(.succeeded));
    await now(
      tester,
      _signs(
        _idleSignIn,
        methods: const [
          BridgeSignInMethod(id: 'chatgpt', name: 'ChatGPT'),
          BridgeSignInMethod(id: 'device', name: 'Device code'),
        ],
      ),
    );
    await press(tester, button('Provider default'));
    expectOne(find.text('Device code').hitTestable());
    await key(tester, .escape);
    await press(tester, button('Sign in'));
    expect(host.calls, contains('sign in codex'));
    await now(tester, _waits(_browser()));
    await press(tester, find.byType(LinkAddress));
    expect(opened, [_signInPage]);
    await press(tester, button('Open browser'));
    expect(opened, [_signInPage, _signInPage]);
    await press(tester, button('Cancel'));
    expect(host.calls, contains('cancel sign-in codex flow-1'));

    host.providerStatusList = [_status(_signedIn)];
    await now(tester, _signs(.succeeded));
    await press(tester, button('Sign out'));
    expectOne(find.text('Sign out of Codex on Mac mini?'));
    await key(tester, .enter);
    expect(host.calls, contains('sign out codex'));
    await press(tester, button('Add…'));
    expectOne(find.text('Add instance'));
  });

  group('sign-out', () {
    testWidgets('asks first, names what it ends, and reads the account again', (
      tester,
    ) async {
      await show(tester, [_status(_signedIn)], setup: _signs(_idleSignIn));
      await tap(tester, find.text('Sign out'));
      expectOne(find.text('Sign out of Codex on Mac mini?'));
      expectOne(
        find.text(
          'This stops running threads that share this sign-in. Thread history '
          'is kept.',
        ),
      );
      expectOne(
        find.text(
          'Anything else on Mac mini that uses this sign-in, such as the '
          'provider’s own command, is signed out too.',
        ),
      );
      await tap(tester, find.text('Cancel'));
      expect(host.calls, isNot(contains('sign out codex')));

      host.failures['signOut'] = 'offline';
      await tap(tester, find.text('Sign out'));
      await tap(tester, find.widgetWithText(DangerButton, 'Sign out'));
      expectOne(find.text('Could not sign out of Codex: offline'));
      expect(host.refreshedProviders, isEmpty);

      host.providerStatusList = [_status(_signedOut)];
      await tap(tester, find.text('Sign out'));
      await tap(tester, find.widgetWithText(DangerButton, 'Sign out'));
      expect(host.calls, contains('sign out codex'));
      expect(host.refreshedProviders, ['codex']);
      expect(changes, 1);
      expectOne(find.text('Sign in on Mac mini.'));
      expectNone(find.text('Sign out'));
    });

    testWidgets('is offered only for an account the provider can sign out, and '
        'not while a sign-in runs', (tester) async {
      await show(tester, [
        _status(_offer(signedIn: true, canSignOut: false)),
      ], setup: _signs(_idleSignIn));
      expectOne(find.text('Change account'));
      expectNone(find.text('Sign out'));
      await show(tester, [_status(_signedIn)], setup: _waits(_browser()));
      expectNone(find.text('Sign out'));
    });
  });

  group('sign-in', () {
    testWidgets('opens the page of the provider only on a click and shows its '
        'address', (tester) async {
      await show(tester, [_status(_signedOut)], setup: _signs(_idleSignIn));
      await tap(tester, find.text('Sign in'));
      expect(host.calls, contains('sign in codex'));
      await now(tester, _signs(.starting));
      expectOne(find.text('Starting sign-in…'));
      await now(tester, _waits(_browser()));
      expectOne(find.text('Finish signing in in your browser.'));
      expectOne(find.text('auth.example.com'));
      expectOne(find.byTooltip(_signInPage));
      expect(opened, isEmpty);
      expect(find.byType(TextField), findsNothing);

      await tap(tester, find.text('Open browser'));
      expect(opened, [_signInPage]);
      final copiedLink = await copied(
        tester,
        () => tap(tester, find.byTooltip('Copy sign-in link')),
      );
      expect(copiedLink, _signInPage);
      expect(host.calls.where((call) => call.startsWith('accept')), isEmpty);

      await now(tester, _signs(.verifying));
      expectOne(find.text('Checking your account…'));
      host.providerStatusList = [_status(_signedIn)];
      await now(tester, _signs(.succeeded));
      expect(host.refreshedProviders, ['codex']);
      expect(changes, 1);
      expectOne(find.text('Signed in.'));
      expectOne(find.text('Change account'));
    });

    testWidgets('that asks for consent is accepted before its page opens', (
      tester,
    ) async {
      await show(tester, [
        _status(_signedOut),
      ], setup: _waits(_browser(consent: true)));
      host.failures['acceptSignIn'] = 'expired';
      await tap(tester, find.text('Open browser'));
      expect(opened, isEmpty);
      expectOne(find.text('Could not continue the sign-in: expired'));

      await tap(tester, find.text('Open browser'));
      expect(host.calls, contains('accept sign-in codex flow-1 step-1'));
      expect(opened, [_signInPage]);
    });

    testWidgets('shows a device code with Copy', (tester) async {
      await show(
        tester,
        [_status(_signedOut)],
        setup: _waits(
          const BridgeSignInStep(
            kind: .deviceCode,
            url: 'https://auth.example.com/device',
            code: 'WDJB-MJHT',
            consent: false,
          ),
        ),
      );
      expectOne(find.text('Enter this code in your browser:'));
      expectOne(find.text('WDJB-MJHT'));
      final code = await copied(
        tester,
        () => tap(tester, find.byTooltip('Copy code')),
      );
      expect(code, 'WDJB-MJHT');
      await tap(tester, find.text('Open browser'));
      expect(opened, ['https://auth.example.com/device']);
    });

    testWidgets('shows the whole host of a page, however long it is', (
      tester,
    ) async {
      final host = '${'auth.openai.com.login.session.' * 7}evil.example';
      final url = 'https://$host/authorize';
      await show(
        tester,
        [_status(_signedOut)],
        setup: _waits(_browser(url: url)),
        size: const Size(520, 1800),
      );
      expect(tester.takeException(), isNull);
      final shown = tester.renderObject<RenderParagraph>(find.text(host));
      expect(shown.didExceedMaxLines, isFalse);
      expect(shown.size.width, lessThan(520));
      expectOne(find.text('Open browser').hitTestable());
      expectOne(find.byTooltip('Copy sign-in link').hitTestable());
    });

    testWidgets('never opens a link that is not HTTPS', (tester) async {
      const refused =
          'This sign-in link is not a web address, so it was not opened.';
      await show(
        tester,
        [_status(_signedOut)],
        setup: _waits(
          const BridgeSignInStep(kind: .unsafeLink, consent: false),
        ),
      );
      expectOne(find.text(refused));
      expectNone(find.text('Open browser'));
      await now(tester, _waits(_browser(url: 'http://auth.example.com/')));
      await tap(tester, find.text('Open browser'));
      expect(opened, isEmpty);
      expectOne(find.text(refused));
    });

    testWidgets('that shows a code takes it once in a field that hides it, '
        'next to the page', (tester) async {
      await show(tester, [
        _status(_signedOut),
      ], setup: _waits(_browser(paste: .code)));
      final field = find.widgetWithText(TextField, 'Paste the code');
      expect(tester.widget<TextField>(field).obscureText, isTrue);
      expectOne(find.text('Never paste a password or a key.'));
      expectOne(find.text('Open browser'));
      expect(enabled(tester, 'Continue the sign-in'), isFalse);

      await tester.enterText(field, ' one#time ');
      await tester.pump();
      final gate = host.gates['finishSignIn'] = Completer<void>();
      await tester.tap(find.text('Continue'));
      await tester.pump();
      expect(
        host.calls,
        contains('finish sign-in codex flow-1 step-1 code one#time'),
      );
      expect(tester.widget<TextField>(field).controller!.text, isEmpty);
      gate.completeError('the code has expired');
      await tester.pumpAndSettle();
      expectOne(
        find.text('Could not finish the sign-in: the code has expired'),
      );
      expectNone(find.textContaining('one#time'));
    });

    testWidgets('that ends on a page that does not load takes its address', (
      tester,
    ) async {
      await show(tester, [
        _status(_signedOut),
      ], setup: _waits(_browser(paste: .address)));
      const landed = 'http://localhost:1455/auth/callback?code=c1';
      await tester.enterText(
        find.widgetWithText(
          TextField,
          'If the final localhost page does not load, paste its full URL here.',
        ),
        landed,
      );
      await tester.testTextInput.receiveAction(.done);
      await tester.pumpAndSettle();
      expect(
        host.calls,
        contains('finish sign-in codex flow-1 step-1 address $landed'),
      );
    });

    testWidgets('that starts again or ends forgets what was pasted', (
      tester,
    ) async {
      await show(tester, [
        _status(_signedOut),
      ], setup: _waits(_browser(paste: .code)));
      final field = find.widgetWithText(TextField, 'Paste the code');
      await tester.enterText(field, 'one#time');
      await now(
        tester,
        _signs(
          .waiting,
          flow: 'flow-2',
          step: _browser(paste: .code),
        ),
      );
      final next = tester.widget<TextField>(field).controller!;
      expect(next.text, isEmpty);
      await tester.enterText(field, 'two#time');
      await now(tester, _signs(.cancelled, flow: null));
      expect(next.text, isEmpty);
      expect(find.byType(TextField), findsNothing);
    });

    testWidgets('that asks for a password or key has no field and names the '
        'command instead', (tester) async {
      await show(tester, [
        _status(_signedOut),
      ], setup: _waits(const BridgeSignInStep(kind: .typed, consent: false)));
      expectOne(find.text('This sign-in cannot finish in Liquid.'));
      expectOne(find.textContaining('Liquid has no field for'));
      expectOne(find.text('codex login'));
      expect(find.byType(TextField), findsNothing);
      await tap(tester, find.text('Cancel'));
      expect(host.calls, contains('cancel sign-in codex flow-1'));
    });

    testWidgets('that failed or expired tells why and can be tried again', (
      tester,
    ) async {
      await show(tester, [
        _status(_signedOut),
      ], setup: _signs(.failed, message: 'The sign-in link expired.'));
      expectOne(find.text('The sign-in link expired.'));
      host.failures['startSignIn'] = 'offline';
      await tap(tester, find.text('Retry sign-in'));
      expectOne(find.text('Could not sign in to Codex: offline'));
      openExit = 1;
      await now(tester, _waits(_browser()));
      expectNone(find.textContaining('Could not sign in'));
      await tap(tester, find.text('Open browser'));
      expectOne(
        find.text(
          'Could not open the sign-in page. Copy the link and open it in '
          'your browser.',
        ),
      );
    });

    testWidgets('of another client is only told, and a choice of methods is '
        'offered', (tester) async {
      await show(
        tester,
        [_status(_signedOut)],
        setup: _signs(
          .waiting,
          flow: null,
          message: 'Sign-in is in progress in another client.',
        ),
      );
      expectOne(find.text('Sign-in is in progress in another client.'));
      expectNone(find.text('Cancel'));
      expectNone(find.text('Open browser'));

      await now(
        tester,
        _signs(
          _idleSignIn,
          methods: const [
            BridgeSignInMethod(id: 'chatgpt', name: 'ChatGPT'),
            BridgeSignInMethod(id: 'device', name: 'Device code'),
          ],
        ),
      );
      await tap(tester, find.text('Provider default'));
      await tap(tester, find.text('Device code'));
      await tap(tester, find.text('Sign in'));
      expect(host.calls, contains('sign in codex device'));
    });

    testWidgets('finished while the page was closed is read once it opens', (
      tester,
    ) async {
      await show(tester, [_status(_signedOut)], setup: _signs(.succeeded));
      expect(host.refreshedProviders, ['codex']);
      await show(tester, [_status(_signedIn)], setup: _signs(.succeeded));
      expect(host.refreshedProviders, ['codex']);
    });

    testWidgets('needs an enabled provider, and one without a sign-in leads '
        'to the documentation', (tester) async {
      await show(tester, [
        _status(_offer(), enabled: false),
        _status(
          _offer(canInstall: false, canSignIn: false),
          instance: 'pi',
          driver: 'pi',
          name: 'Pi',
        ),
      ], setup: _signs(_idleSignIn));
      expect(enabled(tester, 'Sign in to Codex on Mac mini'), isFalse);
      expectOne(
        find.text(
          'No in-app sign-in advertised. Follow the provider’s docs to finish '
          'setup.',
        ),
      );
      expectOne(find.text('Open docs'));
      expect(host.calls, isNot(contains('follow setup pi')));
    });

    testWidgets('that cannot be followed says so and is tried again', (
      tester,
    ) async {
      host.failures['providerSetup'] = 'offline';
      await show(tester, [_status(_signedOut)]);
      expectOne(find.text('Could not follow the setup of Codex: offline'));
      expectNone(find.text('Sign in'));
      host.setUpNow('codex', _signs(_idleSignIn));
      await tap(tester, find.text('Retry'));
      expectNone(find.textContaining('Could not follow'));
      expectOne(find.text('Sign in'));
    });
  });

  group('instances', () {
    testWidgets('are switched off and on, and a refusal is told', (
      tester,
    ) async {
      await show(tester, [_status(null)]);
      host.failures['setProviderEnabled'] = 'busy';
      await tap(tester, find.bySemanticsLabel('Enable Codex'));
      expectOne(find.text('Could not save Codex: busy'));
      host.providerStatusList = [_status(null, enabled: false)];
      await tap(tester, find.bySemanticsLabel('Enable Codex'));
      expect(host.calls, contains('disable provider codex'));
      expectNone(find.textContaining('Could not save'));
      await tap(tester, find.bySemanticsLabel('Enable Codex'));
      expect(host.calls, contains('enable provider codex'));
      expect(changes, 2);
    });

    testWidgets('that could not be checked once switched on say so until a '
        'later check succeeds', (tester) async {
      await show(tester, [
        _status(_signedOut, enabled: false),
      ], setup: _signs(_idleSignIn));
      final failed = find.text('Could not refresh Codex: timed out');
      host.failures['refreshProvider'] = 'timed out';
      await tap(tester, find.bySemanticsLabel('Enable Codex'));
      expect(host.calls, contains('enable provider codex'));
      expectOne(failed);
      expect(changes, 1);

      host.providerStatusList = [_status(_signedIn)];
      await now(tester, _waits(_browser()));
      await now(tester, _signs(.succeeded));
      expect(host.refreshedProviders, ['codex', 'codex']);
      expectNone(failed);
    });

    testWidgets('switched on twice show the answer of the last check', (
      tester,
    ) async {
      await show(tester, [_status(null, enabled: false)]);
      final gate = host.gates['refreshProvider'] = Completer<void>();
      host.failures['refreshProvider'] = 'timed out';
      final toggle = find.bySemanticsLabel('Enable Codex');
      await tap(tester, toggle);
      await tap(tester, toggle);
      gate.complete();
      await tester.pumpAndSettle();
      expect(host.refreshedProviders, ['codex', 'codex']);
      expectNone(find.textContaining('timed out'));
    });

    testWidgets('are removed after a question, the built-in ones never', (
      tester,
    ) async {
      await show(tester, [
        _status(null),
        _status(null, instance: 'codex_work', name: 'Work', removable: true),
      ]);
      expectNone(find.byTooltip('Delete instance codex'));
      await tap(tester, find.byTooltip('Delete instance codex_work'));
      expectOne(find.text('Remove the Work provider instance?'));
      expectOne(
        find.textContaining(
          'prompt history, caches, logs and state. It '
          'cannot be undone.',
        ),
      );
      expectOne(
        find.text(
          'Its own folder, threads, memories, attachments and sign-in stay, '
          'and any file Liquid does '
          'not know.',
        ),
      );
      await tap(tester, find.text('Cancel'));
      expect(host.calls, isNot(contains('remove provider codex_work')));
      await tap(tester, find.byTooltip('Delete instance codex_work'));
      await tap(tester, find.text('Delete instance'));
      expect(host.calls, contains('remove provider codex_work'));
    });

    testWidgets('that leave files behind say so once they are gone', (
      tester,
    ) async {
      final work = _status(
        null,
        instance: 'codex_work',
        name: 'Work',
        removable: true,
      );
      const left = 'The provider codex_work is removed, but /h still holds a.';
      await show(tester, [_status(null), work]);
      host.failures['removeProvider'] = 'busy';
      await tap(tester, find.byTooltip('Delete instance codex_work'));
      await tap(tester, find.text('Delete instance'));
      expectOne(find.text('Could not save Work: busy'));

      host.failures['removeProvider'] = left;
      host.providerStatusList = [_status(null)];
      await tap(tester, find.byTooltip('Delete instance codex_work'));
      await tap(tester, find.text('Delete instance'));
      expectNone(find.byTooltip('Delete instance codex_work'));
      expectOne(find.text(left));
    });

    testWidgets('that are switched off or removed name the settings that are '
        'reset, and the text generation model is read again', (tester) async {
      BridgeModelChoice of(String instance) => BridgeModelChoice(
        instance: instance,
        model: 'model-of-$instance',
        optionIds: const [],
        values: const [],
      );
      final work = _status(
        null,
        instance: 'codex_work',
        name: 'Work',
        removable: true,
      );
      host.textGeneration = of('codex_work');
      host.fallback = of('codex_work');
      host.sourceControlWriter = of('codex');
      await show(tester, [work, _status(null)]);
      expectOne(find.textContaining('model-of-codex_work'));

      await tap(tester, find.byTooltip('Delete instance codex_work'));
      expectOne(
        find.text(
          'These settings use it and will be reset: Text generation, Fallback '
          'model.',
        ),
      );
      await tap(tester, find.text('Cancel'));

      final gate = host.gates['setProviderEnabled'] = Completer<void>();
      await tap(tester, find.bySemanticsLabel('Enable Work'));
      host.textGeneration = of('claudeAgent');
      host.fallback = null;
      gate.complete();
      await tester.pumpAndSettle();
      expectOne(
        find.text(
          'Reset because they used Work: Text generation, Fallback model.',
        ),
      );
      expectNone(find.textContaining('model-of-codex_work'));
      expectOne(find.textContaining('model-of-claudeAgent'));

      await tap(tester, find.byTooltip('Delete instance codex_work'));
      expectNone(find.textContaining('will be reset'));
      await tap(tester, find.text('Cancel'));
      host.failures['fallbackModel'] = 'offline';
      await tap(tester, find.byTooltip('Delete instance codex_work'));
      expectOne(find.text('Could not read which settings use it: offline'));
      expectNone(find.text('Delete instance'));
      await tap(tester, find.text('Close'));
      await tap(tester, find.bySemanticsLabel('Enable Codex'));
      expectOne(
        find.text(
          'Reset because they used Codex: Source control writer model.',
        ),
      );
    });

    testWidgets('that are added say what their own folder is used for', (
      tester,
    ) async {
      await show(tester, [_status(null)]);
      await tap(tester, find.text('Add…'));
      expectOne(
        find.textContaining("Holds this account's sign-in and threads."),
      );
    });

    testWidgets('say once what their own folder held and where it goes', (
      tester,
    ) async {
      BridgeProviderStatus work([BridgeUnusedHome? unused]) =>
          _status(null, instance: 'codex_work', name: 'Work', unused: unused);
      await show(tester, [
        work(
          const BridgeUnusedHome(
            folder: '/Users/me/.codex-work',
            holds: ['AGENTS.md', 'config.toml', 'skills'],
          ),
        ),
      ]);
      expectOne(find.textContaining('threads in /Users/me/.codex-work are'));
      expectOne(find.textContaining('AGENTS.md, config.toml, skills.'));
      expectOne(find.textContaining('you still need in Capabilities.'));
      host.providerStatusList = [work()];
      await tap(tester, find.text('Got it'));
      expect(host.calls, contains('read unused home codex_work'));
      expectNone(find.textContaining('/Users/me/.codex-work'));
    });

    testWidgets('are added with an id of their own and no credential', (
      tester,
    ) async {
      await show(tester, [
        _status(null),
        _status(null, instance: 'codex_work', name: 'Work', removable: true),
        _status(
          null,
          instance: 'claudeAgent',
          driver: 'claudeAgent',
          name: 'Claude',
        ),
      ]);
      await tap(tester, find.text('Add…'));
      await tap(tester, find.bySemanticsLabel('Provider: Codex'));
      expectOne(find.text('Claude').hitTestable());
      expectNone(find.text('Work').hitTestable());
      await tap(tester, find.text('Codex').last);

      Finder field(String label) => find.widgetWithText(TextField, label);
      expect(find.byType(TextField), findsNWidgets(4));
      await typeInto(tester, field('Label'), 'Work');
      expectOne(find.widgetWithText(TextField, 'codex_work_2'));
      await typeInto(tester, field('Instance ID'), 'no spaces');
      await tap(tester, find.text('Add instance'));
      expect(host.addedProviders, isEmpty);
      expectOne(find.text("Letters, digits, '-', or '_'."));
      await typeInto(tester, field('Instance ID'), 'codex-side');
      await typeInto(tester, field('CODEX_HOME path'), '~/.codex-side');
      host.failures['addProvider'] = 'This instance ID is taken.';
      await tap(tester, find.text('Add instance'));
      expectOne(find.text('This instance ID is taken.'));
      await tap(tester, find.text('Add instance'));
      expect(host.addedProviders, [
        const BridgeNewProvider(
          instance: 'codex-side',
          driver: 'codex',
          name: 'Work',
          home: '~/.codex-side',
        ),
      ]);
      expectNone(find.text('Add instance'));
      expect(changes, 1);
    });

    testWidgets('take custom models where the provider allows them', (
      tester,
    ) async {
      await show(tester, [
        _status(null, models: const ['gpt-6-preview']),
        _status(null, instance: 'pi', driver: 'pi', name: 'Pi'),
      ]);
      expectOne(find.text('gpt-6-preview'));
      await tap(tester, find.text('Add custom model'));
      await typeInto(tester, find.byType(TextField), ' gpt-7 ');
      await tester.testTextInput.receiveAction(.done);
      await tester.pumpAndSettle();
      expect(host.calls, contains('add model codex gpt-7'));
      expect(find.byType(TextField), findsNothing);
      await tap(tester, find.byTooltip('Remove custom model'));
      expect(host.calls, contains('remove model codex gpt-6-preview'));
    });
  });

  group('the notice above the Chat', () {
    Future<ChatBench> chat(WidgetTester tester, BridgeSetupOffer setup) =>
        showChat(
          tester,
          transcript: [userMessage(1, 'Go')],
          prepare: (host) => host.providerStatusList = [
            _status(
              setup,
              instance: choiceOf('claude-opus-5-5').instance,
              driver: 'claudeAgent',
              name: 'Claude',
            ),
          ],
        );

    testWidgets('opens the provider without the mouse', (tester) async {
      await chat(tester, _notInstalled);
      await press(tester, button('Set up Claude'));
      expectOne(find.byType(ProvidersPane));
    });

    testWidgets('leads to the provider that is not installed', (tester) async {
      final bench = await chat(tester, _notInstalled);
      expectOne(find.textContaining('Claude is not set up on '));
      expectOne(find.text('Install it and sign in. It takes about a minute.'));
      await tap(tester, find.text('Set up Claude'));
      expectOne(find.byType(ProvidersPane));
      expect(
        bench.host.calls.where((call) => call.startsWith('install')),
        isEmpty,
      );
      expectOne(find.text('Install Claude'));
    });

    testWidgets('goes once the provider is signed in from the settings, and '
        'can be dismissed', (tester) async {
      final bench = await chat(tester, _signedOut);
      expectOne(find.textContaining('Claude is not signed in on '));
      expectOne(find.text('Sign in to use it here.'));
      final instance = choiceOf('claude-opus-5-5').instance;
      await tap(tester, find.text('Set up Claude'));
      bench.host.providerStatusList = [
        _status(
          _signedIn,
          instance: instance,
          driver: 'claudeAgent',
          name: 'Claude',
        ),
      ];
      bench.host.setUpNow(instance, _signs(.succeeded));
      await tester.pumpAndSettle();
      expectNone(find.textContaining('Claude is not signed in on '));
    });

    testWidgets('is dismissed until what is missing changes', (tester) async {
      final bench = await chat(tester, _notInstalled);
      await tap(tester, find.byTooltip('Dismiss Claude setup'));
      expectNone(find.textContaining('Claude is not set up on '));
      bench.host.providerStatusList = [
        _status(
          _signedOut,
          instance: choiceOf('claude-opus-5-5').instance,
          driver: 'claudeAgent',
          name: 'Claude',
        ),
      ];
      await bench.setTurns([runningTurn(1)]);
      await bench.setTurns([turnOf(1)]);
      expectOne(find.textContaining('Claude is not signed in on '));
    });
  });
}
