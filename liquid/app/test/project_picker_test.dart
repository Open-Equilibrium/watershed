import 'dart:async';
import 'dart:io';
import 'dart:math';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/session.dart' show BridgePermissions;
import 'package:liquid/src/session/projects.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/session/thread_folders.dart';
import 'package:liquid/src/settings_file.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/theme/tokens.g.dart';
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
    'New thread opens the project picker with No project preselected, and a project starts the new thread there',
    (tester) async {
      final state = stateWith(remembered: ['/work/two']);
      await show(tester, state);

      await chooseNewThread(tester, 'New thread');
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
    'the project picker marks the current project, not the highlighted row',
    (tester) async {
      final state = stateWith(remembered: ['/work/two']);
      await show(tester, state);
      final semantics = tester.ensureSemantics();

      await chooseNewThread(tester, 'New thread');
      await tester.pumpAndSettle();
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await tester.pumpAndSettle();

      expect(
        tester.getSemantics(find.byKey(const Key('project no project'))),
        isSemantics(isButton: true, isSelected: true),
      );
      expect(
        tester.getSemantics(find.byKey(Key('project $acmeRoot'))),
        isSemantics(isButton: true, isSelected: false),
      );
      semantics.dispose();
    },
  );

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

  test('Remove project saves the remembered list without the removed root, and never removes LIQUID_PROJECT', () async {
    final file = SettingsFile(File('${folders.path}/projects.json'));
    final projects = ProjectList(
      first: acmeRoot,
      remembered: ['/work/two', '/work/three'],
      file: file,
    );

    await projects.remove('/work/two');
    await projects.remove(acmeRoot);

    expect(projects.roots.value, [acmeRoot, '/work/three']);
    expect(await file.load(), {
      'projects': ['/work/three'],
    });
  });

  testWidgets(
    'a project picked in the New thread picker starts on the host chosen for threads, and a row\'s New thread keeps that choice',
    (tester) async {
      final studio = FakeAgentHost()..hostName = 'Studio mini';
      final state = stateWith(remembered: ['/work/two']);
      await state.addHost(studioAddress, studio);
      await state.startOn(studioAddress);
      await show(tester, state);

      await chooseNewThread(tester, 'New thread');
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('project /work/two')));
      await tester.pumpAndSettle();
      expect(state.startHost, same(studio));

      state.chooseStartRoot(acmeRoot, address: null);
      await tester.pumpAndSettle();
      expect(state.startHost, same(host));
      expect(state.startAddress, studioAddress);
    },
  );

  test('No project starts on This Mac even while another agent host is the start host', () async {
    final state = stateWith();
    await state.addHost(studioAddress, FakeAgentHost());
    await state.startOn(studioAddress);

    expect(state.startRoot.value, isNull);
    expect(state.startHost, same(host));
  });

  test(
    'switching the start host after a project starts No project supervised',
    () async {
      final state = stateWith();
      await state.loadStart();
      await state.addHost(studioAddress, FakeAgentHost());
      state.chooseStartRoot(acmeRoot);
      await state.startOn(studioAddress);

      expect(await state.send('Plan the trip'), isTrue);
      expect(
        host.calls
            .where((call) => call.startsWith('start Plan the trip'))
            .single,
        endsWith('supervised'),
      );
    },
  );

  test('a project picked while the No project folder is made keeps the start supervised', () async {
    final state = stateWith();
    await state.loadStart();
    final sent = state.send('Plan the trip');
    state.chooseStartRoot(acmeRoot);
    expect(await sent, isTrue);

    expect(
      host.calls.where((call) => call.startsWith('start Plan the trip')).single,
      endsWith('supervised'),
    );
  });

  test('a New thread on another host\'s project row does not carry this Mac\'s model', () async {
    final studio = FakeAgentHost()..hostName = 'Studio mini';
    final state = stateWith();
    await state.loadStart();
    await state.addHost(studioAddress, studio);
    state.model.value = choiceOf('mine');
    state.chooseStartRoot('/work/studio-app', address: studioAddress);
    await pumpEventQueue();

    expect(state.model.value?.model, isNot('mine'));
  });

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

  test('Full access set on an open thread does not carry into the next No project start', () async {
    host.threadList = [threadOf('open', title: 'Open')];
    host.threadRoots = {'open': acmeRoot};
    final state = stateWith();
    await state.loadStart();
    await state.open('open', root: acmeRoot);
    await pumpEventQueue();
    await state.setPermissions(BridgePermissions.fullAccess);
    await state.newSession();
    await pumpEventQueue();

    expect(await state.send('Plan the trip'), isTrue);
    expect(
      host.calls.where((call) => call.startsWith('start Plan the trip')).single,
      endsWith('supervised'),
    );
  });

  test(
    'New thread for another host from an open thread does not carry its model',
    () async {
      host.threadList = [threadOf('open', title: 'Open')];
      host.threadRoots = {'open': acmeRoot};
      final studio = FakeAgentHost()..hostName = 'Studio mini';
      final state = stateWith();
      await state.loadStart();
      await state.addHost(studioAddress, studio);
      await state.open('open', root: acmeRoot);
      await pumpEventQueue();
      state.model.value = choiceOf('mine');
      state.chooseStartRoot('/work/studio-app', address: studioAddress);
      await state.newSession();
      await pumpEventQueue();

      expect(state.model.value?.model, isNot('mine'));
    },
  );

  test(
    'Supervised chosen for a project on the start page survives New agent',
    () async {
      final state = stateWith();
      await state.loadStart();
      state.chooseStartRoot(acmeRoot);
      await state.setPermissions(BridgePermissions.supervised);
      await state.newSession();
      await pumpEventQueue();

      expect(await state.send('Plan the trip'), isTrue);
      expect(
        host.calls
            .where((call) => call.startsWith('start Plan the trip'))
            .single,
        endsWith('supervised'),
      );
    },
  );

  test('a start that fails leaves no empty No project folder behind', () async {
    final state = SessionState(
      host,
      projects: ProjectList(),
      folders: ThreadFolders(folders.path),
    );
    await state.loadStart();
    host.openError = 'the host is busy';

    expect(await state.send('Plan the trip'), isFalse);
    expect(folders.listSync(), isEmpty);
  });

  test(
    'a base branch read for a project that is no longer chosen is not kept',
    () async {
      final state = stateWith(remembered: ['/work/two']);
      final read = Completer<void>();
      host.gitBackend.gates['refs'] = read;

      state.chooseStartRoot(acmeRoot);
      await pumpEventQueue();
      state.chooseStartRoot(null);
      read.complete();
      await pumpEventQueue();

      expect(state.base.value, isNull);
    },
  );

  test('projects.json saves are written one at a time, in the order they were made', () async {
    final file = OrderedSettingsFile(File('${folders.path}/projects.json'));
    final projects = ProjectList(first: acmeRoot, file: file);

    await Future.wait([projects.add('/work/a'), projects.add('/work/b')]);

    expect(file.maxInFlight, 1);
    expect(file.landed, {
      'projects': ['/work/a', '/work/b'],
    });
  });
  testWidgets(
    'a session in a No project folder says No project in its header',
    (tester) async {
      final scratch = '${folders.path}/2026-11-30 0905';
      host.threadList = [threadOf('scratch', title: 'Scratch')];
      host.threadRoots = {'scratch': scratch};
      final state = stateWith();
      await state.loadStart();
      await state.open('scratch', root: scratch);
      await show(tester, state);

      expectOne(
        find.descendant(
          of: find.byKey(const Key('session-header')),
          matching: find.text('No project'),
        ),
      );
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
      await state.send('Plan the trip');

      expect(host.calls.last, endsWith(' built-in'));
    },
  );

  testWidgets('New thread shows its focus ring when the keyboard reaches it', (
    tester,
  ) async {
    await show(tester, stateWith());
    final newThread = find.byKey(const Key('new-thread'));
    await tabTo(tester, newThread);
    final ws = tester.element(newThread).ws;
    expect(
      boxOf(tester, newThread).border,
      Border.all(color: ws.focus, width: WsMetrics.focusWidth),
    );
  });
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
