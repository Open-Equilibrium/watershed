import 'package:flutter/material.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/host_settings.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/settings/host_settings_pane.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

Future<FakeAgentHost> showThreads(
  WidgetTester tester,
  List<BridgeThreadSummary> threads, {
  BridgeHostSettingsPatch? settings,
}) async {
  final host = FakeAgentHost()..threadList = threads;
  if (settings case final patch?) {
    host.hostSettingsValue = applyHostSettingsPatch(
      host.hostSettingsValue,
      patch,
    );
  }
  final state = SessionState(host);
  await state.loadStart();
  await pumpApp(tester, AgentShell(state: state), size: const Size(1200, 800));
  await tester.pump();
  return host;
}

Future<void> openMenu(WidgetTester tester, String title) async {
  await tester.tap(find.text(title), buttons: kSecondaryButton);
  await tester.pumpAndSettle();
}

double rowTop(WidgetTester tester, String id) =>
    tester.getTopLeft(find.byKey(Key('session-$id'))).dy;

Future<void> chord(
  WidgetTester tester,
  LogicalKeyboardKey key, {
  bool shift = false,
}) async {
  await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
  if (shift) await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
  await tester.sendKeyEvent(key);
  if (shift) await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
  await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('Pin thread in a thread’s menu moves the thread to the top of '
      'the list', (tester) async {
    final host = await showThreads(tester, [
      threadOf('one', title: 'Fix login', updatedMs: 2),
      threadOf('two', title: 'Add tests', updatedMs: 1),
    ]);
    expect(rowTop(tester, 'two'), greaterThan(rowTop(tester, 'one')));

    await openMenu(tester, 'Add tests');
    await tap(tester, find.text('Pin thread'));

    expect(host.calls, ['pin two']);
    expect(rowTop(tester, 'two'), lessThan(rowTop(tester, 'one')));
  });

  testWidgets('⌘⇧P pins the open thread and ⌘⇧S settles it', (tester) async {
    final host = FakeAgentHost()
      ..threadList = [threadOf('thread-1', title: 'Fix login')];
    final state = SessionState(host);
    await state.loadStart();
    await pumpApp(
      tester,
      AgentShell(state: state),
      size: const Size(1200, 800),
    );
    await state.open('thread-1', root: acmeRoot);
    await tester.pumpAndSettle();

    await chord(tester, LogicalKeyboardKey.keyP, shift: true);
    expect(host.calls, contains('pin thread-1'));

    await chord(tester, LogicalKeyboardKey.keyS, shift: true);
    expect(host.calls, contains('settle thread-1'));
  });

  testWidgets('Snooze waits under the Snoozed shelf until Wake thread brings '
      'the thread back', (tester) async {
    final host = await showThreads(tester, [
      threadOf('one', title: 'Fix login'),
      threadOf('two', title: 'Add tests'),
    ]);

    await openMenu(tester, 'Add tests');
    await tap(tester, find.text('Snooze'));
    await tap(tester, find.text('In 1 hour'));

    expect(host.calls.single, startsWith('snooze two '));
    expectOne(find.text('Snoozed'));
    expectNone(find.byKey(const Key('session-two')));

    await tap(tester, find.text('Snoozed'));
    await openMenu(tester, 'Add tests');
    await tap(tester, find.text('Wake thread'));

    expect(host.calls.last, 'unsnooze two');
    expectNone(find.text('Snoozed'));
  });

  testWidgets('the Snooze menu offers the options set in T3 Code settings', (
    tester,
  ) async {
    await showThreads(
      tester,
      [threadOf('two', title: 'Add tests')],
      settings: const BridgeHostSettingsPatch(
        settleAfterOff: false,
        snoozePresets: [
          BridgeSnoozePreset(
            kind: BridgeSnoozeKind.after,
            minutes: 45,
            day: BridgeSnoozeDay.today,
            time: '',
          ),
        ],
      ),
    );

    await openMenu(tester, 'Add tests');
    await tap(tester, find.text('Snooze'));

    expectOne(find.text('In 45 minutes'));
    expectNone(find.text('In 1 hour'));
  });

  testWidgets('Mark unread is offered only for a thread whose run finished', (
    tester,
  ) async {
    final host = await showThreads(tester, [
      threadOf(
        'done',
        title: 'Done thread',
        placement: placementOf(completedRun: true),
      ),
      threadOf('fresh', title: 'Fresh thread'),
    ]);

    await openMenu(tester, 'Fresh thread');
    expectNone(find.text('Mark unread'));
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();

    await openMenu(tester, 'Done thread');
    await tap(tester, find.text('Mark unread'));

    expect(host.calls, ['markUnread done']);
  });

  testWidgets('an archived thread leaves the list, and Settings › Archive '
      'restores it', (tester) async {
    final host = await showThreads(tester, [
      threadOf('old', title: 'Old plan', archived: true),
      threadOf('one', title: 'Fix login'),
    ]);
    expectNone(find.text('Old plan'));

    await tap(tester, find.text('Settings'));
    await tap(tester, find.text('Archive'));
    await tap(tester, find.text('Unarchive'));

    expect(host.calls, ['archive old false']);
  });

  testWidgets('thread search finds a thread by its title at once, and by its '
      'message after a pause', (tester) async {
    final host = await showThreads(tester, [
      threadOf('one', title: 'Fix login'),
      threadOf('two', title: 'Add tests'),
    ]);
    Finder inSidebar(String text) =>
        find.descendant(of: find.byType(Sidebar), matching: find.text(text));

    await tester.enterText(find.byKey(const Key('thread search')), 'log');
    await tester.pump();
    expectOne(inSidebar('Fix login'));
    expectNone(inSidebar('Add tests'));

    host.matchList = [
      const BridgeThreadMatch(threadId: 'two', snippet: 'the token expired'),
    ];
    await tester.enterText(find.byKey(const Key('thread search')), 'token');
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    expectOne(inSidebar('the token expired'));
    expect(host.calls, contains('search token'));
  });
}
