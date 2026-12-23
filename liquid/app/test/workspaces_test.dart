import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/settings_file.dart';
import 'package:liquid/src/workspace/workspace_state.dart';
import 'package:liquid/src/workspace/workspaces.dart';

import 'core_workspace.dart';
import 'fake_workspace.dart';
import 'fill_kit.dart';

void main() {
  late Directory dir;
  late Map<String, CoreWorkspace> opened;
  final loaded = <Workspaces>[];

  setUp(() async {
    dir = await .systemTemp.createTemp('liquid-workspaces');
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
    final core = opened.putIfAbsent(path.split('/').last, CoreWorkspace.new);
    if (core.bridge.isDisposed) core.reopen();
    final state = WorkspaceState(core.bridge);
    state.open.value = await state.start();
    return (state: state, problem: null, missing: null);
  }

  Future<Workspaces> load() async {
    final workspaces = await Workspaces.load(dir.path, open, file: file());
    loaded.add(workspaces);
    return workspaces;
  }

  test('switching opens the other, and a restart opens the last one', () async {
    var workspaces = await load();
    await workspaces.create();
    await workspaces.current!.setWorkspaceIcon('🏡');
    await pumpEventQueue();
    await workspaces.switchTo(0);
    expect(workspaces.current?.workspace, opened['Workspace']!.bridge);
    expect(opened[workspaces.entries[1].dir]!.bridge.isDisposed, isTrue);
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

  test('leaving a Workspace ends the piece the model works on first', () async {
    final fakes = <String, FakeWorkspace>{};
    final workspaces = await Workspaces.load(dir.path, (path) async {
      final fake = fakes.putIfAbsent(path.split('/').last, FakeWorkspace.new);
      fake
        ..isDisposed = false
        ..closing = false;
      final state = WorkspaceState(fake);
      state.open.value = await state.start();
      return (state: state, problem: null, missing: null);
    }, file: file());
    loaded.add(workspaces);
    await workspaces.create();
    await workspaces.switchTo(0);
    final fake = fakes['Workspace']!;
    fake.modelGate = Completer();
    fake
      ..setModel(localModelAt(.ready))
      ..setAsks([asked('1', confirmed: true), asked('2', confirmed: true)]);
    await pumpEventQueue();
    expect(fake.working, 1);
    final left = workspaces.switchTo(1);
    final back = workspaces.switchTo(0);
    await pumpEventQueue();
    expect(fake.modelCalls, ['close']);
    expect(fake.isDisposed, isFalse, reason: 'it waits for the piece');
    fake
      ..model = localModelAt(.missing)
      ..modelGate!.complete();
    await left;
    await back;
    expect(fake.disposedWhileWorking, isFalse);
    expect(workspaces.current?.workspace, fake);
    expect(fake.askList, hasLength(2), reason: 'nothing was filled in');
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
