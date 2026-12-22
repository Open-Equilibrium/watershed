import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/launch.dart';
import 'package:liquid/src/rust/api/templates.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_workspace.dart';

Future<(FakeWorkspace, WorkspaceState, String)> startedPage() async {
  final fake = FakeWorkspace();
  final state = WorkspaceState(fake);
  addTearDown(state.dispose);
  state.open.value = await state.start();
  return (fake, state, state.open.value!.page);
}

void main() {
  test('starting waits until the agent grants pending in the Workspace have loaded', () async {
    final fake = FakeWorkspace()
      ..agentGrants = [
        const BridgeAgentGrant(
          host: 'desk',
          thread: 'thread-scribe',
          profile: 'agent-scribe',
          state: BridgeGrantState.requested,
        ),
      ]
      ..agentWorkGate = Completer<void>();
    final state = WorkspaceState(fake);
    var started = false;
    unawaited(state.start(show: false).then((_) => started = true));
    await pumpEventQueue();
    expect(started, isFalse);

    fake.agentWorkGate!.complete();
    await pumpEventQueue();
    expect(started, isTrue);
    expect(state.agentWork.grants.value.single.thread, 'thread-scribe');
    await state.dispose();
  });

  test('a failed page write leaves no page work and drains without an '
      'uncaught error', () async {
    final (_, state, page) = await startedPage();
    final failing = Completer<void>();
    state.trackPage(page, failing.future);
    final handled = failing.future.then<void>((_) {}, onError: (Object _) {});
    failing.completeError(StateError('the write failed'));
    await handled;
    await pumpEventQueue();
    expect(state.pageWork(page), isNull);
    await state.drain();
  });

  test('a failed read shows until a read succeeds, a refused change until a change does', () async {
    final (fake, state, page) = await startedPage();
    final pages = query(
      BridgeQueryKind.pages,
      area: state.areas.value.single.id,
    );

    fake.refuseQueries = 'disk I/O error';
    await state.rename(page, 'A');
    await pumpEventQueue();
    expect(
      state.problem.value,
      'Liquid could not read the Workspace, so what shows may be out of date: '
      'disk I/O error',
    );
    fake.refuseQueries = null;
    await state.read(pages);
    expect(state.problem.value, isNull);

    state.readFailed('disk I/O error');
    final sent = <(NoticeLevel, String)>[];
    state.notify = (level, text, {undo, open}) => sent.add((level, text));
    fake.refuse = 'the replica is read-only';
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
  });

  test('a new Page opens at once by its id, and a late create never moves the open Page', () async {
    final (fake, state, first) = await startedPage();
    final area = state.open.value!.area;
    fake
      ..gatedKinds = {BridgeMutationKind.createPage}
      ..gate = Completer<void>();
    state.newPage(area);
    final opened = state.open.value!.page;
    final made = state.rename(opened, 'L');
    expect(opened, isNot(first));
    state.open.value = OpenPage(area, first);
    fake.gate!.complete();
    await made;
    expect(state.open.value!.page, first);
    expect(fake.applied.last.kind, BridgeMutationKind.createPage);
    expect(fake.applied.last.id, opened);
  });

  test(
    'a refused duplicate or template Page reports only its own error',
    () async {
      final (fake, state, page) = await startedPage();
      await state.readPages(state.areas.value.single.id);
      final sent = <(NoticeLevel, String)>[];
      state.notify = (level, text, {undo, open}) => sent.add((level, text));
      fake.refuseKinds = {
        BridgeMutationKind.duplicatePage,
        BridgeMutationKind.createPageFrom,
      };
      await state.duplicatePage(page);
      final area = state.areas.value.single.id;
      await state.templates.make(
        area,
        BridgeTemplateEntry(
          id: page,
          title: '',
          icon: '',
          area: area,
          removed: false,
        ),
      );
      expect(sent, [
        (NoticeLevel.error, 'Liquid did not duplicate this Page: refused'),
        (
          NoticeLevel.error,
          'Liquid did not make a Page from this template: refused',
        ),
      ]);
    },
  );

  test(
    'a liq link that cannot be made is a status notice of its own',
    () async {
      final workspace = FakeWorkspace()
        ..linkReason = 'Liquid could not link liq: the folder is a file';
      final (state, problem) = await startWorkspace(
        workspace,
        show: false,
        layout: null,
      );
      final sent = <(NoticeLevel, String)>[];
      state.notify = (level, text, {undo, open}) => sent.add((level, text));
      expect(problem, isNull);
      expect(sent, [
        (NoticeLevel.error, 'Liquid could not link liq: the folder is a file'),
      ]);
    },
  );
}
