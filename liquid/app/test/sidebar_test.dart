import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/agent/thread_card.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/host_settings.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/git_hosts.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/settings/snooze_options.dart';
import 'package:liquid/src/settings_file.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

const window = Size(1200, 800);

const _webProject = HostProject(root: '/work/web', title: 'web');

class _Disk(var Map<String, Object?>? saved) extends SettingsFile {
  this : super(File('unused'));

  @override
  Future<Map<String, Object?>?> load() async => saved;

  @override
  Future<void> save(Map<String, Object?> next) async => saved = next;
}

void _expectGitRows(bool shown) {
  for (final row in ['pull requests', 'issues']) {
    expect(
      find.byKey(Key('sidebar $row')),
      shown ? findsOneWidget : findsNothing,
    );
  }
  for (final row in ['usage', 'workflows']) {
    expectOne(find.byKey(Key('sidebar $row')));
  }
}

Finder _card(String id) => find.byKey(Key('session-$id'));

void main() {
  test('a Sunday snooze rolls to next Sunday, Monday is tomorrow', () {
    final sunday = DateTime(2026, 12, 27, 8);
    final items = snoozeMenu([
      for (final day in [SnoozeDay.sunday, SnoozeDay.monday])
        BridgeSnoozePreset(kind: .at, minutes: 0, day: day, time: '09:00'),
    ], sunday);
    expect(items.first.wake, DateTime(2026, 12, 28, 9));
    expect(items[1].wake, DateTime(2027, 1, 3, 9));
  });

  Future<ChatBench> showThreads(
    WidgetTester tester,
    List<BridgeThreadSummary> threads, {
    List<HostProject> projects = const [],
    DateTime Function()? clock,
    void Function(FakeAgentHost host)? prepare,
  }) => showChat(
    tester,
    open: null,
    size: window,
    threads: threads,
    clock: clock,
    prepare: (host) {
      if (projects.isNotEmpty) host.projectList = projects;
      prepare?.call(host);
    },
  );

  Future<ChatBench> showLogin(
    WidgetTester tester, {
    List<HostProject> projects = const [],
  }) => showThreads(tester, [
    threadOf('one', title: 'Fix login'),
  ], projects: projects);

  Future<void> dropAbove(WidgetTester tester, String id, String target) async {
    final handle = find.byKey(ValueKey((null as String?, id)));
    await tester.drag(
      handle,
      tester.getTopLeft(_card(target)) -
          tester.getCenter(handle) +
          const Offset(20, 4),
    );
    await tester.pumpAndSettle();
  }

  testWidgets('the Pull requests and Issues rows show only while an agent '
      'host has a Git project; Usage and Workflows always', (tester) async {
    final bench = await showChat(
      tester,
      open: null,
      size: window,
      gitProjects: [],
    );
    _expectGitRows(false);
    for (final (projects, shown) in [
      (const <HostProject>[], false),
      (const [acmeGitProject], true),
    ]) {
      await bench.state.addHost(
        'build-box',
        FakeAgentHost()..gitProjectList = projects,
      );
      await tester.pumpAndSettle();
      _expectGitRows(shown);
    }
    await bench.state.removeHost('build-box');
    await tester.pumpAndSettle();
    _expectGitRows(false);

    bench.host.gitProjectList = [acmeGitLabProject];
    await bench.state.loadStart();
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
    final state = SessionState(null, gitHosts: await GitHosts.load(disk));
    await pumpApp(tester, AgentShell(state: state), size: window);
    _expectGitRows(true);

    await state.addHost('build-box', FakeAgentHost()..gitProjectList = []);
    await tester.pumpAndSettle();
    _expectGitRows(false);
    expect(disk.saved, {'hosts': <String>[]});
  });

  testWidgets('a thread’s menu pins it to the top, renews its title and '
      'snoozes it under the Snoozed shelf until Wake thread', (tester) async {
    final bench = await showThreads(tester, [
      threadOf('one', title: 'Fix login', updatedMs: 2, branch: 'fix/login'),
      threadOf('two', title: 'Add tests', updatedMs: 1),
      threadOf('three', title: 'Ship it', regeneratingTitle: true),
    ], clock: () => DateTime(2026, 12, 22, 9));
    final calls = bench.host.calls;
    double top(String id) => tester.getTopLeft(_card(id)).dy;
    expect(top('two'), greaterThan(top('one')));
    await bench.choose('Add tests', ['Pin thread']);
    expect(calls, ['pin two']);
    expect(top('two'), lessThan(top('one')));

    await bench.choose('Fix login', ['Regenerate title']);
    expect(calls.last, 'regenerateTitle one');
    await bench.openMenu('Ship it');
    expectOne(find.text('Regenerating…'));
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();

    for (final (title, branch) in [
      ('Fix login', findsOneWidget),
      ('Add tests', findsNothing),
    ]) {
      await bench.choose(title, ['Copy other']);
      expectOne(find.text('Path'));
      expect(find.text('Branch'), branch);
      await tester.sendKeyEvent(.escape);
      await tester.pumpAndSettle();
      await tester.sendKeyEvent(.escape);
      await tester.pumpAndSettle();
    }

    await bench.choose('Add tests', ['Snooze', 'In 1 hour']);
    expect(calls.last, startsWith('snooze two '));
    expectNone(_card('two'));
    await tap(tester, find.text('Snoozed'));
    await bench.choose('Add tests', ['Wake thread']);
    expect(calls.last, 'unsnooze two');
    expectNone(find.text('Snoozed'));
  });

  testWidgets('Rename thread waits until the thread has attached', (
    tester,
  ) async {
    final field = find.byKey(const Key('rename field'));
    final bench = await showLogin(tester);
    final attaching = bench.session.gates['subscribe'] = Completer<void>();
    await bench.choose('Fix login', ['Rename thread']);
    expectNone(field);
    attaching.complete();
    await tester.pumpAndSettle();
    await tester.enterText(field, 'Login fix');
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    expect(bench.host.calls, contains('rename one Login fix'));
  });

  testWidgets('⌘⇧P pins the open thread and ⌘⇧S settles it', (tester) async {
    final bench = await showChat(
      tester,
      size: window,
      threads: [threadOf('thread-1', title: 'Fix login')],
    );
    await bench.press(.keyP, shift: true);
    expect(bench.host.calls, contains('pin thread-1'));
    await bench.press(.keyS, shift: true);
    expect(bench.host.calls, contains('settle thread-1'));
  });

  testWidgets('an archived thread leaves the list, and Settings › Archive '
      'restores it', (tester) async {
    final bench = await showThreads(tester, [
      threadOf('old', title: 'Old plan', archived: true),
      threadOf('one', title: 'Fix login'),
    ]);
    expectNone(find.text('Old plan'));
    await tap(tester, find.byTooltip('Settings'));
    await tap(tester, find.text('Archive'));
    await tap(tester, find.text('Unarchive'));
    expect(bench.host.calls, ['archive old false']);
  });

  testWidgets('Move to project… searches the host’s projects, and Enter in '
      'the search never moves the thread to a hidden one', (tester) async {
    final bench = await showLogin(
      tester,
      projects: const [
        HostProject(root: '/work/api', title: 'api'),
        _webProject,
        HostProject(
          root: '/Users/ann/Documents/Liquid/Threads/2026-12-13 1030',
          title: '2026-12-13 1030',
        ),
      ],
    );
    final search = find.byKey(const Key('move project search'));
    await bench.choose('Fix login', ['Move to project…', 'api']);
    expectNone(find.text('2026-12-13 1030'));
    expectOne(
      find.text(
        'The conversation stays with the thread. Files stay in their current '
        'folder.',
      ),
    );
    await tester.enterText(search, 'web');
    await tester.pump();
    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();
    expect(bench.host.calls, isEmpty);

    await tester.enterText(search, 'zz');
    await tester.pumpAndSettle();
    expectOne(find.text('No matching projects.'));
    await tester.enterText(search, 'we');
    await tester.pumpAndSettle();
    await tap(tester, find.text('web'));
    await tap(tester, find.text('Move thread'));
    expect(bench.host.calls, ['move one /work/web']);
    await expectLater(
      bench.state.hostProjectsOf('gone.example'),
      throwsStateError,
    );
  });

  testWidgets('Snooze ▸ Custom… snoozes to a day picked with Enter or for a '
      'duration, however many digits are typed', (tester) async {
    late ChatBench bench;
    Future<void> custom() async {
      bench = await showLogin(tester);
      await bench.choose('Fix login', ['Snooze', 'Custom…']);
    }

    Future<DateTime> until() async {
      await tap(tester, find.widgetWithText(PrimaryButton, 'Snooze'));
      expect(tester.takeException(), isNull);
      final ms = int.parse(bench.host.calls.single.split(' ').last);
      return .fromMillisecondsSinceEpoch(ms);
    }

    final amount = find.byKey(const Key('snooze amount'));
    await custom();
    await tap(tester, find.byTooltip('Next month'));
    Focus.of(tester.element(find.text('15'))).requestFocus();
    await tester.pump();
    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();
    expect(bench.host.calls, isEmpty);
    expect((await until()).day, 15);

    await custom();
    await tap(tester, find.text('Duration'));
    await tester.enterText(amount, '3');
    final short = (await until()).difference(.now());
    expect((short - const Duration(hours: 3)).inSeconds.abs(), lessThan(60));

    await custom();
    await tap(tester, find.text('Duration'));
    await tap(tester, find.text('Days'));
    await tester.enterText(amount, '1000000000000');
    expect((await until()).isAfter(.now()), isTrue);

    await tap(tester, find.byKey(const Key('shelf-snoozed')));
    await tap(tester, inside(_card('one'), find.byTooltip('Wake thread')));
    expect(bench.host.calls.last, 'unsnooze one');
  });

  testWidgets('a working card shows how long its run has gone on as T3 does, '
      'counting each second under a minute', (tester) async {
    var now = DateTime(2026, 12, 15, 10);
    final since = now.millisecondsSinceEpoch;
    await showThreads(tester, [
      for (final (title, ago) in [
        ('Fix login', 12000),
        ('Ship it', 3900000),
        ('Port it', -5000),
        ('Test it', 125000),
      ])
        threadOf(
          title,
          running: true,
          state: .working,
          placement: placementOf(working: true, workingSinceMs: since - ago),
        ),
    ], clock: () => now);
    await tap(tester, find.byKey(const Key('shelf-working')));
    for (final time in ['12s', '1h 5m', '0s', '2m']) {
      expectOne(find.textContaining('Working $time'));
    }
    now = now.add(const Duration(seconds: 1));
    await tester.pump(const Duration(seconds: 1));
    expectOne(find.textContaining('Working 13s'));
  });

  testWidgets('Settled sits at the bottom of the sidebar, with or without '
      'threads that work or snooze', (tester) async {
    final settled = threadOf(
      'one',
      title: 'Fix login',
      placement: placementOf(settled: true),
    );
    for (final others in [
      <BridgeThreadSummary>[],
      [
        threadOf('two', state: .working, placement: placementOf(working: true)),
        threadOf(
          'three',
          placement: placementOf(snoozedUntilMs: 4102444800000),
        ),
      ],
    ]) {
      await showThreads(tester, [settled, ...others]);
      final sidebar = tester.getRect(find.byType(Sidebar));
      expect(
        tester.getRect(find.byKey(const Key('shelf-settled'))).top,
        greaterThan(sidebar.top + sidebar.height * 0.6),
      );
      await tester.pumpWidget(const SizedBox());
    }
  });

  testWidgets('dragging a card reorders the pinned ones, settles, un-settles '
      'and moves nothing when its pin fails', (tester) async {
    final bench = await showThreads(tester, [
      for (final (id, key) in [('one', 'h'), ('two', 'n')])
        threadOf(id, placement: placementOf(pinned: true, pinOrderKey: key)),
      threadOf('three'),
      threadOf('four'),
      threadOf('five', placement: placementOf(settled: true)),
    ]);
    final calls = bench.host.calls;
    await dropAbove(tester, 'two', 'one');
    expect(calls, ['reorder two pinned null h']);

    final handle = find.byKey(const ValueKey((null as String?, 'three')));
    final shelf = find.byKey(const Key('shelf-settled'));
    await tester.drag(
      handle,
      tester.getCenter(shelf) - tester.getCenter(handle),
    );
    await tester.pumpAndSettle();
    expect(calls.last, 'settle three');

    calls.clear();
    await tap(tester, shelf);
    await dropAbove(tester, 'five', 'four');
    expect(calls.first, 'unsettle five');
    expect(calls.last, startsWith('reorder five active null '));

    calls.clear();
    bench.host.failures['changeThread'] = StateError('offline');
    await dropAbove(tester, 'four', 'one');
    expect(calls, isEmpty);
  });

  testWidgets('a list of 100 threads builds only the rows in reach', (
    tester,
  ) async {
    await showThreads(tester, [
      for (var index = 0; index < 100; index++) threadOf('t$index'),
    ]);
    expect(find.byType(ThreadCard).evaluate().length, lessThan(40));
  });
}
