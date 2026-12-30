import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/session_card_settings.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/details.dart';
import 'package:liquid/src/rust/api/files.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/system_open.dart';

import 'card_harness.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

void main() {
  testWidgets('Open in editor opens a thread on another host over SSH in this '
      'computer\'s editor, or says it has no route', (tester) async {
    await tester.binding.setSurfaceSize(const Size(800, 1400));
    final opened = <String>[];
    runOpener = (program, arguments) async {
      opened.add(arguments.single);
      return ProcessResult(0, 0, '', '');
    };
    addTearDown(() => runOpener = Process.run);
    final session = FakeSession()
      ..fileShellValue = const BridgeFileShell(
        folder: '/srv/acme',
        reveal: 'finder',
        remoteTargets: [
          BridgeRemoteOpenTarget(kind: 'mdns', host: 'box.local'),
        ],
      );
    final computer = FakeAgentHost()
      ..hostEditors = ['file-manager', 'zed', 'idea', 'trae'];
    final state = await pumpCard(
      tester,
      session: session,
      address: 'box',
      computer: computer,
      height: 1200,
    );

    await tester.tap(find.text('Open in Zed'));
    await tester.pumpAndSettle();
    expect(
      state.notice.value?.text,
      'Opened in Zed. Opens over SSH. Needs your key on this machine',
    );
    await tester.tap(find.byKey(const Key('choose-editor')));
    await tester.pumpAndSettle();
    expect(
      find.descendant(of: find.byType(Menu), matching: find.text('Trae')),
      findsNothing,
    );
    await tester.tap(
      find.descendant(
        of: find.byType(Menu),
        matching: find.text('IntelliJ IDEA'),
      ),
    );
    await tester.pumpAndSettle();
    expect(state.notice.value?.text, 'Opened in IntelliJ IDEA');
    expectOne(find.text('Open in IntelliJ IDEA'));
    expect(opened, [
      'zed://ssh/box.local/srv/acme',
      'jetbrains://gateway/ssh/environment?h=box.local&launchIde=true&'
          'ideHint=IU&projectHint=%2Fsrv%2Facme',
    ]);
    expect(session.calls.where((call) => call.startsWith('open in')), isEmpty);

    await pumpCard(
      tester,
      session: FakeSession(),
      address: 'box',
      computer: computer,
      height: 1200,
    );
    await tester.tap(find.text('No SSH route to this machine'));
    await tester.pumpAndSettle();
    expect(opened, hasLength(2));
  });

  testWidgets('Machine load is off until chosen, then shows the host\'s CPU, '
      'memory and disk', (tester) async {
    await tester.binding.setSurfaceSize(const Size(800, 1400));
    const api = BridgeRepository(
      name: 'api',
      repositoryPath: '/p/api',
      cwd: '/p/api',
      isRepository: true,
      changedFiles: 2,
      insertions: 5,
      deletions: 1,
    );
    final session = FakeSession()..repositoryList = const [api];
    await pumpCard(tester, session: session, height: 1200);
    expectOne(find.text('+5'));
    expect(find.text('CPU'), findsNothing);

    await pumpCard(
      tester,
      session: FakeSession(),
      settings: SessionCardSettings(shown: {.machineLoad}),
      height: 1200,
    );
    expect(find.text('CPU'), findsOneWidget);
    expect(find.text('25%'), findsOneWidget);
    expect(find.text('12.0 GB / 16.0 GB'), findsOneWidget);
    expect(find.text('100 GB free'), findsOneWidget);
  });

  testWidgets('a block dragged onto another takes its place, and the order is '
      'kept', (tester) async {
    await tester.binding.setSurfaceSize(const Size(800, 1400));
    final controller = SessionCardSettingsController(
      SessionCardSettings(shown: {.machineLoad}),
    );
    await pumpCard(
      tester,
      session: FakeSession(),
      controller: controller,
      height: 1200,
    );
    final handle = find.byKey(const Key('block-handle-machineLoad'));
    await tester.drag(
      handle,
      tester.getCenter(find.text('Open in Cursor')) - tester.getCenter(handle),
    );
    await tester.pumpAndSettle();
    final order = controller.value.order;
    expect(order.indexOf('machineLoad'), lessThan(order.indexOf('openIn')));
  });

  testWidgets('a click on the pull request opens it in the right panel', (
    tester,
  ) async {
    var opened = 0;
    final git = FakeGit(
      status: gitStatusOf(
        pullRequest: const BranchPullRequest(
          number: 7,
          title: 'Add a feature',
          url: 'https://github.com/o/r/pull/7',
          state: 'open',
          draft: false,
          base: 'main',
        ),
      ),
    );
    await pumpCard(
      tester,
      session: FakeSession()..gitBackend = git,
      onPullRequest: () => opened++,
    );
    await tap(tester, find.text('#7: Add a feature'));
    expect(opened, 1);
  });

  testWidgets('the card shows Git initializing outside a repository', (
    tester,
  ) async {
    final git = FakeGit(status: gitStatusOf(repository: false))
      ..gates['init'] = Completer<void>();
    final session = FakeSession()..gitBackend = git;
    final state = await pumpCard(tester, session: session);
    unawaited(state.thread.git.value.initialize());
    await tester.pump();
    expectOne(find.text('Initializing…'));
  });

  testWidgets('a focused block handle moves its block with the arrow keys', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(800, 1400));
    final controller = SessionCardSettingsController();
    await pumpCard(
      tester,
      session: dirtySession(),
      controller: controller,
      height: 1200,
    );
    final before = resolveCardOrder(controller.value.order).indexOf('figures');

    await tester.tap(find.byKey(const Key('block-handle-figures')));
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(.arrowUp);
    await tester.pumpAndSettle();
    expect(
      resolveCardOrder(controller.value.order).indexOf('figures'),
      before - 1,
    );
  });
}
