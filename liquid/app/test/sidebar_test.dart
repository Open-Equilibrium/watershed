import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/host_settings.dart';
import 'package:liquid/src/session/other_git_hosts.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/settings_file.dart';
import 'package:liquid/src/settings/host_settings_pane.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

Future<FakeAgentHost> showThreads(
  WidgetTester tester,
  List<BridgeThreadSummary> threads, {
  BridgeHostSettingsPatch? settings,
  DateTime Function()? clock,
}) async {
  final host = FakeAgentHost()..threadList = threads;
  if (settings case final patch?) {
    host.hostSettingsValue = applyHostSettingsPatch(
      host.hostSettingsValue,
      patch,
    );
  }
  final state = SessionState(host);
  if (clock != null) state.clock = clock;
  await state.loadStart();
  await pumpApp(tester, AgentShell(state: state), size: const Size(1200, 800));
  await tester.pump();
  return host;
}

Future<void> openMenu(WidgetTester tester, String title) async {
  await tester.tap(find.text(title), buttons: kSecondaryButton);
  await tester.pumpAndSettle();
}

double rowTop(WidgetTester tester, String id) =>
    tester.getTopLeft(find.byKey(Key('session-$id'))).dy;

Future<void> chord(
  WidgetTester tester,
  LogicalKeyboardKey key, {
  bool shift = false,
}) async {
  await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
  if (shift) await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
  await tester.sendKeyEvent(key);
  if (shift) await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
  await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
  await tester.pumpAndSettle();
}

class _Disk extends SettingsFile {
  _Disk([this.saved]) : super(File('unused'));

  Map<String, Object?>? saved;

  @override
  Future<Map<String, Object?>?> load() async => saved;

  @override
  Future<void> save(Map<String, Object?> next) async => saved = next;
}

const _gitRows = [Key('sidebar pull requests'), Key('sidebar issues')];
const _alwaysRows = [Key('sidebar usage'), Key('sidebar workflows')];

void _expectGitRows(bool shown) {
  for (final row in _gitRows) {
    expect(find.byKey(row), shown ? findsOneWidget : findsNothing);
  }
  for (final row in _alwaysRows) {
    expectOne(find.byKey(row));
  }
}

