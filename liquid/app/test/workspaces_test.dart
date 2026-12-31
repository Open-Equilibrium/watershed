import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/replica.dart';
import 'package:liquid/src/settings_file.dart';
import 'package:liquid/src/workspace/workspace_state.dart';
import 'package:liquid/src/workspace/workspaces.dart';

import 'core_kit.dart';
import 'core_workspace.dart';
import 'fill_kit.dart';

void main() {
  late Directory dir;
  late Map<String, CoreWorkspace> opened;
  final loaded = <Workspaces>[];
  Map<String, Object?>? model;
  final told = <String>[];

  setUp(() async {
    dir = await .systemTemp.createTemp('liquid-workspaces');
    opened = {};
    model = null;
    told.clear();
  });
  tearDown(() async {
    for (final workspaces in loaded) {
      await workspaces.saved;
    }
    loaded.clear();
    await dir.delete(recursive: true);
  });

  SettingsFile file() =>
      SettingsFile(File('${dir.path}/workspaces.json'), told.add);

  Future<WorkspaceOpened> open(String path) async {
    final core = opened.putIfAbsent(path.split('/').last, CoreWorkspace.new)
      ..model = model;
    if (core.bridge.isDisposed) core.reopen();
    final state = WorkspaceState(core.bridge);
    state.open.value = await state.start();
    await pumpEventQueue();
    return (state: state, problem: null, unopened: null);
  }

  Future<Workspaces> load() async {
    final workspaces = await Workspaces.load(dir.path, open, file: file());
    loaded.add(workspaces);
    return workspaces;
  }

  test('every Workspace stays when their list cannot be read', () async {
    var workspaces = await load();
    await workspaces.create();
    await workspaces.current!.setWorkspaceIcon('🏡');
    await pumpEventQueue();
    await workspaces.saved;
    final made = workspaces.entries.last.dir;
    for (final name in ['Workspace', made, 'browser-artifacts']) {
      await Directory('${dir.path}/$name').create();
    }
    await workspaces.switchTo(0);
    await workspaces.saved;
    await workspaces.current!.dispose();
    workspaces.current!.workspace.dispose();
    final list = File('${dir.path}/workspaces.json');
    await list.writeAsString('{"open":');

    workspaces = await load();
    expect(workspaces.entries.map((entry) => entry.dir), ['Workspace', made]);
    expect(told.single, startsWith('Could not read workspaces.json: '));
    await workspaces.switchTo(1);
    await workspaces.saved;
    expect(workspaces.entries.last.icon, '🏡');
    expect(await File('${list.path}.unread').readAsString(), '{"open":');
  });

  test('a list of Workspaces that is not saved is told', () async {
    final workspaces = await load();
    await workspaces.saved;
    await File('${dir.path}/workspaces.json').delete();
    await Directory('${dir.path}/workspaces.json').create();
    await workspaces.create();
    await workspaces.saved;
    expect(told, [startsWith('Could not save the list of Workspaces: ')]);
  });

  test('switching opens the other, and a restart opens the last one', () async {
    var workspaces = await load();
    await Future.wait([workspaces.create(), workspaces.create()]);
    expect(workspaces.entries, hasLength(2));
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
    model = modelAt(.ready);
    final workspaces = await load();
    await workspaces.create();
    await workspaces.switchTo(0);
    final core = opened['Workspace']!;
    final kit = CoreKit()
      ..core = core
      ..page = workspaces.current!.open.value!.page;
    await kit.add([
      TablePart([for (var at = 0; at < 2; at++) namedRow(at)]),
    ]);
    final automation = kit.automate(sorting(kit));
    final piece = core.holds['work_on_next'] = Completer();
    kit.fillEmpty(automation);
    await pumpEventQueue();
    expect(kit.called('work_on_next'), greaterThan(0));
    final before = core.bridge;
    final left = workspaces.switchTo(1);
    final back = workspaces.switchTo(0);
    await pumpEventQueue();
    expect(kit.called('close_model'), 1);
    expect(before.isDisposed, isFalse, reason: 'it waits for the piece');
    model = modelAt(.missing);
    core.holds.clear();
    piece.complete();
    await left;
    await back;
    expect(before.isDisposed, isTrue);
    expect(workspaces.current?.workspace, core.bridge);
    expect(kit.asks, hasLength(2), reason: 'nothing was filled in');
  });

  test('a change refused on leaving keeps the Workspace open', () async {
    final workspaces = await load();
    await workspaces.create();
    final state = workspaces.current!;
    final core = opened[workspaces.entries.last.dir]!;
    (String, void Function())? offer;
    state.notify = (_, text, {undo, open, openLabel, until}) =>
        offer = (openLabel!, open!);
    core.refuseNext = 1;
    final left = workspaces.switchTo(0);
    state.renameWorkspace('Garden').ignore();
    await left;
    expect(workspaces.current, state);
    expect(offer!.$1, leaveUnsavedLabel);
    offer!.$2();
    await workspaces.switchTo(0);
    expect(workspaces.at, 0);
  });

  test('choosing no file keeps the Workspace missing', () async {
    final pick = SourcePlatform.pick;
    addTearDown(() => SourcePlatform.pick = pick);
    SourcePlatform.pick = ({bool multiple = false}) async => const [];
    const missing = BridgeUnopened(
      why: .missing,
      text: 'replica.db',
      untouched: false,
    );
    final workspaces = await Workspaces.load(
      dir.path,
      (_) async => (state: null, problem: null, unopened: missing),
    );
    await workspaces.chooseMissingFile();
    expect(workspaces.unopened, missing);
  });
}
