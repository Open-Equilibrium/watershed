import 'dart:async';
import 'dart:io';
import 'dart:ui' show AppExitResponse;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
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
  }) => showChat(
    tester,
    open: null,
    size: window,
    threads: threads,
    clock: clock,
    prepare: (host) {
      if (projects.isNotEmpty) host.projectList = projects;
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

  test('the agent hosts with Git projects are read back', () async {
    final dir = Directory.systemTemp.createTempSync();
    addTearDown(() => dir.deleteSync(recursive: true));
    final file = File('${dir.path}/hosts.json')
      ..writeAsStringSync('{"hosts":["build-box"]}');
    final read = await GitHosts.load(SettingsFile(file));
    expect(read.value, {'build-box'});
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
    await letArrive(tester, attaching);
    await tester.enterText(field, 'Login fix');
    await pressDone(tester);
    expect(bench.host.calls, contains('rename one Login fix'));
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
    final search = find.byKey(const Key('archive search'));
    await tester.enterText(search, 'plan OLD');
    await tester.pumpAndSettle();
    expectOne(find.text('Old plan'));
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
    await bench.choose('Fix login', ['Move to project…']);
    expectNone(find.text('2026-12-13 1030'));
    expectText(
      'The conversation stays with the thread. Files stay in their current '
      'folder.',
    );
    await tester.enterText(search, 'zz');
    await tester.pumpAndSettle();
    expectOne(find.text('No results'));
    await tester.enterText(search, 'web');
    await tester.pump();
    await tester.sendKeyEvent(.enter);
    await tester.enterText(search, 'zz');
    await tester.pumpAndSettle();
    expect(bench.host.calls, isEmpty);
    expectOne(find.text('web'));
    expectNone(find.text('api'));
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
    await tapTexts(tester, ['Duration', 'Days']);
    await tester.enterText(amount, '1000000000000');
    expect((await until()).isAfter(.now()), isTrue);

    await tap(tester, find.byKey(const Key('shelf-snoozed')));
    await hoverTap(tester, inside(_card('one'), find.byTooltip('Wake thread')));
    expect(bench.host.calls.last, 'unsnooze one');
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

  testWidgets(
    'a typed thread name is kept when its field is left, when another '
    'thread opens and when Liquid quits',
    (tester) async {
      final field = find.byKey(const Key('rename field'));
      Future<ChatBench> typed(String name) async {
        final bench = await showThreads(tester, [
          threadOf('one', title: 'Fix login'),
          threadOf('two', title: 'Fix logout'),
        ]);
        final attaching = bench.session.gates['subscribe'] = Completer<void>();
        await bench.choose('Fix login', ['Rename thread']);
        attaching.complete();
        await tester.pumpAndSettle();
        await tester.enterText(field, name);
        return bench;
      }

      var bench = await typed('Left');
      FocusManager.instance.primaryFocus!.unfocus();
      await tester.pumpAndSettle();
      expectNone(field);
      expect(bench.host.calls, contains('rename one Left'));

      bench = await typed('Switched');
      await bench.pick('Fix logout', FakeSession(id: 'two'));
      expect(bench.host.calls, contains('rename one Switched'));

      bench = await typed('Quit');
      final renaming = bench.host.gates['rename'] = Completer<void>();
      AppExitResponse? answer;
      unawaited(
        tester.binding.handleRequestAppExit().then((given) => answer = given),
      );
      await tester.pump(const Duration(milliseconds: 100));
      expect(answer, isNull);
      renaming.complete();
      await tester.pumpAndSettle();
      expect(answer, AppExitResponse.exit);
      expect(bench.host.calls, contains('rename one Quit'));
    },
  );
}
