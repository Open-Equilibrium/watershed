import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/session/projects.dart';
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
    'the sidebar groups each project\'s threads under its folder, and No project threads under No project',
    (tester) async {
      host.threadList = [
        ...host.threadList,
        threadOf('scratch', title: 'Scratch'),
      ];
      host.threadRoots['scratch'] = '${folders.path}/2026-11-30 0905';
      final state = stateWith(remembered: ['/work/two']);
      await state.loadStart();
      await show(tester, state);

      double rowOf(String text) => tester
          .getTopLeft(
            find.descendant(
              of: find.byType(Sidebar),
              matching: find.text(text),
            ),
          )
          .dy;
      final acme = rowOf('acme-api');
      final two = rowOf('two');
      final fix = rowOf('Fix login');
      final tests = rowOf('Add tests');
      final none = rowOf('No project');
      final scratch = rowOf('Scratch');
      expect(acme < fix && fix < two && two < tests, isTrue);
      expect(none > tests && none < scratch, isTrue);
    },
  );

  testWidgets(
    'with no projects and no threads, the sidebar asks for a project folder and adds it',
    (tester) async {
      final state = SessionState(
        host,
        projects: ProjectList(),
        folders: ThreadFolders(folders.path),
      );
      host.threadList = [];
      await state.loadStart();
      await show(tester, state);

      expectOne(find.text('Add a project folder to start threads in it.'));
      await tester.tap(find.byKey(const Key('add-project')));
      await tester.pumpAndSettle();

      expect(state.projects.roots.value, [pickedFolder]);
      expectOne(find.text('three'));
    },
  );

  testWidgets(
    'New thread opens the project picker with No project preselected, and a project starts the new thread there',
    (tester) async {
      final state = stateWith(remembered: ['/work/two']);
      await show(tester, state);

      await tester.tap(find.byKey(const Key('new-thread')));
      await tester.pumpAndSettle();
      expectOne(find.byKey(const Key('project picker')));
      expectOne(find.byKey(const Key('project no project')));
      expectOne(find.byKey(Key('project $acmeRoot')));
      expectOne(find.byKey(const Key('project /work/two')));

      await tester.tap(find.byKey(Key('project $acmeRoot')));
      await tester.pumpAndSettle();

      expectNone(find.byKey(const Key('project picker')));
      expect(state.startRoot.value, acmeRoot);
      expectOne(find.text('What should we build in acme-api?'));
    },
  );

  testWidgets(
    'Add project… opens the folder panel, remembers the folder and starts there',
    (tester) async {
      final state = stateWith();
      await show(tester, state);

      await tester.tap(find.byKey(const Key('new-thread')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('project add')));
      await tester.pumpAndSettle();

      expect(state.projects.roots.value, [acmeRoot, pickedFolder]);
      expect(state.startRoot.value, pickedFolder);
    },
  );

  testWidgets(
    'the start page project chip says Choose project… until a project is picked, and typing filters the picker',
    (tester) async {
      final state = stateWith(remembered: ['/work/two']);
      await show(tester, state);

      expectOne(find.text('What should we build?'));
      expectOne(find.text('Choose project…'));
      await tester.tap(find.byKey(const Key('start project')));
      await tester.pumpAndSettle();
      await tester.enterText(find.byKey(const Key('project search')), 'two');
      await tester.pumpAndSettle();
      expectNone(find.byKey(Key('project $acmeRoot')));
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(state.startRoot.value, '/work/two');
      expectOne(find.text('What should we build in two?'));
    },
  );
}
