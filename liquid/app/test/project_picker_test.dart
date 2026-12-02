import 'dart:async';
import 'dart:io';
import 'dart:math';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/session.dart' show BridgePermissions;
import 'package:liquid/src/session/projects.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/session/thread_folders.dart';
import 'package:liquid/src/settings_file.dart';
import 'package:liquid/src/theme/machine_icon.dart';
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

  Future<void> openMenuOf(WidgetTester tester, String row) async {
    await tester.tap(
      find.descendant(
        of: find.byKey(Key('sidebar project $row')),
        matching: find.byTooltip('More actions'),
      ),
    );
    await tester.pumpAndSettle();
  }

  testWidgets(
    'Remove project forgets a remembered project in the sidebar and the picker, and deletes no folder',
    (tester) async {
      final project = Directory('${folders.path}/empty-app')..createSync();
      host.threadList = [];
      final state = stateWith(remembered: [project.path]);
      await state.loadStart();
      state.chooseStartRoot(project.path);
      await show(tester, state);

      await openMenuOf(tester, project.path);
      await tester.tap(find.text('Remove project'));
      await tester.pumpAndSettle();

      expectNone(find.byKey(Key('sidebar project ${project.path}')));
      expect(state.projects.roots.value, [acmeRoot]);
      expect(state.startRoot.value, isNull);
      expect(project.existsSync(), isTrue);
      await chooseNewThread(tester, 'New thread');
      await tester.pumpAndSettle();
      expectNone(find.byKey(Key('project ${project.path}')));
    },
  );

  testWidgets(
    'Remove project keeps the row of a project that still has threads, and leaves its threads in place',
    (tester) async {
      final state = stateWith(remembered: ['/work/two']);
      await state.loadStart();
      await show(tester, state);

      await openMenuOf(tester, '/work/two');
      await tester.tap(find.text('Remove project'));
      await tester.pumpAndSettle();

      expect(state.projects.roots.value, [acmeRoot]);
      expectOne(find.byKey(const Key('sidebar project /work/two')));
      expectOne(find.text('Add tests'));
    },
  );

  testWidgets(
    'Remove project is offered only for a remembered project, not LIQUID_PROJECT, a project known from threads alone or No project',
    (tester) async {
      host.threadList = [
        ...host.threadList,
        threadOf('loose', title: 'Loose'),
        threadOf('scratch', title: 'Scratch'),
      ];
      host.threadRoots['loose'] = '/work/loose';
      host.threadRoots['scratch'] = '${folders.path}/2026-11-30 0905';
      final state = stateWith(remembered: ['/work/two']);
      await state.loadStart();
      await show(tester, state);

      for (final row in [acmeRoot, '/work/loose', 'no project']) {
        await openMenuOf(tester, row);
        expectNone(find.text('Remove project'));
        await tester.sendKeyEvent(LogicalKeyboardKey.escape);
        await tester.pumpAndSettle();
      }
      await openMenuOf(tester, '/work/two');
      expectOne(find.text('Remove project'));
    },
  );

  testWidgets(
    'the project row of another agent host names that host, and This Mac’s row for the same folder does not',
    (tester) async {
      host.threadList = [threadOf('local', title: 'Local session')];
      host.threadRoots = {'local': acmeRoot};
      final studio = FakeAgentHost()
        ..hostName = 'Studio mini'
        ..threadList = [threadOf('studio', title: 'Studio session')]
        ..threadRoots = {'studio': acmeRoot};
      final state = stateWith();
      await state.addHost(studioAddress, studio);
      await show(tester, state);

      expectOne(
        find.descendant(
          of: find.byKey(Key('sidebar project $studioAddress $acmeRoot')),
          matching: find.byTooltip('Studio mini'),
        ),
      );
      expectNone(
        find.descendant(
          of: find.byKey(Key('sidebar project $acmeRoot')),
          matching: find.byType(MachineIcon),
        ),
      );
    },
  );

  testWidgets(
    'New thread on a project row of another agent host starts on that host',
    (tester) async {
      final studio = FakeAgentHost()
        ..hostName = 'Studio mini'
        ..threadList = [threadOf('studio', title: 'Studio session')]
        ..threadRoots = {'studio': '/work/studio-app'};
      final state = stateWith();
      await state.addHost(studioAddress, studio);
      await show(tester, state);

      await openMenuOf(tester, '$studioAddress /work/studio-app');
      await tester.tap(
        find.descendant(
          of: find.byType(Menu),
          matching: find.text('New thread'),
        ),
      );
      await tester.pumpAndSettle();
      await state.send('Ship it');

      expect(state.startRoot.value, '/work/studio-app');
      expect(
        studio.calls.where((call) => call.startsWith('start Ship it')),
        hasLength(1),
      );
      expect(host.calls.where((call) => call.startsWith('start')), isEmpty);
    },
  );

  testWidgets(
    'the same folder path on two agent hosts is a project row on each',
    (tester) async {
      host.threadList = [threadOf('local', title: 'Local session')];
      host.threadRoots = {'local': acmeRoot};
      final studio = FakeAgentHost()
        ..threadList = [threadOf('studio', title: 'Studio session')]
        ..threadRoots = {'studio': acmeRoot};
      final state = stateWith();
      await state.addHost(studioAddress, studio);
      await show(tester, state);

      expectOne(find.byKey(Key('sidebar project $acmeRoot')));
      expectOne(find.byKey(Key('sidebar project $studioAddress $acmeRoot')));
      expectOne(find.text('Local session'));
      expectOne(find.text('Studio session'));
    },
  );

  testWidgets(
    'a No project thread of another agent host is listed under No project, not as a project',
    (tester) async {
      const scratch = '/home/ana/Documents/Liquid/Threads/2026-11-30 0905';
      final studio = FakeAgentHost()
        ..threadList = [threadOf('scratch', title: 'Studio scratch')]
        ..threadRoots = {'scratch': scratch};
      final state = stateWith();
      await state.addHost(studioAddress, studio);
      await show(tester, state);

      final none = tester.getTopLeft(
        find.byKey(const Key('sidebar project no project')),
      );
      final session = tester.getTopLeft(find.text('Studio scratch'));
      expect(none.dy < session.dy, isTrue);
      expectNone(find.byKey(Key('sidebar project $studioAddress $scratch')));
    },
  );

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
    'the ··· of a sidebar row opens below it, and esc returns focus to it',
    (tester) async {
      final state = stateWith(remembered: ['/work/two']);
      await state.loadStart();
      await show(tester, state);
      final more = find.descendant(
        of: find.byKey(const Key('sidebar project /work/two')),
        matching: find.byTooltip('More actions'),
      );
      await tester.tap(more);
      await tester.pumpAndSettle();
      final menu = find.byType(Menu);
      expect(menu, findsOneWidget);
      expect(
        tester.getTopLeft(menu).dy,
        greaterThanOrEqualTo(tester.getBottomLeft(more).dy),
      );
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(menu, findsNothing);
      final focus = FocusManager.instance.primaryFocus?.context;
      expect(
        find.descendant(of: more, matching: find.byType(Focus)).evaluate(),
        contains(focus),
      );
    },
  );

  testWidgets('New thread with Liquid AI starts the thread on the built-in agent', (
    tester,
  ) async {
    final state = stateWith(remembered: ['/work/two']);
    await show(tester, state);

    await chooseNewThread(tester, 'New thread with Liquid AI');
    await tester.tap(find.byKey(Key('project $acmeRoot')));
    await tester.pumpAndSettle();
    expect(state.nextBuiltIn.value, isTrue);
    await state.send('Plan the trip');

    expect(host.calls.last, endsWith(' built-in'));
  });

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