void main() {
  testWidgets('the Pull requests and Issues rows show only while an agent '
      'host has a Git project outside GitHub; Usage and Workflows always', (
    tester,
  ) async {
    final host = FakeAgentHost()..gitProjectList = [];
    final state = SessionState(host);
    await pumpApp(
      tester,
      AgentShell(state: state),
      size: const Size(1200, 800),
    );
    await tester.pumpAndSettle();
    _expectGitRows(false);

    final github = FakeAgentHost()..gitProjectList = [acmeGitProject];
    await state.addHost('build-box', github);
    await tester.pumpAndSettle();
    _expectGitRows(false);

    final tracker = FakeAgentHost()..gitProjectList = [acmeGitLabProject];
    await state.addHost('build-box', tracker);
    await tester.pumpAndSettle();
    _expectGitRows(true);

    await state.removeHost('build-box');
    await tester.pumpAndSettle();
    _expectGitRows(false);

    host.gitProjectList = [acmeGitLabProject];
    await state.loadStart();
    await tester.pumpAndSettle();
    _expectGitRows(true);
  });

  testWidgets('an agent host\'s Git projects are remembered on this device, '
      'so an offline host still counts until it reconnects without one', (
    tester,
  ) async {
    final disk = _Disk({
      'hosts': ['build-box'],
    });
    final state = SessionState(
      null,
      otherGitHosts: await OtherGitHosts.load(disk),
    );
    await pumpApp(
      tester,
      AgentShell(state: state),
      size: const Size(1200, 800),
    );
    await tester.pumpAndSettle();
    _expectGitRows(true);

    await state.addHost('build-box', FakeAgentHost()..gitProjectList = []);
    await tester.pumpAndSettle();
    _expectGitRows(false);
    expect(disk.saved, {'hosts': <String>[]});
  });

  testWidgets('Pin thread in a thread’s menu moves the thread to the top of '
      'the list', (tester) async {
    final host = await showThreads(tester, [
      threadOf('one', title: 'Fix login', updatedMs: 2),
      threadOf('two', title: 'Add tests', updatedMs: 1),
    ]);
    expect(rowTop(tester, 'two'), greaterThan(rowTop(tester, 'one')));

    await openMenu(tester, 'Add tests');
    await tap(tester, find.text('Pin thread'));

    expect(host.calls, ['pin two']);
    expect(rowTop(tester, 'two'), lessThan(rowTop(tester, 'one')));
  });

  testWidgets('⌘⇧P pins the open thread and ⌘⇧S settles it', (tester) async {
    final host = FakeAgentHost()
      ..threadList = [threadOf('thread-1', title: 'Fix login')];
    final state = SessionState(host);
    await state.loadStart();
    await pumpApp(
      tester,
      AgentShell(state: state),
      size: const Size(1200, 800),
    );
    await state.openThread('thread-1', root: acmeRoot);
    await tester.pumpAndSettle();

    await chord(tester, LogicalKeyboardKey.keyP, shift: true);
    expect(host.calls, contains('pin thread-1'));

    await chord(tester, LogicalKeyboardKey.keyS, shift: true);
    expect(host.calls, contains('settle thread-1'));
  });

  testWidgets('Snooze waits under the Snoozed shelf until Wake thread brings '
      'the thread back', (tester) async {
    final host = await showThreads(tester, [
      threadOf('one', title: 'Fix login'),
      threadOf('two', title: 'Add tests'),
    ]);

    await openMenu(tester, 'Add tests');
    await tap(tester, find.text('Snooze'));
    await tap(tester, find.text('In 1 hour'));

    expect(host.calls.single, startsWith('snooze two '));
    expectOne(find.text('Snoozed'));
    expectNone(find.byKey(const Key('session-two')));

    await tap(tester, find.text('Snoozed'));
    await openMenu(tester, 'Add tests');
    await tap(tester, find.text('Wake thread'));

    expect(host.calls.last, 'unsnooze two');
    expectNone(find.text('Snoozed'));
  });

  testWidgets('an archived thread leaves the list, and Settings › Archive '
      'restores it', (tester) async {
    final host = await showThreads(tester, [
      threadOf('old', title: 'Old plan', archived: true),
      threadOf('one', title: 'Fix login'),
    ]);
    expectNone(find.text('Old plan'));

    await tap(tester, find.byTooltip('Settings'));
    await tap(tester, find.text('Archive'));
    await tap(tester, find.text('Unarchive'));

    expect(host.calls, ['archive old false']);
  });

  testWidgets('Copy › Branch is offered only for a thread on a branch', (
    tester,
  ) async {
    await showThreads(tester, [
      threadOf('one', title: 'Fix login', branch: 'fix/login'),
      threadOf('two', title: 'Add tests'),
    ]);
    await openMenu(tester, 'Fix login');
    await tap(tester, find.text('Copy'));
    expectOne(find.text('Branch'));
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    await openMenu(tester, 'Add tests');
    await tap(tester, find.text('Copy'));
    expectOne(find.text('Path'));
    expectNone(find.text('Branch'));
  });

  testWidgets('Regenerate title asks T3 for a new title and reads '
      'Regenerating… while T3 writes it', (tester) async {
    final host = await showThreads(tester, [
      threadOf('one', title: 'Fix login'),
      threadOf('two', title: 'Add tests', regeneratingTitle: true),
    ]);
    await openMenu(tester, 'Fix login');
    await tap(tester, find.text('Regenerate title'));
    expect(host.calls, ['regenerateTitle one']);
    await openMenu(tester, 'Add tests');
    expectOne(find.text('Regenerating…'));
  });

  testWidgets('Move to project… moves the thread into another project of its '
      'host, or out of every project', (tester) async {
    final host = await showThreads(tester, [
      threadOf('one', title: 'Fix login'),
    ]);
    host.projectList = const [
      BridgeHostProject(root: acmeRoot, title: 'acme-api'),
      BridgeHostProject(root: '/work/web', title: 'web'),
    ];
    await openMenu(tester, 'Fix login');
    await tap(tester, find.text('Move to project…'));
    expectOne(find.text('Move thread to project'));
    expectOne(
      find.text(
        'The conversation stays with the thread. Files stay in their current '
        'folder.',
      ),
    );
    await tester.enterText(find.byKey(const Key('move project search')), 'zz');
    await tester.pumpAndSettle();
    expectOne(find.text('No matching projects.'));
    await tester.enterText(find.byKey(const Key('move project search')), 'we');
    await tester.pumpAndSettle();
    await tap(tester, find.text('web'));
    await tap(tester, find.text('Move thread'));
    expect(host.calls, ['move one /work/web']);
  });

  testWidgets('moving the open thread opens it in its new project, and Enter '
      'picks the option that has the focus', (tester) async {
    final host = FakeAgentHost()
      ..threadList = [threadOf('thread-1', title: 'Fix login')]
      ..projectList = const [
        BridgeHostProject(root: '/work/api', title: 'api'),
        BridgeHostProject(root: '/work/web', title: 'web'),
      ];
    final state = SessionState(host);
    await state.loadStart();
    await pumpApp(
      tester,
      AgentShell(state: state),
      size: const Size(1200, 800),
    );
    await state.openThread('thread-1', root: acmeRoot);
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const Key('session-thread-1')),
      buttons: kSecondaryButton,
    );
    await tester.pumpAndSettle();
    await tap(tester, find.text('Move to project…'));
    await tap(tester, find.text('api'));
    Focus.of(tester.element(find.text('web'))).requestFocus();
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(host.calls, isNot(contains(startsWith('move '))));
    await tap(tester, find.text('Move thread'));
    expect(host.calls, contains('move thread-1 /work/web'));
    expect(host.openedRoots, [acmeRoot, '/work/web']);
  });

  testWidgets('a thread T3 keeps without a project says No project, and the '
      'move dialog opens at once and offers real projects only', (
    tester,
  ) async {
    final host = FakeAgentHost()
      ..threadList = [threadOf('one', title: 'Fix login')]
      ..threadRoots['one'] = '/Users/ann/.meta-harness/t3/scratch'
      ..projectList = const [
        BridgeHostProject(
          root: '/Users/ann/.meta-harness/t3/scratch',
          title: 'No project',
        ),
        BridgeHostProject(
          root: '/Users/ann/Documents/Liquid/Threads/2026-12-13 1030',
          title: '2026-12-13 1030',
        ),
        BridgeHostProject(root: '/work/web', title: 'web'),
      ];
    final state = SessionState(host);
    await state.loadStart();
    await pumpApp(
      tester,
      AgentShell(state: state),
      size: const Size(1200, 800),
    );
    expectOne(
      find.descendant(
        of: find.byKey(const Key('session-one')),
        matching: find.text('No project'),
      ),
    );
    expectNone(find.text('scratch'));
    final reading = host.gates['hostProjects'] = Completer<void>();
    await openMenu(tester, 'Fix login');
    await tap(tester, find.text('Move to project…'));
    expectOne(find.text('Move thread to project'));
    reading.complete();
    await tester.pumpAndSettle();
    expectOne(find.text('web'));
    expectNone(find.text('2026-12-13 1030'));
    expect(
      find.descendant(
        of: find.byType(ActionDialog),
        matching: find.text('No project'),
      ),
      findsNothing,
    );
  });

  testWidgets('Enter in the project search does not move the thread to a '
      'project the search hides, and a host that is gone is reported', (
    tester,
  ) async {
    final host = FakeAgentHost()
      ..threadList = [threadOf('one', title: 'Fix login')]
      ..projectList = const [
        BridgeHostProject(root: '/work/api', title: 'api'),
        BridgeHostProject(root: '/work/web', title: 'web'),
      ];
    final state = SessionState(host);
    await state.loadStart();
    await pumpApp(
      tester,
      AgentShell(state: state),
      size: const Size(1200, 800),
    );
    await openMenu(tester, 'Fix login');
    await tap(tester, find.text('Move to project…'));
    await tap(tester, find.text('api'));
    await tester.enterText(find.byKey(const Key('move project search')), 'web');
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(host.calls, isNot(contains(startsWith('move '))));
    final gone = state.hostProjectsOf('gone.example');
    await expectLater(gone, throwsStateError);
  });

  testWidgets('Enter on a day of the custom snooze picks that day', (
    tester,
  ) async {
    final host = await showThreads(tester, [
      threadOf('one', title: 'Fix login'),
    ]);
    await openMenu(tester, 'Fix login');
    await tap(tester, find.text('Snooze'));
    await tap(tester, find.text('Custom…'));
    await tap(tester, find.byTooltip('Next month'));
    Focus.of(tester.element(find.text('15'))).requestFocus();
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(host.calls, isEmpty);
    await tap(tester, find.widgetWithText(PrimaryButton, 'Snooze'));
    final until = DateTime.fromMillisecondsSinceEpoch(
      int.parse(host.calls.single.split(' ').last),
    );
    expect(until.day, 15);
  });

  testWidgets('a custom snooze takes no more digits than a date can hold', (
    tester,
  ) async {
    final host = await showThreads(tester, [
      threadOf('one', title: 'Fix login'),
    ]);
    await openMenu(tester, 'Fix login');
    await tap(tester, find.text('Snooze'));
    await tap(tester, find.text('Custom…'));
    await tap(tester, find.text('Duration'));
    await tap(tester, find.text('Days'));
    await tester.enterText(
      find.byKey(const Key('snooze amount')),
      '1000000000000',
    );
    await tap(tester, find.widgetWithText(PrimaryButton, 'Snooze'));
    expect(tester.takeException(), isNull);
    expect(
      int.parse(host.calls.single.split(' ').last),
      greaterThan(DateTime.now().millisecondsSinceEpoch),
    );
  });

  testWidgets('Snooze ▸ Custom… snoozes for a chosen duration', (tester) async {
    final host = await showThreads(tester, [
      threadOf('one', title: 'Fix login'),
    ]);
    await openMenu(tester, 'Fix login');
    await tap(tester, find.text('Snooze'));
    await tap(tester, find.text('Custom…'));
    expectOne(find.text('Custom snooze'));
    await tap(tester, find.text('Duration'));
    await tester.enterText(find.byKey(const Key('snooze amount')), '3');
    await tap(tester, find.widgetWithText(PrimaryButton, 'Snooze'));
    final until = int.parse(host.calls.single.split(' ').last);
    final expected = DateTime.now().add(const Duration(hours: 3));
    expect(
      (until - expected.millisecondsSinceEpoch).abs(),
      lessThan(60 * 1000),
    );
  });

  testWidgets('a card names its state in T3 Code\'s words, and its hover '
      'card shows the branch and worktree', (tester) async {
    await showThreads(tester, [
      threadOf(
        'one',
        title: 'Fix login',
        state: BridgeThreadState.pendingApproval,
      ),
      threadOf(
        'two',
        title: 'Add tests',
        state: BridgeThreadState.awaitingInput,
      ),
      threadOf(
        'three',
        title: 'Ship it',
        state: BridgeThreadState.completed,
        branch: 'feature/ship',
        worktree: '/work/wt/ship',
      ),
    ]);
    expectOne(find.text('Pending Approval'));
    expectOne(find.text('Awaiting Input'));
    expectOne(find.text('Completed'));
    final gesture = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await gesture.addPointer(location: Offset.zero);
    addTearDown(gesture.removePointer);
    await gesture.moveTo(tester.getCenter(find.text('Ship it')));
    await tester.pump(const Duration(milliseconds: 700));
    await tester.pumpAndSettle();
    expectOne(find.textContaining('\nfeature/ship', findRichText: true));
    expectOne(find.textContaining('/work/wt/ship', findRichText: true));
  });

  testWidgets('a Git thread\'s card shows its branch after the agent host and '
      'an open or draft pull request after the title; the hover card names '
      'any pull request', (tester) async {
    await showThreads(tester, [
      threadOf(
        'open',
        title: 'Fix login timeout',
        branch: 'fix/login-timeout',
        pullRequest: const BridgeThreadPullRequest(
          number: 212,
          state: BridgePullRequestState.open,
          checks: BridgeChecksState.passing,
        ),
      ),
      threadOf(
        'draft',
        title: 'Add CSV export',
        branch: 'feat/csv-export',
        pullRequest: const BridgeThreadPullRequest(
          number: 215,
          state: BridgePullRequestState.draft,
          checks: BridgeChecksState.running,
        ),
      ),
      threadOf(
        'merged',
        title: 'Why is the nightly slow',
        branch: 'perf/nightly',
        pullRequest: const BridgeThreadPullRequest(
          number: 48,
          state: BridgePullRequestState.merged,
          checks: BridgeChecksState.none,
        ),
      ),
      threadOf('plain', title: 'Plan the release notes'),
    ]);
    Finder on(String id, Finder found) =>
        find.descendant(of: find.byKey(Key('session-$id')), matching: found);

    expectOne(on('open', find.text('fix/login-timeout')));
    expectOne(on('open', find.text('212')));
    expectOne(on('draft', find.text('215')));
    expectOne(on('merged', find.text('perf/nightly')));
    expectNone(on('merged', find.text('48')));
    expectNone(on('plain', find.text('·')));

    final gesture = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await gesture.addPointer(location: Offset.zero);
    addTearDown(gesture.removePointer);
    for (final (title, line) in [
      ('Fix login timeout', 'Pull request #212 · Open · Checks passing'),
      ('Add CSV export', 'Pull request #215 · Draft · Checks running'),
      ('Why is the nightly slow', 'Pull request #48 · Merged'),
    ]) {
      await gesture.moveTo(tester.getCenter(find.text(title)));
      await tester.pump(const Duration(milliseconds: 700));
      await tester.pumpAndSettle();
      expectOne(find.textContaining(line, findRichText: true));
      await gesture.moveTo(Offset.zero);
      await tester.pumpAndSettle(const Duration(seconds: 2));
    }
  });

  testWidgets(
    'a working card shows how long its run has gone on as T3 does, counting '
    'each second under a minute',
    (tester) async {
      var now = DateTime(2026, 12, 15, 10);
      final since = now.millisecondsSinceEpoch;
      await showThreads(tester, [
        threadOf(
          'one',
          title: 'Fix login',
          running: true,
          state: BridgeThreadState.working,
          placement: placementOf(working: true, workingSinceMs: since - 12000),
        ),
        threadOf(
          'two',
          title: 'Ship it',
          running: true,
          state: BridgeThreadState.working,
          placement: placementOf(
            working: true,
            workingSinceMs: since - 3900000,
          ),
        ),
        threadOf(
          'three',
          title: 'Port it',
          running: true,
          state: BridgeThreadState.working,
          placement: placementOf(working: true, workingSinceMs: since + 5000),
        ),
        threadOf(
          'four',
          title: 'Test it',
          running: true,
          state: BridgeThreadState.working,
          placement: placementOf(working: true, workingSinceMs: since - 125000),
        ),
      ], clock: () => now);
      await tester.tap(find.byKey(const Key('shelf-working')));
      await tester.pumpAndSettle();
      expectOne(find.textContaining('Working 12s'));
      expectOne(find.textContaining('Working 1h 5m'));
      expectOne(find.textContaining('Working 0s'));
      expectOne(find.textContaining('Working 2m'));
      now = now.add(const Duration(seconds: 1));
      await tester.pump(const Duration(seconds: 1));
      expectOne(find.textContaining('Working 13s'));
    },
  );

  testWidgets(
    'Settled sits at the bottom of the sidebar while nothing works or '
    'snoozes',
    (tester) async {
      await showThreads(tester, [
        threadOf(
          'one',
          title: 'Fix login',
          placement: placementOf(settled: true),
        ),
      ]);
      final sidebar = tester.getRect(find.byType(Sidebar));
      final settled = tester.getRect(find.byKey(const Key('shelf-settled')));
      expect(settled.top, greaterThan(sidebar.top + sidebar.height * 0.6));
    },
  );

  testWidgets(
    'Settled stays at the bottom of the sidebar while a thread works or '
    'snoozes',
    (tester) async {
      await showThreads(tester, [
        threadOf(
          'one',
          title: 'Fix login',
          placement: placementOf(settled: true),
        ),
        threadOf(
          'two',
          title: 'Add tests',
          state: BridgeThreadState.working,
          placement: placementOf(working: true),
        ),
        threadOf(
          'three',
          title: 'Ship it',
          placement: placementOf(snoozedUntilMs: 4102444800000),
        ),
      ]);
      final sidebar = tester.getRect(find.byType(Sidebar));
      final settled = tester.getRect(find.byKey(const Key('shelf-settled')));
      expect(settled.top, greaterThan(sidebar.top + sidebar.height * 0.6));
    },
  );

  testWidgets('a pinned thread dragged above another takes the place between '
      'them, and an active one dropped on Settled settles', (tester) async {
    final host = await showThreads(tester, [
      threadOf(
        'one',
        title: 'Fix login',
        placement: placementOf(pinned: true, pinOrderKey: 'h'),
      ),
      threadOf(
        'two',
        title: 'Add tests',
        placement: placementOf(pinned: true, pinOrderKey: 'n'),
      ),
      threadOf('three', title: 'Ship it'),
    ]);
    await tester.drag(
      find.byKey(const Key('drag two')),
      tester.getTopLeft(find.byKey(const Key('session-one'))) -
          tester.getCenter(find.byKey(const Key('drag two'))) +
          const Offset(20, 4),
    );
    await tester.pumpAndSettle();
    expect(host.calls, ['reorder two pinned null h']);
    await tester.drag(
      find.byKey(const Key('drag three')),
      tester.getCenter(find.byKey(const Key('shelf-settled'))) -
          tester.getCenter(find.byKey(const Key('drag three'))),
    );
    await tester.pumpAndSettle();
    expect(host.calls.last, 'settle three');
  });

  testWidgets('a settled card dragged into Active is un-settled there, and a '
      'drop whose pin fails moves nothing', (tester) async {
    final host = await showThreads(tester, [
      threadOf(
        'one',
        title: 'Fix login',
        placement: placementOf(pinned: true, pinOrderKey: 'h'),
      ),
      threadOf('two', title: 'Add tests'),
      threadOf(
        'three',
        title: 'Ship it',
        placement: placementOf(settled: true),
      ),
    ]);
    await tap(tester, find.byKey(const Key('shelf-settled')));
    await tester.drag(
      find.byKey(const Key('drag three')),
      tester.getTopLeft(find.byKey(const Key('session-two'))) -
          tester.getCenter(find.byKey(const Key('drag three'))) +
          const Offset(20, 4),
    );
    await tester.pumpAndSettle();
    expect(host.calls.first, 'unsettle three');
    expect(host.calls.last, startsWith('reorder three active null '));

    host
      ..calls.clear()
      ..failures['changeThread'] = StateError('offline');
    await tester.drag(
      find.byKey(const Key('drag two')),
      tester.getTopLeft(find.byKey(const Key('session-one'))) -
          tester.getCenter(find.byKey(const Key('drag two'))) +
          const Offset(20, 4),
    );
    await tester.pumpAndSettle();
    expect(host.calls, isEmpty);
  });

  testWidgets('Rename thread shows the name field once the thread has '
      'attached, and renames that thread', (tester) async {
    final host = await showThreads(tester, [
      threadOf('one', title: 'Fix login'),
    ]);
    final attaching = Completer<void>();
    host.session.gates['subscribe'] = attaching;

    await openMenu(tester, 'Fix login');
    await tap(tester, find.text('Rename thread'));
    expectNone(find.byKey(const Key('rename field')));

    attaching.complete();
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('rename field')), 'Login fix');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(host.calls, contains('rename one Login fix'));
  });

  testWidgets('a thread that does not attach gets no name field', (
    tester,
  ) async {
    final host = await showThreads(tester, [
      threadOf('one', title: 'Fix login'),
    ]);
    host.session.failures['subscribe'] = StateError('offline');

    await openMenu(tester, 'Fix login');
    await tap(tester, find.text('Rename thread'));
    expectNone(find.byKey(const Key('rename field')));
  });
}
