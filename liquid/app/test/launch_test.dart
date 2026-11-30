import 'dart:async';
import 'dart:io';
import 'dart:math';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/launch.dart';
import 'package:liquid/src/rust/api/session.dart' show BridgeHostThread;
import 'package:liquid/src/session/backend.dart';
import 'package:liquid/src/session/projects.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/session/thread_folders.dart';
import 'package:liquid/src/settings_file.dart';

import 'fake_backend.dart';

const studio = 'ws://studio.local:3774';

({Launch launch, RustAgentHostLinks links}) windowFor(
  Map<String, String> environment, {
  Map<String?, Object> answers = const {},
  Future<HostBackend> Function(String? address)? open,
  Random? random,
  DateTime Function()? clock,
  Future<String> Function(HostBackend host)? machineOf,
  ProjectList? projects,
}) {
  final launch = launchFromEnvironment(environment, projects: projects);
  final links = RustAgentHostLinks(
    launch.state,
    environment,
    open:
        open ??
        (address) async {
          final answer = answers[address];
          if (answer is HostBackend) return answer;
          throw answer ?? 'no answer';
        },
    random: random,
    clock: clock,
    machineOf: machineOf,
  );
  return (launch: launch, links: links);
}

Iterable<String> sessionIds(Launch launch) => [
  for (final listed in launch.state.recent.value) listed.thread.id,
];

class FixedRandom implements Random {
  FixedRandom(this.value);

  final double value;

  @override
  double nextDouble() => value;

  @override
  int nextInt(int max) => 0;

  @override
  bool nextBool() => value >= 0.5;
}

class _AnswersOnce extends FakeAgentHost {
  var _reads = 0;

  @override
  Future<List<BridgeHostThread>> threads() async {
    if (_reads++ > 0) throw 'the host is down';
    return super.threads();
  }
}

class _CountingHost extends FakeAgentHost {
  var listings = 0;

  @override
  Future<List<BridgeHostThread>> threads() {
    listings++;
    return super.threads();
  }
}

