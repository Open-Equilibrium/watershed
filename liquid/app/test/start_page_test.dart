import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/diff/diff_settings.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/rust/api/project_settings.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

List<BridgeThreadSummary> fixLogin({
  String id = 'thread-2',
  String? worktree,
}) => [threadOf(id, title: 'Fix login', worktree: worktree)];

Future<void> tap(
  WidgetTester tester,
  Finder finder, {
  int buttons = kPrimaryButton,
}) async {
  await tester.ensureVisible(finder);
  await tester.tap(finder, buttons: buttons);
  await tester.pumpAndSettle();
}

void main() {
  late FakeAgentHost project;
  late SessionState state;

  Future<void> show(
    WidgetTester tester, {
    List<BridgeProvider>? providers,
    List<BridgeThreadSummary> threads = const [],
    Size size = const Size(1600, 900),
    DiffSettingsController? diff,
  }) async {
    await tester.binding.setSurfaceSize(size);
    project = FakeAgentHost()
      ..providerList =
          providers ??
          [
            providerOf(
              models: [
                modelOf('claude-opus-5-5', 'Claude Opus 5.5'),
                modelOf('claude-sonnet-5-5', 'Claude Sonnet 5.5'),
              ],
            ),
          ]
      ..threadList = threads
      ..gitBackend.refList.add(refOf('develop'));
    state = SessionState(project)..chooseStartRoot(acmeRoot);
    await state.loadStart();
    await pumpApp(tester, AgentShell(state: state, diffSettings: diff));
  }

  Future<void> sendFirst(WidgetTester tester, String text) async {
    await tester.enterText(find.byKey(const Key('composer')), text);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Submit message'));
  }

  Future<void> openMenu(WidgetTester tester, String title) =>
      tap(tester, find.text(title), buttons: kSecondaryButton);

  Future<void> deleteFixLogin(WidgetTester tester) async {
    await openMenu(tester, 'Fix login');
    await tap(tester, find.text('Delete…'));
  }

  testWidgets('a new worktree starts from the branch picked', (tester) async {
    await show(tester);
    await tap(tester, find.text('From main'));
    await tap(tester, find.text('develop'));
    expect(find.text('From develop'), findsOneWidget);

    await sendFirst(tester, 'Fix login');
    expect(
      project.calls.single,
      'start Fix login claude-opus-5-5 base=develop worktree=null fullAccess',
    );
  });

  testWidgets('the workspace menu starts the session in the project folder', (
    tester,
  ) async {
    await show(tester);
    await tap(tester, find.text('New worktree'));
    await tap(tester, find.text('Current checkout'));
    expect(find.text('From main'), findsNothing);

    await sendFirst(tester, 'Fix login');
    expect(
      project.calls.single,
      'start Fix login claude-opus-5-5 base=null worktree=null fullAccess',
    );
  });

  testWidgets('the model menu picks the model the next session starts with', (
    tester,
  ) async {
    await show(tester);
    await tap(tester, find.byTooltip('Model'));
    await tap(tester, find.text('Claude Sonnet 5.5'));
    expect(state.model.value?.model, 'claude-sonnet-5-5');

    await sendFirst(tester, 'Fix login');
    expect(
      project.calls.single,
      startsWith('start Fix login claude-sonnet-5-5 '),
    );
  });

  testWidgets('the model menu searches the models by name', (tester) async {
    await show(tester);
    await tap(tester, find.byTooltip('Model'));
    await tester.enterText(find.byKey(const Key('model search')), 'sonnet');
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('favorite claude-opus-5-5')), findsNothing);
    await tap(tester, find.text('Claude Sonnet 5.5'));
    expect(state.model.value?.model, 'claude-sonnet-5-5');
  });

  testWidgets(
    'a starred model leads the menu under Favorites, saved to T3 Code',
    (tester) async {
      await show(tester);
      await tap(tester, find.byTooltip('Model'));
      await tap(tester, find.byKey(const Key('favorite claude-sonnet-5-5')));
      expect(find.text('Favorites'), findsOneWidget);
      expect(project.favoriteList.map((f) => f.model), ['claude-sonnet-5-5']);
    },
  );

  testWidgets(
    '→ moves onto the highlighted model’s star, ⏎ stars it, and ← returns to the model',
    (tester) async {
      await show(tester);
      await tap(tester, find.byTooltip('Model'));
      await tester.enterText(find.byKey(const Key('model search')), 'sonnet');
      await tester.pumpAndSettle();

      await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(project.favoriteList.map((f) => f.model), ['claude-sonnet-5-5']);
      expect(state.model.value?.model, 'claude-opus-5-5');

      await tester.sendKeyEvent(LogicalKeyboardKey.arrowLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(state.model.value?.model, 'claude-sonnet-5-5');
    },
  );

  testWidgets('the permissions menu picks a mode', (tester) async {
    await show(tester);
    await tap(tester, find.text('Full access'));
    await tap(tester, find.text('Auto-accept edits'));
    expect(find.text('Auto-accept edits'), findsOneWidget);

    await sendFirst(tester, 'Fix login');
    expect(project.calls.single, endsWith(' autoAcceptEdits'));
  });

  testWidgets('a model option such as effort is chosen from its chip', (
    tester,
  ) async {
    await show(
      tester,
      providers: [
        providerOf(
          models: [
            modelOf(
              'claude-opus-5-5',
              'Claude Opus 5.5',
              options: const [
                BridgeModelOption(
                  id: 'effort',
                  label: 'Effort',
                  choices: ['low', 'high'],
                  labels: ['Low', 'High'],
                  default_: 'high',
                ),
              ],
            ),
          ],
        ),
      ],
    );
    await tap(tester, find.text('High'));
    await tap(tester, find.text('Low'));
    expect(find.text('Low'), findsOneWidget);
    expect(state.model.value?.values, ['low']);
  });

  testWidgets('a thread is archived from its menu, and a running one is not', (
    tester,
  ) async {
    await show(
      tester,
      threads: [
        threadOf('thread-2', title: 'Fix login'),
        threadOf('thread-3', title: 'Run tests', running: true),
      ],
    );
    await openMenu(tester, 'Fix login');
    await tap(tester, find.text('Archive thread'));
    expect(project.calls, contains('archive thread-2 true'));

    await openMenu(tester, 'Run tests');
    await tap(tester, find.text('Archive thread'));
    expect(project.calls, isNot(contains('archive thread-3 true')));
  });

  testWidgets(
    'deleting the only thread of a worktree asks about the worktree first',
    (tester) async {
      await show(tester, threads: fixLogin(worktree: '/worktrees/fix'));
      project.onlyInWorktree = true;
      await deleteFixLogin(tester);
      await tap(tester, find.text('Delete thread'));
      expect(find.text('Delete the worktree too?'), findsOneWidget);
      expect(
        find.text(
          'This thread is the only one linked to this worktree:\n/worktrees/fix',
        ),
        findsOneWidget,
      );

      await tap(tester, find.text('Cancel'));
      expect(
        project.calls,
        contains('delete thread-2 worktree=false'),
        reason: 'Cancel keeps the worktree and still deletes the thread',
      );
    },
  );

  testWidgets('cancelling a delete deletes nothing', (tester) async {
    await show(tester, threads: fixLogin());
    await deleteFixLogin(tester);
    expect(find.text('Delete thread “Fix login”?'), findsOneWidget);
    await tap(tester, find.text('Cancel'));
    expect(project.calls.where((call) => call.startsWith('delete')), isEmpty);
  });

  testWidgets('confirming deletes the worktree with its only thread', (
    tester,
  ) async {
    await show(tester, threads: fixLogin(worktree: '/worktrees/fix'));
    project.onlyInWorktree = true;
    await deleteFixLogin(tester);
    await tap(tester, find.text('Delete thread'));
    await tap(tester, find.text('Delete worktree'));
    expect(project.calls, contains('delete thread-2 worktree=true'));
  });

  testWidgets('a worktree check that fails stops the delete and says why', (
    tester,
  ) async {
    await show(tester, threads: fixLogin(worktree: '/worktrees/fix'));
    project.onlyInWorktreeError = 'the worktree is locked';
    await deleteFixLogin(tester);
    await tap(tester, find.text('Delete thread'));
    expect(
      state.notice.value?.text,
      'Could not delete the thread: the worktree is locked',
    );
    expect(project.calls.where((call) => call.startsWith('delete')), isEmpty);
  });

  testWidgets('Settings lists its pages in T3 Code\'s groups', (tester) async {
    await show(tester);
    await tap(tester, find.byTooltip('Settings'));
    final tops = [
      for (final group in ['Preferences', 'Agents', 'Code', 'More'])
        tester.getTopLeft(inSettings(find.text(group))).dy,
    ];
    expect(tops, orderedEquals(([...tops]..sort())));
    for (final page in [
      'Shortcuts',
      'Providers',
      'Threads',
      'Worktrees',
      'Archive',
    ]) {
      expect(inSettings(find.text(page)), findsWidgets);
    }
  });

  testWidgets('Providers picks the text generation model, saved to T3 Code', (
    tester,
  ) async {
    await show(tester);
    await tap(tester, find.byTooltip('Settings'));
    await tap(tester, find.text('Providers'));
    expect(inSettings(find.text('Text generation')), findsOneWidget);

    await tap(tester, find.text('Choose model'));
    await tap(tester, find.text('Claude Sonnet 5.5').last);
    expect(project.calls, contains('text generation claude-sonnet-5-5'));
    expect(inSettings(find.text('Claude Sonnet 5.5')), findsOneWidget);
  });

  testWidgets('a superseded text generation save that fails shows no notice', (
    tester,
  ) async {
    await show(tester);
    await tap(tester, find.byTooltip('Settings'));
    await tap(tester, find.text('Providers'));
    final opus = project.textGenerationGates['claude-opus-5-5'] =
        Completer<void>();
    await tap(tester, find.text('Choose model'));
    await tap(tester, find.text('Claude Opus 5.5').last);
    await tap(tester, inSettings(find.byTooltip('Model')));
    await tap(tester, find.text('Claude Sonnet 5.5').last);
    opus.completeError(StateError('disk full'));
    await tester.pumpAndSettle();
    expect(
      find.textContaining('Could not save the text generation model'),
      findsNothing,
    );
    expect(project.textGeneration?.model, 'claude-sonnet-5-5');
  });

  testWidgets(
    'the stored text generation model is the latest selection when saves finish late',
    (tester) async {
      await show(tester);
      await tap(tester, find.byTooltip('Settings'));
      await tap(tester, find.text('Providers'));
      final opus = project.textGenerationGates['claude-opus-5-5'] =
          Completer<void>();
      await tap(tester, find.text('Choose model'));
      await tap(tester, find.text('Claude Opus 5.5').last);
      await tap(tester, inSettings(find.byTooltip('Model')));
      await tap(tester, find.text('Claude Sonnet 5.5').last);
      opus.complete();
      await tester.pumpAndSettle();
      expect(project.textGeneration?.model, 'claude-sonnet-5-5');
      expect(inSettings(find.text('Claude Sonnet 5.5')), findsOneWidget);
    },
  );

  testWidgets('Settings search opens the page of the setting it finds', (
    tester,
  ) async {
    await show(tester);
    await tap(tester, find.byTooltip('Settings'));
    await tester.enterText(
      inSettings(find.byKey(const Key('settings-search'))),
      'start from remote',
    );
    await tester.pumpAndSettle();
    await tap(tester, inSettings(find.text('Start from remote')));
    expect(inSettings(find.text('No results')), findsNothing);
    expect(
      inSettings(find.byKey(const Key('start-from-remote'))),
      findsOneWidget,
    );
    expect(inSettings(find.text('Start from remote')), findsOneWidget);
  });

  testWidgets(
    'Threads turns off auto-settle for inactive threads, saved to T3 Code',
    (tester) async {
      await show(tester);
      await tap(tester, find.byTooltip('Settings'));
      await tap(tester, inSettings(find.text('Threads')));
      await tap(
        tester,
        inSettings(find.byKey(const Key('auto-settle-inactive'))),
      );
      expect(project.calls, contains('host settings'));
      expect(project.hostSettingsValue.settleAfterDays, isNull);
      expect(
        inSettings(find.text('Days of inactivity before auto-settle')),
        findsNothing,
      );
    },
  );

  testWidgets(
    'auto-settle days outside 1 to 90 are refused where they are typed',
    (tester) async {
      await show(tester);
      await tap(tester, find.byTooltip('Settings'));
      await tap(tester, inSettings(find.text('Threads')));
      await tester.enterText(
        inSettings(find.byKey(const Key('auto-settle-days'))),
        '120',
      );
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
      expect(
        inSettings(find.text('Enter a number from 1 to 90')),
        findsOneWidget,
      );
      expect(project.calls, isNot(contains('host settings')));
      expect(project.hostSettingsValue.settleAfterDays, 7);
    },
  );

  testWidgets(
    'Threads turns on resuming and snoozing at usage limits, saved to T3 Code',
    (tester) async {
      await show(tester);
      await tap(tester, find.byTooltip('Settings'));
      await tap(tester, inSettings(find.text('Threads')));
      await tap(
        tester,
        inSettings(find.byKey(const Key('resume-limited-threads'))),
      );
      await tap(
        tester,
        inSettings(find.byKey(const Key('snooze-limited-threads'))),
      );
      expect(project.hostSettingsValue.autoResumeLimitedThreads, isTrue);
      expect(project.hostSettingsValue.snoozeLimitedThreads, isTrue);
    },
  );

  testWidgets(
    'Threads saves the base folder of new projects and the host folder layout, saved to T3 Code',
    (tester) async {
      await show(tester);
      await tap(tester, find.byTooltip('Settings'));
      await tap(tester, inSettings(find.text('Threads')));
      await tester.enterText(
        inSettings(find.byKey(const Key('add-project-base-directory'))),
        '~/Code',
      );
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tap(
        tester,
        inSettings(find.byKey(const Key('clone-into-host-folders'))),
      );
      expect(project.hostSettingsValue.addProjectBaseDirectory, '~/Code');
      expect(project.hostSettingsValue.ghqCloneLayout, isTrue);
    },
  );

  testWidgets(
    'Threads saves the thread title instructions when the field loses focus',
    (tester) async {
      await show(tester);
      await tap(tester, find.byTooltip('Settings'));
      await tap(tester, inSettings(find.text('Threads')));
      await tap(tester, inSettings(find.text('Advanced')));
      await tester.enterText(
        inSettings(find.byKey(const Key('thread-title-instructions'))),
        'Keep titles to a few words.',
      );
      FocusManager.instance.primaryFocus?.unfocus();
      await tester.pumpAndSettle();
      expect(
        project.hostSettingsValue.threadTitleInstructions,
        'Keep titles to a few words.',
      );
    },
  );

  testWidgets('Threads adds and removes snooze options, saved to T3 Code', (
    tester,
  ) async {
    await show(tester);
    await tap(tester, find.byTooltip('Settings'));
    await tap(tester, inSettings(find.text('Threads')));
    await tap(tester, inSettings(find.byKey(const Key('snooze-add'))));
    expect(project.hostSettingsValue.snoozePresets, hasLength(6));
    expect(
      project.hostSettingsValue.snoozePresets.any(
        (preset) =>
            preset.kind == BridgeSnoozeKind.after && preset.minutes == 30,
      ),
      isTrue,
    );
    await tap(tester, inSettings(find.byKey(const Key('snooze-remove-0'))));
    expect(project.hostSettingsValue.snoozePresets, hasLength(5));
  });

  testWidgets('a setting T3 Code refuses shows a notice and keeps its value', (
    tester,
  ) async {
    await show(tester);
    await tap(tester, find.byTooltip('Settings'));
    await tap(tester, inSettings(find.text('Worktrees')));
    project.hostSettingsError = StateError('T3 refused it');
    await tap(tester, inSettings(find.byKey(const Key('start-from-remote'))));
    expect(
      find.textContaining('Could not save the Worktrees settings'),
      findsOneWidget,
    );
    expect(project.hostSettingsValue.startFromRemote, isTrue);
  });

  testWidgets(
    'Worktrees stop starting new worktrees from the remote, saved to T3 Code',
    (tester) async {
      await show(tester);
      await tap(tester, find.byTooltip('Settings'));
      await tap(tester, inSettings(find.text('Worktrees')));
      await tap(tester, inSettings(find.byKey(const Key('start-from-remote'))));
      expect(project.hostSettingsValue.startFromRemote, isFalse);
    },
  );

  testWidgets(
    'Worktrees saves where new worktrees go, their submodules and naming, saved to T3 Code',
    (tester) async {
      await show(tester);
      await tap(tester, find.byTooltip('Settings'));
      await tap(tester, inSettings(find.text('Worktrees')));
      await tester.enterText(
        inSettings(find.byKey(const Key('worktree-location'))),
        '~/worktrees',
      );
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tap(tester, inSettings(find.text('Advanced').first));
      await tap(tester, inSettings(find.text('Top level only')));
      await tap(tester, inSettings(find.text('Semantic prefix')));
      expect(project.hostSettingsValue.worktreesDirectory, '~/worktrees');
      expect(
        project.hostSettingsValue.worktreeSubmodules,
        BridgeWorktreeSubmodules.topLevel,
      );
      expect(
        project.hostSettingsValue.branchNamingMode,
        BridgeBranchNamingMode.semantic,
      );
    },
  );

  testWidgets(
    'Worktrees show Inherit for unset submodules and save it back as unset',
    (tester) async {
      await show(tester);
      await tap(tester, find.byTooltip('Settings'));
      await tap(tester, inSettings(find.text('Worktrees')));
      await tap(tester, inSettings(find.text('Advanced').first));
      expect(selectedSegment('Inherit'), findsOneWidget);
      expect(selectedSegment('Recursive'), findsNothing);
      await tap(tester, inSettings(find.text('Top level only')));
      await tap(tester, inSettings(find.text('Inherit')));
      expect(
        project.hostSettingsValue.worktreeSubmodules,
        BridgeWorktreeSubmodules.inherit,
      );
    },
  );

  testWidgets(
    'Worktrees saves the naming instructions of custom naming when the field loses focus',
    (tester) async {
      await show(tester);
      await tap(tester, find.byTooltip('Settings'));
      await tap(tester, inSettings(find.text('Worktrees')));
      await tap(tester, inSettings(find.text('Custom instructions')));
      await tester.enterText(
        inSettings(find.byKey(const Key('branch-naming-instructions'))),
        'Use julius/ and the issue ID.',
      );
      FocusManager.instance.primaryFocus?.unfocus();
      await tester.pumpAndSettle();
      expect(
        project.hostSettingsValue.branchNameInstructions,
        'Use julius/ and the issue ID.',
      );
    },
  );

  testWidgets(
    'Worktrees turn on cleanup rules and set their age in days, saved to T3 Code',
    (tester) async {
      await show(tester);
      await tap(tester, find.byTooltip('Settings'));
      await tap(tester, inSettings(find.text('Worktrees')));
      await tap(
        tester,
        inSettings(find.byKey(const Key('delete-merged-worktrees'))),
      );
      await tap(
        tester,
        inSettings(find.byKey(const Key('delete-inactive-worktrees'))),
      );
      await tester.enterText(
        inSettings(find.byKey(const Key('inactive-worktree-days'))),
        '30',
      );
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
      expect(project.hostSettingsValue.worktreeOnMerge, isTrue);
      expect(project.hostSettingsValue.worktreeAfter.enabled, isTrue);
      expect(project.hostSettingsValue.worktreeAfter.days, 30);
    },
  );

  testWidgets(
    'Diffs shows the layout and default file state, saved to Liquid',
    (tester) async {
      final diff = DiffSettingsController();
      await show(tester, diff: diff);
      await tap(tester, find.byTooltip('Settings'));
      await tap(tester, inSettings(find.text('Diffs & pull requests')));
      await tap(tester, inSettings(find.text('Collapsed')));
      expect(diff.value.filesCollapsed, isTrue);
      await tap(tester, inSettings(find.text('Split')));
      expect(diff.value.layout, DiffLayout.split);
    },
  );

  testWidgets(
    'Source control saves custom commit and pull request instructions when the field loses focus',
    (tester) async {
      await show(tester);
      await tap(tester, find.byTooltip('Settings'));
      await tap(tester, inSettings(find.text('Source control & issues')));
      await tap(tester, inSettings(find.text('Custom instructions')));
      await tester.enterText(
        inSettings(find.byKey(const Key('source-control-instructions'))),
        'Keep commit subjects under 60 characters.',
      );
      FocusManager.instance.primaryFocus?.unfocus();
      await tester.pumpAndSettle();
      expect(project.hostSettingsValue.writingMode, BridgeWritingMode.custom);
      expect(
        project.hostSettingsValue.customInstructions,
        'Keep commit subjects under 60 characters.',
      );
    },
  );

  testWidgets(
    'Source control uses a separate writer model when switched on, saved to T3 Code',
    (tester) async {
      await show(tester);
      project.textGeneration = choiceOf('claude-opus-5-5');
      await tap(tester, find.byTooltip('Settings'));
      await tap(tester, inSettings(find.text('Source control & issues')));
      await tap(
        tester,
        inSettings(find.byKey(const Key('source-control-writer-switch'))),
      );
      expect(project.sourceControlWriter?.model, 'claude-opus-5-5');
      await tap(tester, find.text('Claude Opus 5.5').last);
      await tap(tester, find.text('Claude Sonnet 5.5').last);
      expect(
        project.calls,
        contains('source control writer claude-sonnet-5-5'),
      );
      expect(inSettings(find.text('Claude Sonnet 5.5')), findsOneWidget);
    },
  );

  testWidgets(
    'Settings search finds a setting by its description and opens its folded Advanced section',
    (tester) async {
      await show(tester);
      await tap(tester, find.byTooltip('Settings'));
      await tester.enterText(
        inSettings(find.byKey(const Key('settings-search'))),
        'populate',
      );
      await tester.pumpAndSettle();
      await tap(tester, inSettings(find.text('Submodules')));
      expect(inSettings(find.text('Top level only')), findsOneWidget);
    },
  );

  testWidgets('Threads reset auto-settle to T3 Code\'s defaults', (
    tester,
  ) async {
    await show(tester);
    await tap(tester, find.byTooltip('Settings'));
    await tap(tester, inSettings(find.text('Threads')));
    await tap(tester, inSettings(find.byKey(const Key('auto-settle-merged'))));
    expect(project.hostSettingsValue.settleOnMerge, isFalse);
    await tap(
      tester,
      inSettings(find.byTooltip('Reset auto-settle on merge to default')),
    );
    expect(project.hostSettingsValue.settleOnMerge, isTrue);
    await tap(
      tester,
      inSettings(find.byKey(const Key('auto-settle-inactive'))),
    );
    expect(project.hostSettingsValue.settleAfterDays, isNull);
    await tap(
      tester,
      inSettings(find.byTooltip('Reset auto-settle to default')),
    );
    expect(project.hostSettingsValue.settleAfterDays, 7);
  });

  testWidgets(
    'Worktrees reset starting new worktrees from the remote to T3 Code\'s default',
    (tester) async {
      await show(tester);
      await tap(tester, find.byTooltip('Settings'));
      await tap(tester, inSettings(find.text('Worktrees')));
      await tap(tester, inSettings(find.byKey(const Key('start-from-remote'))));
      expect(project.hostSettingsValue.startFromRemote, isFalse);
      await tap(
        tester,
        inSettings(
          find.byTooltip('Reset new worktrees start from remote to default'),
        ),
      );
      expect(project.hostSettingsValue.startFromRemote, isTrue);
    },
  );

  testWidgets('Diffs reset the layout to T3 Code\'s default', (tester) async {
    final diff = DiffSettingsController();
    await show(tester, diff: diff);
    await tap(tester, find.byTooltip('Settings'));
    await tap(tester, inSettings(find.text('Diffs & pull requests')));
    await tap(tester, inSettings(find.text('Split')));
    expect(diff.value.layout, DiffLayout.split);
    await tap(
      tester,
      inSettings(find.byTooltip('Reset diff layout to default')),
    );
    expect(diff.value.layout, DiffLayout.stacked);
  });

  testWidgets(
    'Providers list each instance with the status T3 Code shows for it',
    (tester) async {
      await show(tester);
      project.providerStatusList = const [
        BridgeProviderStatus(
          instance: 'claudeAgent',
          name: 'Claude',
          enabled: true,
          status: BridgeProviderStatusKey.ready,
          headline: 'Authenticated as ada@example.com · Subscription',
          detail: null,
          version: 'v2.1.0',
        ),
        BridgeProviderStatus(
          instance: 'codex',
          name: 'Codex',
          enabled: false,
          status: BridgeProviderStatusKey.disabled,
          headline: 'Disabled',
          detail: null,
          version: null,
        ),
      ];
      await tap(tester, find.byTooltip('Settings'));
      await tap(tester, inSettings(find.text('Providers')));
      expect(inSettings(find.text('Claude')), findsOneWidget);
      expect(
        inSettings(
          find.text('Authenticated as ada@example.com · Subscription'),
        ),
        findsOneWidget,
      );
      expect(inSettings(find.text('v2.1.0')), findsOneWidget);
      expect(inSettings(find.text('Disabled')), findsOneWidget);
    },
  );

  testWidgets(
    'Providers reset the text generation model to T3 Code\'s default',
    (tester) async {
      await show(tester);
      project.textGeneration = choiceOf('claude-opus-5-5');
      await tap(tester, find.byTooltip('Settings'));
      await tap(tester, inSettings(find.text('Providers')));
      await tap(
        tester,
        inSettings(find.byTooltip('Reset text generation model to default')),
      );
      expect(project.textGeneration?.model, 'gpt-6-luna');
      expect(project.textGeneration?.instance, 'codex');
    },
  );

  testWidgets('Projects add an action to a project, saved to T3 Code', (
    tester,
  ) async {
    await show(tester);
    project.projectList = [acmeProject];
    await tap(tester, find.byTooltip('Settings'));
    await tap(tester, inSettings(find.text('Projects')));
    await tap(tester, inSettings(find.text('Add action')));
    await tester.enterText(find.byKey(const Key('action-name')), 'Unit tests');
    await tester.enterText(find.byKey(const Key('action-command')), 'npm test');
    await tap(tester, find.text('Save action'));
    final actions = project.projectSettingsOf(acmeRoot).actions;
    expect(actions.map((action) => action.name), ['Unit tests']);
    expect(actions.single.command, 'npm test');
  });

  testWidgets(
    'Projects import the actions t3.json declares, saved to T3 Code',
    (tester) async {
      await show(tester);
      project
        ..projectList = [acmeProject]
        ..projectSettingsByRoot[acmeRoot] = BridgeProjectSettings(
          actions: const [],
          autoPull: false,
          file: BridgeProjectFile(
            status: BridgeProjectFileStatus.valid,
            actions: [lintAction],
          ),
        );
      await tap(tester, find.byTooltip('Settings'));
      await tap(tester, inSettings(find.text('Projects')));
      await tap(tester, inSettings(find.text('Import scripts')));
      await tap(tester, find.text('Lint'));
      expect(
        project
            .projectSettingsOf(acmeRoot)
            .actions
            .map((action) => action.name),
        ['Lint'],
      );
    },
  );

  testWidgets(
    'Projects turn on automatic pull for a project, saved to T3 Code',
    (tester) async {
      await show(tester);
      project.projectList = [acmeProject];
      await tap(tester, find.byTooltip('Settings'));
      await tap(tester, inSettings(find.text('Projects')));
      await tap(
        tester,
        inSettings(find.byKey(Key('automatic-pull $acmeRoot'))),
      );
      expect(project.projectSettingsOf(acmeRoot).autoPull, isTrue);
    },
  );
}

const acmeProject = BridgeHostProject(
  root: acmeRoot,
  title: 'acme-api',
  remoteUrl: null,
);

const lintAction = BridgeProjectAction(
  id: 'lint',
  name: 'Lint',
  command: 'npm run lint',
  icon: 'lint',
  runOnWorktreeCreate: false,
  waitForSetup: false,
  runOnSettle: false,
  stopOnSettle: false,
  autoOpenPreview: false,
);

Finder inSettings(Finder finder) =>
    find.descendant(of: find.byKey(const Key('settings')), matching: finder);

/// The text of a shared segment, when it is the chosen one.
Finder selectedSegment(String label) => find.ancestor(
  of: inSettings(find.text(label)),
  matching: find.byWidgetPredicate(
    (widget) => widget is Semantics && widget.properties.selected == true,
  ),
);
