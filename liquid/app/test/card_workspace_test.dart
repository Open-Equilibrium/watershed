import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'dart:io';

import 'package:liquid/src/agent/session_card_settings.dart';
import 'package:liquid/src/agent/session_menus.dart' show runOpener;
import 'package:liquid/src/rust/api/files.dart';
import 'package:liquid/src/menu.dart';

import 'card_harness.dart';
import 'fake_backend.dart';

void main() {
  testWidgets('Open in editor opens the thread folder in the first installed '
      'editor, and a chosen one is kept', (tester) async {
    await tester.binding.setSurfaceSize(const Size(800, 1400));
    final session = FakeSession();
    final controller = SessionCardSettingsController();
    await pumpCard(
      tester,
      session: session,
      controller: controller,
      height: 1200,
    );

    await tester.tap(find.text('Open in Cursor'));
    await tester.pumpAndSettle();
    expect(session.calls, contains('open in editor cursor'));

    await tester.tap(find.byKey(const Key('choose-editor')));
    await tester.pumpAndSettle();
    await tester.tap(
      find.descendant(of: find.byType(Menu), matching: find.text('VS Code')),
    );
    await tester.pumpAndSettle();
    expect(session.calls, contains('open in editor vscode'));
    expect(controller.value.editor, 'vscode');
    expect(find.text('Open in VS Code'), findsOneWidget);
  });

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
    await pumpCard(tester, session: FakeSession(), height: 1200);
    expect(find.text('CPU'), findsNothing);

    await pumpCard(
      tester,
      session: FakeSession(),
      settings: SessionCardSettings(shown: {CardItem.machineLoad}),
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
    final controller = SessionCardSettingsController();
    await pumpCard(
      tester,
      session: dirtySession(),
      controller: controller,
      height: 1200,
    );
    expect(
      tester.getTopLeft(find.text('Statistics')).dy,
      greaterThan(tester.getTopLeft(find.text('Changes')).dy),
    );

    final handle = find.byKey(const Key('block-handle-figures'));
    await tester.drag(
      handle,
      tester.getCenter(find.text('Changes')) - tester.getCenter(handle),
    );
    await tester.pumpAndSettle();
    expect(
      tester.getTopLeft(find.text('Statistics')).dy,
      lessThan(tester.getTopLeft(find.text('Changes')).dy),
    );
    expect(
      controller.value.order.indexOf('figures'),
      lessThan(controller.value.order.indexOf('changes')),
    );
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
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowUp);
    await tester.pumpAndSettle();
    expect(
      resolveCardOrder(controller.value.order).indexOf('figures'),
      before - 1,
    );
  });
}
