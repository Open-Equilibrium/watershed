import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/launch.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/settings_file.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_workspace.dart';

Future<(CoreWorkspace, WorkspaceState, String)> startedPage() async {
  final core = CoreWorkspace();
  final state = WorkspaceState(core.bridge);
  addTearDown(state.dispose);
  state.open.value = await state.start();
  return (core, state, state.open.value!.page);
}

void main() {
  test(
    'only a fresh Workspace opens its first Page with no saved tabs requested',
    () async {
      final state = WorkspaceState(CoreWorkspace().bridge);
      addTearDown(state.dispose);
      expect((await state.start(show: false))?.fresh, isTrue);
    },
  );

  test('starting waits until the agent grants pending in the Workspace have loaded', () async {
    final core = CoreWorkspace();
    expect(
      () => core.agent('help', {}, thread: 'thread-scribe'),
      throwsStateError,
    );
    core.deferReads(.agentGrants);
    final state = WorkspaceState(core.bridge);
    var started = false;
    unawaited(state.start(show: false).then((_) => started = true));
    await pumpEventQueue();
    expect(started, isFalse);

    core.resumeReads();
    await pumpEventQueue();
    expect(started, isTrue);
    expect(state.agentWork.grants.value.single.thread, 'thread-scribe');
    await state.dispose();
  });

  test('a failed read survives unrelated reads until retried', () async {
    final (core, state, page) = await startedPage();
    final pages = query(.pages, area: state.areas.value.single.id);

    core.refuseQueries = 'disk I/O error';
    await state.rename(page, 'A');
    await pumpEventQueue();
    expect(
      state.problem.value,
      'Liquid could not read the Workspace, so what shows may be out of date: '
      'disk I/O error',
    );
    core.refuseQueries = null;
    await state.read(query(.tables));
    expect(state.problem.value, isNotNull);
    await state.renameWorkspace('Another name');
    expect(state.problem.value, isNotNull);
    state.retryRead!();
    await pumpEventQueue();
    expect(state.problem.value, isNull);

    state.readFailedFor(pages, 'disk I/O error');
    final sent = <(NoticeLevel, String)>[];
    state.notify = (level, text, {undo, open, openLabel, until}) =>
        sent.add((level, text));
    core.refuse = 'the replica is read-only';
    await expectLater(state.rename(page, 'B'), throwsA(isA<String>()));
    expect(sent.single, (
      NoticeLevel.error,
      'Liquid did not save this change: the replica is read-only',
    ));
    expect(
      state.problem.value,
      'Liquid could not read the Workspace, so what shows may be out of date: '
      'disk I/O error',
    );
    await state.read(pages);
    expect(state.problem.value, isNull);

    core
      ..refuse = null
      ..unsaved = 'the disk is full';
    await state.renameWorkspace('Home');
    await pumpEventQueue();
    expect(sent.last, (
      NoticeLevel.error,
      'Liquid did not save this change: the disk is full',
    ));

    state.trackPage(page, Future.value());
    await pumpEventQueue();
    expect(state.pageWork(page), isNull);

    const told = ['One', 'Two'];
    state.ran(const [
      BridgeRan(automation: 'b', name: 'Pay', notices: told),
      BridgeRan(automation: '', name: '', notices: [], failure: 'disk full'),
    ]);
    expect(state.problem.value, contains('disk full'));
    expect(sent.last, (NoticeLevel.info, 'Two'));

    await state.readPages(state.areas.value.single.id);
    sent.clear();
    core.refuseKinds = {.duplicatePage};
    await state.duplicatePage(page);
    expect(sent.single.$2, 'Liquid did not duplicate this Page: refused');
  });

  test('a new Page opens at once by its id, and a late create never moves the open Page', () async {
    final (core, state, first) = await startedPage();
    final area = state.open.value!.area;
    core
      ..gatedKinds = {.createPage}
      ..gate = Completer<void>();
    state.newPage(area);
    final opened = state.open.value!.page;
    final made = state.rename(opened, 'L');
    expect(opened, isNot(first));
    state.open.value = OpenPage(area, first);
    core.gate!.complete();
    await made;
    expect(state.open.value!.page, first);
    expect(core.applied.last.kind, BridgeMutationKind.createPage);
    expect(core.applied.last.id, opened);
  });

  test(
    'a liq link that cannot be made is a status notice of its own',
    () async {
      final core = CoreWorkspace();
      core.answers['liq_notice'] =
          'Liquid could not link liq: the folder is a file';
      final (state, problem) = await startWorkspace(
        core.bridge,
        show: false,
        layout: null,
      );
      final sent = <(NoticeLevel, String)>[];
      state.notify = (level, text, {undo, open, openLabel, until}) =>
          sent.add((level, text));
      expect(problem, isNull);
      expect(sent, [
        (NoticeLevel.error, 'Liquid could not link liq: the folder is a file'),
      ]);
    },
  );

  test('folded sections are kept on this device', () async {
    final dir = await Directory.systemTemp.createTemp('liquid-sidebar');
    addTearDown(() => dir.delete(recursive: true));
    final file = SettingsFile(File('${dir.path}/sidebar.json'));
    final state = WorkspaceState(CoreWorkspace().bridge, layout: file)
      ..toggleFold('tables')
      ..unfolded['area'] = {'parent'}
      ..saveLayout();
    await state.drain();
    await state.dispose();
    final reopened = WorkspaceState(CoreWorkspace().bridge, layout: file);
    await reopened.start(show: false);
    expect(reopened.folded.value, {'tables'});
    expect(reopened.unfolded['area'], {'parent'});
    await reopened.dispose();
  });
}
