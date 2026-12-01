import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/settings_file.dart';
import 'package:liquid/src/workspace/workspace_state.dart';
import 'package:liquid/src/workspace/workspaces.dart';

import 'fake_workspace.dart';

void main() {
  late Directory dir;
  late Map<String, FakeWorkspace> opened;
  final loaded = <Workspaces>[];

  setUp(() async {
    dir = await Directory.systemTemp.createTemp('liquid-workspaces');
    opened = {};
  });
  tearDown(() async {
    for (final workspaces in loaded) {
      await workspaces.saved;
    }
    loaded.clear();
    await dir.delete(recursive: true);
  });

  SettingsFile file() => SettingsFile(File('${dir.path}/workspaces.json'));

  Future<WorkspaceOpened> open(String path) async {
    final fake = opened.putIfAbsent(path.split('/').last, FakeWorkspace.new);
    fake.isDisposed = false;
    final state = WorkspaceState(fake);
    await state.start();
    return (state: state, problem: null, missing: null);
  }

  Future<Workspaces> load() async {
    final workspaces = await Workspaces.load(dir.path, open, file: file());
    loaded.add(workspaces);
    return workspaces;
  }

  test('a new Workspace is named, opened, and the old one closed', () async {
    final workspaces = await load();
    final first = opened['Workspace']!;
    await workspaces.create();
    expect(first.isDisposed, isTrue);
    expect(workspaces.entries, hasLength(2));
    expect(workspaces.at, 1);
    final made = workspaces.entries[1];
    expect(made.dir, matches(RegExp(r'^Workspace-[0-9a-f]{32}$')));
    expect(opened[made.dir]!.name, newWorkspaceName);
    await pumpEventQueue();
    expect(workspaces.entries[1].name, newWorkspaceName);
  });

  test('switching opens the other, and a restart opens the last one', () async {
    var workspaces = await load();
    await workspaces.create();
    await workspaces.current!.setWorkspaceIcon('🏡');
    await pumpEventQueue();
    await workspaces.switchTo(0);
    expect(workspaces.current?.workspace, opened['Workspace']);
    expect(opened[workspaces.entries[1].dir]!.isDisposed, isTrue);
    expect(workspaces.entries[1].icon, '🏡');
    await workspaces.switchTo(1);
    await workspaces.saved;
    workspaces = await load();
    expect(workspaces.at, 1);
    expect(workspaces.entries.map((entry) => (entry.name, entry.icon)), [
      ('', ''),
      (newWorkspaceName, '🏡'),
    ]);
  });

  test('a listed folder that is no Workspace folder is ignored', () async {
    await file().save({
      'open': '../elsewhere',
      'list': [
        {'dir': '../elsewhere', 'name': 'x', 'icon': ''},
      ],
    });
    final workspaces = await load();
    expect(workspaces.entries.map((entry) => entry.dir), ['Workspace']);
  });

  test('a write that fails while its Workspace closes does not stop the '
      'switch', () async {
    final workspaces = await load();
    await workspaces.create();
    final failing = Completer<void>();
    workspaces.current!.track(failing.future);
    final switching = workspaces.switchTo(0);
    await pumpEventQueue();
    failing.completeError(StateError('the write failed'));
    await switching;
    expect(workspaces.at, 0);
    expect(workspaces.switching, isFalse);
  });
  test('a Workspace whose file is missing is reported and nothing opens in '
      'its place', () async {
    final workspaces = await Workspaces.load(
      dir.path,
      (path) async => (state: null, problem: null, missing: '$path/replica.db'),
      file: file(),
    );
    loaded.add(workspaces);
    expect(workspaces.current, isNull);
    expect(workspaces.missing, '${dir.path}/Workspace/replica.db');
  });

  test('starting a new Workspace leaves the missing one listed', () async {
    final workspaces = await Workspaces.load(dir.path, (path) async {
      if (path.endsWith('/Workspace')) {
        return (state: null, problem: null, missing: '$path/replica.db');
      }
      return open(path);
    }, file: file());
    loaded.add(workspaces);
    await workspaces.create();
    expect(workspaces.missing, isNull);
    expect(workspaces.current, isNotNull);
    expect(workspaces.entries.first.dir, 'Workspace');
  });

  test('choosing no file keeps the Workspace missing', () async {
    final original = SourcePlatform.pick;
    addTearDown(() => SourcePlatform.pick = original);
    SourcePlatform.pick = ({bool multiple = false}) async => const [];
    final workspaces = await Workspaces.load(
      dir.path,
      (path) async => (state: null, problem: null, missing: '$path/replica.db'),
    );
    await workspaces.chooseMissingFile();
    expect(workspaces.missing, '${dir.path}/Workspace/replica.db');
  });
}
