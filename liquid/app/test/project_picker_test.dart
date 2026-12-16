import 'dart:async';
import 'dart:io';
import 'dart:math';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/session/projects.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/session/thread_folders.dart';
import 'package:liquid/src/settings_file.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'fake_workspace.dart';
import 'focus_kit.dart';

void main() {
  late Directory folders;
  late FakeAgentHost host;
  late String pickedFolder;

  setUp(() {
    folders = Directory.systemTemp.createTempSync('liquid-picker');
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

      expect(await state.agents.start('Watch the feeds'), isFalse);
      expect(folders.listSync(), isEmpty);
    },
  );

  testWidgets(
    'a project saved after a person input keeps the Page they moved to open',
    (tester) async {
      final workspace = WorkspaceState(FakeWorkspace());
      addTearDown(workspace.dispose);
      workspace.open.value = await workspace.start(show: true);
      final file = GatedSettingsFile(File('${folders.path}/projects.json'));
      final state = SessionState(
        host,
        projects: ProjectList(first: acmeRoot, file: file),
        folders: ThreadFolders(folders.path),
      );
      await pumpApp(
        tester,
        AgentShell(state: state, workspace: workspace),
        size: const Size(1200, 800),
      );
      final page = workspace.open.value;
      expect(page, isNotNull);

      workspace.askLiquid!('Build an App here: ');
      await tester.pumpAndSettle();
      file.gate = Completer<void>();
      await tester.tap(find.byKey(const Key('project add')));
      await tester.pumpAndSettle();
      workspace.personInput();
      file.gate!.complete();
      await tester.pumpAndSettle();

      expect(workspace.open.value, page);
    },
  );

  testWidgets(
    'New thread with Liquid AI starts the thread on the built-in agent',
    (tester) async {
      final state = stateWith(remembered: ['/work/two']);
      await show(tester, state);

      await chooseNewThread(tester, 'New thread with Liquid AI');
      await tester.tap(find.byKey(Key('project $acmeRoot')));
      await tester.pumpAndSettle();
      expect(state.nextBuiltIn.value, isTrue);
      await state.thread.send('Plan the trip');

      expect(host.calls.last, endsWith(' built-in'));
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

const studioAddress = 'ws://studio.local:3774';

class GatedSettingsFile extends SettingsFile {
  GatedSettingsFile(super.file);

  Completer<void>? gate;

  @override
  Future<void> save(Map<String, Object?> json) async {
    await gate?.future;
  }
}

class OrderedSettingsFile extends SettingsFile {
  OrderedSettingsFile(super.file);

  int _inFlight = 0;
  int maxInFlight = 0;
  Map<String, Object?>? landed;

  @override
  Future<void> save(Map<String, Object?> json) async {
    _inFlight++;
    maxInFlight = max(maxInFlight, _inFlight);
    await Future<void>.delayed(const Duration(milliseconds: 5));
    landed = json;
    _inFlight--;
  }
}
