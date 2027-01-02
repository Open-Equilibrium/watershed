import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/session/projects.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/session/thread_folders.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

void main() {
  late Directory folders;
  late FakeAgentHost host;
  late String pickedFolder;

  setUp(() {
    folders = .systemTemp.createTempSync('liquid-picker');
    pickedFolder = '/work/three';
    SourcePlatform.pickFolder = () async => pickedFolder;
    host = FakeAgentHost()
      ..threadList = [
        threadOf('one', title: 'Fix login'),
        threadOf('two', title: 'Add tests'),
      ]
      ..threadRoots = {'one': acmeRoot, 'two': '/work/two'};
  });

  tearDown(() => folders.deleteSync(recursive: true));

  SessionState stateWith({List<String> remembered = const []}) => SessionState(
    host,
    projects: ProjectList(first: acmeRoot, remembered: remembered),
    folders: ThreadFolders(folders.path),
  );

  Future<void> show(WidgetTester tester, SessionState state) async {
    await pumpApp(
      tester,
      AgentShell(state: state),
      size: const Size(1200, 800),
    );
    await tester.pump();
  }

  testWidgets('remote project selection uses only the chosen host', (
    tester,
  ) async {
    final state = stateWith();
    final remote = FakeAgentHost()
      ..environment = 'studio'
      ..hostName = 'Studio'
      ..taskProjectList = const [
        TaskProject(
          id: 'site',
          root: '/srv/site',
          title: 'Site',
          switchedOff: [],
        ),
      ];
    await state.addHost('studio', remote);
    await show(tester, state);
    await tap(tester, find.byTooltip('Agent host'));
    await tap(
      tester,
      find.descendant(of: find.byType(Menu), matching: find.text('Studio')),
    );
    expectOne(find.text('Choose a project on Studio'));
    await expectLater(
      state.newTarget(state.thread),
      throwsA(
        isA<StateError>().having(
          (error) => error.message,
          'message',
          contains('Choose a project on Studio'),
        ),
      ),
    );
    await chooseNewThread(tester, 'New thread');
    expectNone(find.byKey(const Key('project $acmeRoot')));
    expectNone(find.byKey(const Key('project add')));
    await tap(tester, find.byKey(const Key('project /srv/site')));
    expect(
      (state.startHostAddress, state.startRoot.value),
      ('studio', '/srv/site'),
    );
    expectOne(find.text('Run on Studio'));
  });

  testWidgets('the project picker has choices even without saved projects', (
    tester,
  ) async {
    final state = SessionState(host, projects: ProjectList());
    await show(tester, state);
    await chooseNewThread(tester, 'New thread');
    expectOne(find.byKey(const Key('project no project')));
    expectNone(find.text('No results'));
  });

  testWidgets(
    'Add project… opens the folder panel, remembers the folder and starts there',
    (tester) async {
      final state = stateWith();
      await show(tester, state);

      await chooseNewThread(tester, 'New thread');
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('project add')));
      await tester.pumpAndSettle();

      expect(state.projects.roots.value, [acmeRoot, pickedFolder]);
      expect(state.startRoot.value, pickedFolder);
    },
  );

  testWidgets(
    'Remove project in the New thread picker forgets a remembered project, and deletes no folder',
    (tester) async {
      final project = Directory('${folders.path}/empty-app')..createSync();
      host.threadList = [];
      final state = stateWith(remembered: [project.path]);
      await state.loadStart();
      await show(tester, state);

      await chooseNewThread(tester, 'New thread');
      await tester.tap(
        find.descendant(
          of: find.byKey(Key('project ${project.path}')),
          matching: find.byTooltip('More actions'),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Remove project'));
      await tester.pumpAndSettle();

      expectNone(find.byKey(Key('project ${project.path}')));
      expect(state.projects.roots.value, [acmeRoot]);
      expect(project.existsSync(), isTrue);
    },
  );

  test(
    'an agent start that fails leaves no empty No project folder behind',
    () async {
      final state = SessionState(
        host,
        projects: ProjectList(),
        folders: ThreadFolders(folders.path),
      );
      await state.loadStart();
      host.failures['agentStart'] = 'the host is busy';

      expect(
        await state.agents.start(state.thread, 'Watch the feeds'),
        isFalse,
      );
      expect(folders.listSync(), isEmpty);
    },
  );
}

Future<void> chooseNewThread(WidgetTester tester, String label) async {
  await tester.tap(find.byKey(const Key('new-thread')));
  await tester.pumpAndSettle();
  await tester.tap(
    find.descendant(of: find.byType(Menu), matching: find.text(label)),
  );
  await tester.pumpAndSettle();
}