void main() {
  final project = Directory.current.path;
  final environment = {'LIQUID_PROJECT': project};

  group('agent host links (ADR-0295)', () {
    test('connects This Mac and each agent host, and names one that does not answer', () async {
      final (:launch, :links) = windowFor(
        environment,
        answers: {
          null: FakeAgentHost()..threadList = [threadOf('local')],
          studio: 'no answer',
        },
      );

      await links.connect(null);
      await links.connect(studio);

      final state = launch.state;
      expect(state.answers(null), isTrue);
      expect(state.answers(studio), isFalse);
      expect(
        state.hostProblems.value[studio],
        'Liquid could not connect to the agent host $studio: no answer.',
      );
      expect(sessionIds(launch), ['local']);
    });

    test('a missing LIQUID_PROJECT is named and not listed, and no launch needs it', () async {
      final (:launch, :links) = windowFor(
        {'LIQUID_PROJECT': '/nonexistent/acme-api'},
        answers: {
          null: FakeAgentHost()..threadList = [threadOf('local')],
        },
      );

      await links.connect(null);

      expect(
        launch.problem,
        'LIQUID_PROJECT names no directory: /nonexistent/acme-api',
      );
      expect(launch.state.projects.roots.value, isEmpty);
      expect(sessionIds(launch), ['local']);
    });

    test('without LIQUID_PROJECT, Liquid starts with no launch problem and lists This Mac', () async {
      final (:launch, :links) = windowFor(
        {},
        answers: {
          null: FakeAgentHost()..threadList = [threadOf('local')],
        },
      );

      await links.connect(null);

      expect(launch.problem, isNull);
      expect(sessionIds(launch), ['local']);
    });

    test('a refresh lists every project of a host in one call and names the root of each thread', () async {
      final host = _CountingHost()
        ..threadList = [threadOf('one'), threadOf('two')]
        ..threadRoots = {'one': '/work/one', 'two': '/work/two'};
      final (:launch, :links) = windowFor(environment, answers: {null: host});

      await links.connect(null);
      await launch.state.loadStart();

      expect(host.listings, 2, reason: 'the connection and one refresh');
      expect(
        [
          for (final listed in launch.state.recent.value)
            (listed.thread.id, listed.root),
        ],
        [('one', '/work/one'), ('two', '/work/two')],
      );
    });

    test('a path that cannot be used is named on This Mac', () async {
      final (:launch, :links) = windowFor({
        'LIQUID_PROJECT': project,
        'META_HARNESS_HOME': 'meta-data',
      });
      await links.connect(null);
      expect(
        launch.state.hostProblems.value[null],
        'META_HARNESS_HOME must be an absolute path: meta-data',
      );
    });

    test('a host for new sessions connects first, and starts there once it answers', () async {
      final answers = <String?, Object>{
        null: FakeAgentHost(),
        studio: 'no answer',
      };
      final (:launch, :links) = windowFor(environment, answers: answers);

      expect(
        await links.startOn(studio),
        'Liquid could not connect to the agent host $studio: no answer.',
      );
      expect(launch.state.startAddress, isNull);

      answers[studio] = FakeAgentHost()..threadList = [threadOf('studio')];
      expect(await links.startOn(studio), isNull);
      expect(launch.state.startAddress, studio);
      expect(sessionIds(launch), ['studio']);
    });

    test(
      'a host for new sessions waits for a connection already in progress',
      () async {
        final attempt = Completer<HostBackend>();
        final (:launch, :links) = windowFor(
          environment,
          open: (address) => attempt.future,
        );

        unawaited(links.connect(studio));
        final starting = links.startOn(studio);
        await pumpEventQueue();
        attempt.complete(FakeAgentHost()..threadList = [threadOf('studio')]);

        expect(await starting, isNull);
        expect(launch.state.startAddress, studio);
      },
    );

    test('a new thread without a project starts in a new folder on This Mac, supervised', () async {
      final folders = Directory.systemTemp.createTempSync('liquid-threads');
      addTearDown(() => folders.deleteSync(recursive: true));
      final host = FakeAgentHost();
      final state = SessionState(
        host,
        folders: ThreadFolders(
          folders.path,
          clock: () => DateTime(2026, 11, 30, 9, 5),
        ),
      );
      addTearDown(state.dispose);
      state.model.value = choiceOf('claude-opus-5-5');

      expect(await state.send('Build it'), isTrue);

      expect(host.startRoots, ['${folders.path}/2026-11-30 0905']);
      expect(
        host.calls,
        contains(
          'start Build it claude-opus-5-5 base=null worktree=null supervised',
        ),
      );
      expect(Directory(host.startRoots.single).existsSync(), isTrue);
    });

    test('a new thread in a project starts there with full access', () async {
      final host = FakeAgentHost();
      final state = SessionState(
        host,
        projects: ProjectList(first: '/work/one'),
      );
      addTearDown(state.dispose);
      state.model.value = choiceOf('claude-opus-5-5');
      state.chooseStartRoot('/work/one');

      expect(await state.send('Build it'), isTrue);

      expect(host.startRoots, ['/work/one']);
      expect(
        host.calls,
        contains(
          'start Build it claude-opus-5-5 base=null worktree=null fullAccess',
        ),
      );
    });

    test('remembered projects are written to projects.json and listed after LIQUID_PROJECT', () async {
      final folder = Directory.systemTemp.createTempSync('liquid-projects');
      addTearDown(() => folder.deleteSync(recursive: true));
      final file = SettingsFile(File('${folder.path}/projects.json'));
      final projects = await ProjectList.load(file, first: '/work/one');

      await projects.add('/work/two');
      await projects.add('/work/one');

      expect(projects.roots.value, ['/work/one', '/work/two']);
      final reloaded = await ProjectList.load(file, first: '/work/one');
      expect(reloaded.roots.value, ['/work/one', '/work/two']);
      expect(await file.load(), {
        'projects': ['/work/two'],
      });
    });

    testWidgets(
      'an agent host that does not answer is retried in the background, with T3\'s backoff',
      (tester) async {
        var opens = 0;
        final (:launch, :links) = windowFor(
          environment,
          random: FixedRandom(0),
          open: (address) async {
            opens++;
            if (opens < 4) throw 'no answer';
            return FakeAgentHost();
          },
        );

        unawaited(links.connect(studio));
        await tester.pump();
        expect(opens, 1);

        for (final (milliseconds, attempts) in [
          (999, 1),
          (1, 2),
          (1999, 2),
          (1, 3),
          (3999, 3),
          (1, 4),
        ]) {
          await tester.pump(Duration(milliseconds: milliseconds));
          expect(opens, attempts, reason: 'after $milliseconds ms more');
        }
        expect(launch.state.answers(studio), isTrue);
        expect(launch.state.hostProblems.value, isEmpty);
      },
    );

    testWidgets(
      'coming back to the app retries a host that waits on its backoff at once',
      (tester) async {
        var opens = 0;
        final (:launch, :links) = windowFor(
          environment,
          random: FixedRandom(0),
          open: (address) async {
            opens++;
            if (opens == 1) throw 'no answer';
            return FakeAgentHost();
          },
        );
        unawaited(links.connect(studio));
        await tester.pump();
        expect(opens, 1);

        links.retryAll();
        await tester.pump();

        expect(opens, 2);
        expect(launch.state.answers(studio), isTrue);
        await tester.pump(const Duration(hours: 1));
        expect(opens, 2, reason: 'the answered host is not retried');
      },
    );

    testWidgets(
      'a host that drops a live connection is retried after a quarter second, as T3 does',
      (tester) async {
        var opens = 0;
        final (:launch, :links) = windowFor(
          environment,
          random: FixedRandom(0),
          open: (address) async {
            opens++;
            return _AnswersOnce();
          },
        );
        await links.connect(studio);
        expect(launch.state.answers(studio), isTrue);

        await launch.state.loadStart();
        expect(launch.state.answers(studio), isFalse);

        await tester.pump(const Duration(milliseconds: 124));
        expect(opens, 1);
        await tester.pump(const Duration(milliseconds: 1));
        expect(opens, 2);
        expect(launch.state.answers(studio), isTrue);
      },
    );

    testWidgets(
      'removing an agent host while it connects ends that attempt, its retries and its project, and pairing it again connects it',
      (tester) async {
        var opens = 0;
        final attempt = Completer<HostBackend>();
        final (:launch, :links) = windowFor(
          environment,
          random: FixedRandom(0),
          open: (address) {
            opens++;
            return opens == 1 ? attempt.future : Future.value(FakeAgentHost());
          },
          machineOf: (_) async => 'server',
        );

        unawaited(links.connect(studio));
        await tester.pump();
        links.disconnect(studio);
        final gone = FakeAgentHost();
        attempt.complete(gone);
        await tester.pump(const Duration(hours: 1));

        expect(launch.state.answers(studio), isFalse);
        expect(gone.closed, isTrue);
        expect(opens, 1, reason: 'no retry ran');

        await links.connect(studio);
        expect(launch.state.answers(studio), isTrue);
      },
    );

    testWidgets(
      'a failed attempt for a host removed meanwhile schedules no retry',
      (tester) async {
        var opens = 0;
        final attempt = Completer<HostBackend>();
        final (:launch, :links) = windowFor(
          environment,
          random: FixedRandom(0),
          open: (address) {
            opens++;
            return attempt.future;
          },
        );

        unawaited(links.connect(studio));
        await tester.pump();
        links.disconnect(studio);
        attempt.completeError('no answer');
        await tester.pump(const Duration(hours: 1));

        expect(opens, 1);
        expect(launch.state.hostProblems.value, isEmpty);
      },
    );
  });
}
