import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/settings/host_pages.dart';
import 'package:liquid/src/settings/licenses_section.dart';
import 'package:liquid/src/settings/source_control_pane.dart';
import 'package:liquid/src/settings/worktrees_pane.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'steps_kit.dart';

void main() {
  FakeAgentHost twoModels() => FakeAgentHost()
    ..providerList = [
      providerOf(
        models: [
          modelOf('claude-opus-5-5', 'Claude Opus 5.5'),
          modelOf('claude-sonnet-5-5', 'Claude Sonnet 5.5'),
        ],
      ),
    ];

  Future<void> show(WidgetTester tester, Widget pane) =>
      pumpApp(tester, Scaffold(body: pane), size: const Size(1250, 1800));

  Future<void> edit(WidgetTester tester, String key, String text) async {
    await tester.enterText(find.byKey(Key(key)), text);
    tester.binding.focusManager.primaryFocus?.unfocus();
    await tester.pumpAndSettle();
  }

  testWidgets('Licenses shows the notices of what the app ships', (
    tester,
  ) async {
    LicenseRegistry.addLicense(
      () => Stream.value(
        const LicenseEntryWithLineBreaks(['webview'], 'Webview notice'),
      ),
    );
    addTearDown(LicenseRegistry.reset);
    await show(tester, const SingleChildScrollView(child: LicensesSection()));
    expect(find.text('BetterOffice'), findsNothing);
    await tester.tap(find.text('Show'));
    await answer(
      tester,
      'The notices',
      () => find.text('BetterOffice').evaluate().isNotEmpty,
    );
    await tester.pumpAndSettle();
    for (final (name, notice) in [
      ('BetterOffice', 'Apache License'),
      ('Office fonts', 'SIL OPEN FONT LICENSE'),
      ('T3 Code', 'T3 Tools Inc.'),
      ('webview', 'Webview notice'),
    ]) {
      expect(find.textContaining(notice), findsNothing);
      await tap(tester, find.text(name));
      expectOne(find.textContaining(notice));
      await tap(tester, find.text(name));
    }
    await tap(tester, find.text('Hide'));
    expect(find.text('BetterOffice'), findsNothing);
  });

  testWidgets('Threads sets the fallback model, continuing after restarts and '
      'keeping awake on the agent host', (tester) async {
    final host = twoModels();
    await show(tester, ThreadsPane(host: host));
    await tap(tester, find.text('None'));
    await tap(tester, find.text('Claude Opus 5.5').last);
    expect(host.fallback?.model, 'claude-opus-5-5');
    await tap(tester, find.byTooltip('Reset fallback model to default'));
    expect(host.fallback, isNull);
    await tap(tester, find.byKey(const Key('continue-after-restarts')));
    await tap(tester, find.byKey(const Key('keep-awake')));
    expect(host.hostSettingsValue.continueAfterRestarts, isFalse);
    expect(host.hostSettingsValue.keepAwake, isFalse);

    final gate = host.gates['setFallbackModel'] = Completer<void>();
    host.failures['setFallbackModel'] = StateError('disk full');
    await tap(tester, find.text('None'));
    await tap(tester, find.text('Claude Opus 5.5').last);
    await tap(tester, find.byTooltip('Model'));
    await tap(tester, find.text('Claude Sonnet 5.5').last);
    gate.complete();
    await tester.pumpAndSettle();
    expectNone(find.textContaining('Could not save the fallback model'));
    expect(host.fallback?.model, 'claude-sonnet-5-5');

    await show(tester, LabsPane(host: host));
    await tap(tester, find.byKey(const Key('workflows-enabled')));
    expect(host.hostSettingsValue.workflows, isFalse);
  });

  for (final lost in [
    '',
    'the agent host is offline',
    'another agent host answers',
  ]) {
    testWidgets(
      'instructions typed before a reconnect '
      '${lost.isEmpty ? 'are saved once, through the new connection' : 'stay with their failure while $lost'}',
      (tester) async {
        final a = FakeAgentHost();
        final b = FakeAgentHost();
        final state = SessionState(null);
        addTearDown(state.dispose);
        await state.addHost(null, a);
        Future<void> show() => pumpApp(
          tester,
          AgentShell(state: state),
          size: const Size(1600, 1200),
        );
        await show();
        await tap(tester, find.byTooltip('Settings'));
        await tap(tester, find.text('Source control & issues'));
        final gate = a.gates['updateHostSettings'] = Completer<void>();
        await tap(tester, find.text('Custom instructions'));
        await edit(tester, 'source-control-instructions', 'Keep this');
        Future<void> reconnect() async {
          b.hostSettingsValue = a.hostSettingsValue;
          await state.addHost(null, b);
          await show();
        }

        final other = FakeAgentHost()..environment = 'other-env';
        if (lost.isEmpty) {
          await reconnect();
        } else {
          lost.contains('offline')
              ? state.failHost(null, 'offline')
              : await state.addHost(null, other);
          await show();
        }
        await letArrive(tester, gate);
        int saves(FakeAgentHost host) =>
            host.calls.where((call) => call == 'host settings').length;
        expect(saves(a), 1);
        if (lost.isNotEmpty) {
          expectOne(find.textContaining('Could not save the Source control'));
          await reconnect();
          expectOne(find.text('Keep this'));
          await tap(tester, keyed('source-control-instructions'));
          tester.binding.focusManager.primaryFocus?.unfocus();
          await tester.pumpAndSettle();
          expectNone(find.textContaining('Could not save'));
        }
        expect((saves(b), saves(other)), (1, 0));
        expect(b.hostSettingsValue.customInstructions, 'Keep this');
      },
    );
  }

  testWidgets('inactive cleanup refuses zero days and can be turned off', (
    tester,
  ) async {
    final host = FakeAgentHost();
    await show(tester, WorktreesPane(host: host));
    final toggle = find.byKey(const Key('delete-inactive-worktrees'));
    await tap(tester, toggle);
    expect(host.hostSettingsValue.worktreeAfter.days, 8);
    await edit(tester, 'inactive-worktree-days', '0');
    expectOne(find.text('Enter a number from 1 to 3650'));
    expect(host.hostSettingsValue.worktreeAfter.days, 8);
    await edit(tester, 'inactive-worktree-days', '1');
    expect(host.hostSettingsValue.worktreeAfter.days, 1);
    await tap(tester, toggle);
    expect(host.hostSettingsValue.worktreeAfter.enabled, isFalse);
    await tap(tester, find.byKey(const Key('delete-deleted-worktrees')));
    expect(host.hostSettingsValue.worktreeOnDelete, isTrue);
    await tap(tester, find.text('Custom instructions'));
    await edit(tester, 'branch-naming-instructions', 'Use the issue');
    await edit(tester, 'branch-naming-instructions', '');
    expect(host.hostSettingsValue.branchNameInstructions, isEmpty);
  });

  testWidgets('the fetch interval changes only on submission and only once', (
    tester,
  ) async {
    final host = FakeAgentHost();
    await show(tester, SourceControlPane(host: host));
    const key = 'git-fetch-seconds';
    await edit(tester, key, '0');
    expect(host.hostSettingsValue.gitFetchSeconds, 30);
    for (final value in ['-5', '0']) {
      await tester.enterText(find.byKey(const Key(key)), value);
      await tester.testTextInput.receiveAction(.done);
      await tester.pumpAndSettle();
      if (value == '-5') expectOne(find.text('Enter a number from 0 to 86400'));
    }
    expect(host.hostSettingsValue.gitFetchSeconds, 0);
    expect(host.calls.where((call) => call == 'host settings'), hasLength(1));
  });

  testWidgets('a switched on review guide is told once it is saved', (
    tester,
  ) async {
    var saves = 0;
    final host = FakeAgentHost();
    await show(tester, SourceControlPane(host: host, onSaved: () => saves++));
    await tap(tester, find.byKey(const Key('review-guides')));
    expect((host.hostSettingsValue.reviewGuides, saves), (true, 1));
  });
}
