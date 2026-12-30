import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/diff/diff_settings.dart';
import 'package:liquid/src/rust/api/host_settings.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/settings/client_pages.dart';
import 'package:liquid/src/settings/host_pages.dart';
import 'package:liquid/src/settings/licenses_section.dart';
import 'package:liquid/src/settings/source_control_pane.dart';
import 'package:liquid/src/settings/worktrees_pane.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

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

  testWidgets(
    'resetting follow-ups leaves activity and preview choices intact',
    (tester) async {
      final settings = ChatSettingsController();
      await show(tester, ChatPane(settings: settings));
      await tap(tester, find.text('Queue'));
      await tap(tester, find.text('Zen'));
      await tap(tester, find.byKey(const Key('auto-show-preview')));
      expect(settings.value.followUp, FollowUp.queue);
      await tap(tester, find.byTooltip('Reset follow-up behavior to default'));
      expect(settings.value.followUp, FollowUp.steer);
      expect(settings.value.toolCalls, ToolCallVisibility.zen);
      expect(settings.value.autoShowFloatingPreview, isFalse);
    },
  );

  testWidgets('Source control sets how pull requests merge and how often '
      'branches are fetched', (tester) async {
    final host = FakeAgentHost();
    var saves = 0;
    await show(tester, SourceControlPane(host: host, onSaved: () => saves++));
    expectOne(find.text('Review guides (beta)'));
    await tap(tester, find.byKey(const Key('review-guides')));
    expect(host.hostSettingsValue.reviewGuides, isTrue);
    expect(saves, 1);
    await tabTo(tester, find.widgetWithText(InkWell, 'Merge').first);
    await key(tester, .tab);
    await key(tester, .enter);
    expect(host.hostSettingsValue.mergeMethod, DefaultMergeMethod.squash);
    await tap(tester, find.byTooltip('Reset default merge method to default'));
    await tap(tester, find.text('Squash and merge'));
    await tap(tester, find.byKey(const Key('remove-agent-credits')));
    final seconds = find.byKey(const Key('git-fetch-seconds'));
    final field = find.descendant(
      of: seconds,
      matching: find.byType(TextField),
    );
    Future<void> enter(String text) async {
      await tester.enterText(field, text);
      await tester.testTextInput.receiveAction(.done);
      await tester.pumpAndSettle();
    }

    await enter('-5');
    expectOne(find.text('Enter a number from 0 to 86400'));
    expect(host.hostSettingsValue.gitFetchSeconds, 30);
    await enter('0');
    final saved = host.hostSettingsValue;
    expect(saved.mergeMethod, DefaultMergeMethod.squash);
    expect(saved.removeAgentCredits, isTrue);
    expect(saved.gitFetchSeconds, 0);
    await tap(tester, find.byTooltip('Reset Git fetch interval to default'));
    await tap(tester, find.byTooltip('Reset default merge method to default'));
    expect(host.hostSettingsValue.gitFetchSeconds, 30);
    expect(tester.widget<TextField>(field).controller!.text, '30');
    expect(host.hostSettingsValue.mergeMethod, DefaultMergeMethod.lastSelected);
  });

  testWidgets('Down and Enter choose the second fallback model', (
    tester,
  ) async {
    final host = twoModels();
    await show(tester, ThreadsPane(host: host));
    await tap(tester, find.text('None'));
    await key(tester, .arrowDown);
    await key(tester, .enter);
    expect(host.fallback?.model, 'claude-sonnet-5-5');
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

  testWidgets('Source control resets one setting at a time, sends the picked '
      'writer model and saves a queued setting on its host', (tester) async {
    final host = twoModels()..textGeneration = choiceOf('claude-opus-5-5');
    await show(tester, SourceControlPane(host: host));
    await tester.enterText(find.byKey(const Key('git-fetch-seconds')), '0');
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    await tap(tester, find.byTooltip('Reset Git fetch interval to default'));
    expect(host.hostSettingsValue.gitFetchSeconds, 30);
    await tap(tester, find.byKey(const Key('source-control-writer-switch')));
    await tap(tester, find.text('Claude Opus 5.5').last);
    await tap(tester, find.text('Claude Sonnet 5.5').last);
    expect(host.calls, contains('source control writer claude-sonnet-5-5'));
    await tap(tester, find.text('Custom instructions'));
    await edit(tester, 'source-control-instructions', 'Use short titles.');
    await tap(
      tester,
      find.byTooltip('Reset commit and pull request writing to default'),
    );
    expect(host.hostSettingsValue.customInstructions, 'Use short titles.');

    final gate = host.gates['updateHostSettings'] = Completer<void>();
    await tap(tester, find.text('Custom instructions'));
    await edit(tester, 'source-control-instructions', 'For A only');
    final other = FakeAgentHost()..environment = 'other-env';
    await show(tester, SourceControlPane(host: other));
    gate.complete();
    await tester.pumpAndSettle();
    expect(host.hostSettingsValue.customInstructions, 'For A only');
    expectNone(find.byKey(const Key('source-control-instructions')));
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
        gate.complete();
        await tester.pumpAndSettle();
        int saves(FakeAgentHost host) =>
            host.calls.where((call) => call == 'host settings').length;
        expect(saves(a), 1);
        if (lost.isNotEmpty) {
          expectOne(find.textContaining('Could not save the Source control'));
          await reconnect();
          expectOne(find.text('Keep this'));
          await tap(
            tester,
            find.byKey(const Key('source-control-instructions')),
          );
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

  testWidgets(
    'diff defaults reset independently and survive a settings round trip',
    (tester) async {
      final settings = DiffSettingsController();
      await show(tester, DiffsPane(settings: settings));
      await tap(tester, find.text('Split'));
      await tap(tester, find.text('Collapsed'));
      await tap(tester, find.byType(Switch));
      final saved = DiffSettings.fromJson(settings.value.toJson());
      expect(
        (saved.layout, saved.filesCollapsed, saved.hideWhitespace),
        (DiffLayout.split, true, true),
      );
      for (final label in [
        'diff layout',
        'default diff file state',
        'diff whitespace changes',
      ]) {
        await tap(tester, find.byTooltip('Reset $label to default'));
      }
      expect(settings.value.toJson(), const DiffSettings().toJson());
    },
  );

  testWidgets(
    'a failed host save restores its previous value and the next setting still saves',
    (tester) async {
      final host = FakeAgentHost()..hostSettingsError = StateError('read only');
      await show(tester, ThreadsPane(host: host));
      await tap(tester, find.byKey(const Key('clone-into-host-folders')));
      expectOne(find.textContaining('Could not save the Threads settings'));
      expectNone(find.byTooltip('Reset clone into host folders to default'));
      host.hostSettingsError = null;
      await edit(tester, 'add-project-base-directory', ' /projects ');
      expect(host.hostSettingsValue.addProjectBaseDirectory, '/projects');
      expectNone(find.textContaining('Could not save'));
      await tap(
        tester,
        find.byTooltip('Reset add project base directory to default'),
      );
      expect(host.hostSettingsValue.addProjectBaseDirectory, isEmpty);
      await tap(tester, find.byKey(const Key('auto-settle-inactive')));
      expect(host.hostSettingsValue.settleAfterDays, isNull);
      await tap(tester, find.byTooltip('Reset auto-settle to default'));
      expect(host.hostSettingsValue.settleAfterDays, 7);
    },
  );

  testWidgets('suggested prompts can be turned off for a host', (tester) async {
    final host = FakeAgentHost()
      ..hostSettingsValue = patchedHostSettings(
        settings: fakeHostSettings(),
        patch: const BridgeHostSettingsPatch(
          settleAfterOff: false,
          suggestPrompts: true,
        ),
      );
    await show(tester, ThreadsPane(host: host));
    final row = find.byKey(const Key('suggest-prompts'));
    await tester.ensureVisible(row);
    await tap(tester, row);
    expect(host.hostSettingsValue.suggestPrompts, isFalse);
    await tap(tester, find.byTooltip('Reset suggest next prompt to default'));
    expect(host.hostSettingsValue.suggestPrompts, isTrue);
  });
}
