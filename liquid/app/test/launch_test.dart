import 'dart:async';
import 'dart:io';
import 'dart:math';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent_hosts/agent_hosts.dart';
import 'package:liquid/src/launch.dart';
import 'package:liquid/src/rust/api/capabilities.dart';
import 'package:liquid/src/session/backend.dart';
import 'package:liquid/src/session/projects.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/settings_file.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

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

class FixedRandom(final double value) implements Random {
  @override
  double nextDouble() => value;

  @override
  int nextInt(int max) => 0;

  @override
  bool nextBool() => value >= 0.5;
}

void main() {
  final project = Directory.current.path;
  final environment = {'LIQUID_PROJECT': project};

  group('agent host links (ADR-0295)', () {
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

    test('a host that is not connected is refused, not replaced by the own '
        'one', () async {
      final answers = <String?, Object>{null: FakeAgentHost()};
      final (launch: _, :links) = windowFor(environment, answers: answers);
      await links.connect(null);
      await expectLater(
        () => links.host(studio).capabilitiesFollows(),
        throwsA(isA<AgentHostsError>()),
      );
    });

    test('what was meant for one agent host never reaches another one at its '
        'address', () async {
      final now = FakeAgentHost()..environment = 'env-new';
      final (:launch, :links) = windowFor(environment, answers: {studio: now});
      await links.connect(studio);
      const north = BridgeFollows(workspace: 'area', name: 'North');
      const desired = BridgeCapabilities(
        instructions: [],
        skills: [],
        mcpServers: [],
      );
      expect(links.environmentOf(studio), 'env-new');
      now.calls.clear();

      for (final send in <Future<Object?> Function()>[
        () => links.host(studio, 'env-old').capabilitiesFollow(north),
        () => links
            .host(studio, 'env-old')
            .capabilitiesApply(north, desired, [], []),
        () =>
            links.host(studio, 'env-old').capabilitiesCompare('area', desired),
        () => links.host(studio, 'env-old').capabilitiesCurrent(),
        () => links.host(studio, 'env-old').capabilitiesFollows(),
        () => links.host(studio, 'env-old').capabilitiesVersions(),
        () => links.host(studio, 'env-old').capabilitiesSetVersionCheck(false),
        () => links.host(studio, 'env-old').capabilitiesFixVersion('{}'),
        () => links.host(studio, 'env-old').capabilitiesSetThreads(),
        () => links.host(studio, 'env-old').capabilitiesSets(),
        () => links
            .host(studio, 'env-old')
            .capabilitiesCheck('mail.json', '{}', mcpServer: true),
      ]) {
        await expectLater(send, throwsStateError);
      }
      expect(now.calls, isEmpty);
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

    test('a remote host is asked at once who it is and what it runs on, and '
        'removing it meanwhile ends the attempt', () async {
      final kind = Completer<String>();
      final id = Completer<void>();
      final host = FakeAgentHost()..gates['environmentId'] = id;
      var kinds = 0;
      final (:launch, :links) = windowFor(
        environment,
        answers: {studio: host},
        machineOf: (_) {
          kinds++;
          return kind.future;
        },
      );
      final linked = links.connect(studio);
      await pumpEventQueue();
      expect((kinds, host.reads['environmentId']), (1, 1));

      links.disconnect(studio);
      kind.complete('laptop');
      id.complete();
      await linked;
      expect(host.closed, isTrue);
      expect(launch.state.answers(studio), isFalse);
    });

    test('the own service is found again once it says it runs', () async {
      final home = Directory.systemTemp.createTempSync('liquid-service-');
      addTearDown(() => home.deleteSync(recursive: true));
      var runs = false;
      final (:launch, :links) = windowFor(
        {'META_HARNESS_HOME': home.path},
        open: (_) async => runs ? FakeAgentHost() : throw 'no answer',
        random: FixedRandom(1),
      );
      for (var tries = 0; tries < 10; tries++) {
        await links.connect(null);
      }
      runs = true;
      File('${home.path}/connection.json.new')
        ..writeAsStringSync('{}')
        ..renameSync('${home.path}/connection.json');
      await answerOutside('the service', () => launch.state.answers(null));
    });

    testWidgets('a host lost again while its first reads run is tried again', (
      tester,
    ) async {
      var opens = 0;
      final first = FakeAgentHost()..failures['threads'] = StateError('gone');
      final slow = first.gates['providers'] = Completer();
      final (:launch, :links) = windowFor(
        environment,
        random: FixedRandom(0),
        open: (_) async => ++opens == 1 ? first : FakeAgentHost(),
      );
      launch.state.chooseStartRoot('/work/acme-api');
      unawaited(links.connect(null));
      await tester.pump(const Duration(minutes: 1));
      expect(launch.state.answers(null), isFalse);
      slow.complete();
      await tester.pump(const Duration(minutes: 1));
      expect(launch.state.answers(null), isTrue);
      expect(opens, 2);
    });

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

    testWidgets('a dropped connection is retried after a quarter second', (
      tester,
    ) async {
      final hosts = <FakeAgentHost>[];
      final (:launch, :links) = windowFor(
        environment,
        random: FixedRandom(0),
        open: (_) async {
          hosts.add(FakeAgentHost());
          return hosts.last;
        },
      );
      await links.connect(studio);
      hosts.single.failures['threads'] = StateError('the host is down');
      await launch.state.loadStart();
      await tester.pump(const Duration(milliseconds: 125));
      expect(hosts, hasLength(2));
    });

    testWidgets('a changed network connects the lost hosts at once', (
      tester,
    ) async {
      final answers = <String?, Object>{studio: 'no answer'};
      final (:launch, :links) = windowFor(
        environment,
        answers: answers,
        random: FixedRandom(1),
      );
      await links.connect(studio);
      answers[studio] = FakeAgentHost();
      links.networkChanged();
      await tester.pump();
      expect(launch.state.answers(studio), isTrue);
      links.disconnect(studio);
      await tester.pump(const Duration(hours: 1));
    });
  });
}
