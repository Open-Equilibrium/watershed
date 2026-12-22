import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/tabs/tab_strip.dart';
import 'package:liquid/src/notifications/notification_gate.dart';
import 'package:liquid/src/notifications/notification_settings.dart';
import 'package:liquid/src/notifications/system_notifications.dart';
import 'package:liquid/src/rust/api/conversation.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/settings_page.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'page_kit.dart';

class _System implements SystemNotifications {
  final log = <String>[];
  Future<bool> Function() permission = () async => true;
  Object? refusal;
  void Function(NotifiedThread thread)? open;

  @override
  set onOpen(void Function(NotifiedThread thread)? open) => this.open = open;

  @override
  Future<bool> askPermission() {
    log.add('ask');
    return permission();
  }

  @override
  Future<void> show(
    NotifiedThread thread, {
    required String title,
    required String body,
  }) async {
    log.add('show ${thread.thread}: $title / $body');
    if (refusal case final refusal?) throw refusal;
  }

  @override
  void withdraw(Iterable<NotifiedThread> threads) =>
      log.add('withdraw ${threads.map((thread) => thread.thread).join(' ')}');

  @override
  void badge(int count) => log.add('badge $count');

  @override
  void play(NotificationKind kind) => log.add('play ${kind.name}');
}

final _now = DateTime(2026, 3, 2, 12);
final _nowMs = _now.millisecondsSinceEpoch;

void main() {
  late _System system;
  setUp(() => system = _System());

  BridgeThreadSummary done(String id, String title, {int? visitedMs}) =>
      threadOf(
        id,
        title: title,
        state: BridgeThreadState.completed,
        visitedMs: visitedMs,
        signals: signalsOf(run: 'run-1', finishedMs: _nowMs),
      );

  Future<ChatBench> show(
    WidgetTester tester,
    NotificationSettings settings, {
    List<BridgeThreadSummary>? threads,
  }) => showChat(
    tester,
    open: null,
    size: const Size(1200, 900),
    clock: () => _now,
    notifications: NotificationSettingsController(system, settings),
    threads:
        threads ??
        [
          threadOf('one', title: 'Fix login', running: true),
          threadOf('two', title: 'Write docs', running: true),
        ],
  );

  void away(WidgetTester tester) {
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    addTearDown(
      () => tester.binding.handleAppLifecycleStateChanged(
        AppLifecycleState.resumed,
      ),
    );
  }

  Future<void> change(
    WidgetTester tester,
    ChatBench bench,
    List<BridgeThreadSummary> threads,
  ) async {
    bench.host.announceThreads(threads);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 50));
  }

  const alerts = NotificationSettings(mode: NotificationMode.notifications);

  testWidgets('a thread that ends, fails or asks while Liquid is in the '
      'background shows its title only and counts on the Dock', (tester) async {
    final bench = await show(tester, alerts);
    away(tester);
    await change(tester, bench, [
      done('one', 'Fix login'),
      threadOf('two', title: 'Write docs', running: true),
    ]);
    expect(system.log, ['show one: Thread completed / Fix login', 'badge 1']);
    system.log.clear();
    for (final (index, (state, title)) in [
      (BridgeThreadState.pendingApproval, 'Approval needed'),
      (BridgeThreadState.awaitingInput, 'Input needed'),
      (BridgeThreadState.failed, 'Thread failed'),
      (BridgeThreadState.limited, 'Usage limit reached'),
    ].indexed) {
      await change(tester, bench, [
        done('one', 'Fix login'),
        threadOf(
          'two',
          title: 'Write docs',
          state: state,
          signals: signalsOf(run: 'run-$index'),
        ),
      ]);
      expect(system.log, ['show two: $title / Write docs', 'badge 2']);
      system.log.clear();
    }

    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await tester.pump();
    expect(system.log, ['withdraw one two', 'badge 0']);
  });

  testWidgets('a notification opens its thread, and goes once the thread was '
      'read elsewhere', (tester) async {
    final bench = await show(tester, alerts);
    away(tester);
    await change(tester, bench, [
      done('one', 'Fix login'),
      done('two', 'Write docs'),
    ]);
    system.log.clear();
    await change(tester, bench, [
      done('one', 'Fix login', visitedMs: _nowMs + 1),
      done('two', 'Write docs'),
    ]);
    expect(system.log, ['withdraw one', 'badge 1']);

    system.open!((environment: bench.host.environment, thread: 'two'));
    await tester.pumpAndSettle();
    expect(bench.state.thread.key.thread, 'two');
    expect(system.log.last, 'badge 0');
  });

  testWidgets('nothing shows when Liquid has the focus, for snoozed, quiet or '
      'hidden threads, or when notifications are off', (tester) async {
    final bench = await show(
      tester,
      const NotificationSettings(mode: NotificationMode.notificationsAndSound),
    );
    await change(tester, bench, [
      done('one', 'Fix login'),
      threadOf('two', title: 'Write docs', running: true),
    ]);
    expect(system.log, ['play completion']);
    system.log.clear();

    away(tester);
    await bench.state.sidebar.showProjects([(address: null, root: '/other')]);
    await change(tester, bench, [
      done('one', 'Fix login'),
      done('two', 'Write docs'),
    ]);
    await bench.state.sidebar.showProjects(const []);
    await change(tester, bench, [
      done('one', 'Fix login'),
      done('two', 'Write docs'),
      threadOf('snoozed', title: 'Later', running: true),
      threadOf('quiet', title: 'Stopped', running: true),
    ]);
    await change(tester, bench, [
      threadOf(
        'snoozed',
        title: 'Later',
        placement: placementOf(snoozedUntilMs: _nowMs + 60000),
        signals: signalsOf(finishedMs: _nowMs),
      ),
      threadOf(
        'quiet',
        title: 'Stopped',
        signals: signalsOf(finishedMs: _nowMs, quiet: true),
      ),
    ]);
    expect(system.log, isEmpty);
  });

  testWidgets('another thread shows a notice in the app when that is on', (
    tester,
  ) async {
    final bench = await show(tester, const NotificationSettings(inApp: true));
    await change(tester, bench, [
      done('one', 'Fix login'),
      threadOf('two', title: 'Write docs', running: true),
    ]);
    expect(system.log, isEmpty);
    expectOne(find.text('Thread completed: Fix login'));
    await tap(tester, find.text('Open thread'));
    expect(bench.state.thread.key.thread, 'one');
    expect(bench.state.notice.value, isNull);

    await change(tester, bench, [
      threadOf(
        'one',
        title: 'Fix login',
        state: BridgeThreadState.failed,
        signals: signalsOf(run: 'run-2'),
      ),
      threadOf('two', title: 'Write docs', running: true),
    ]);
    expect(bench.state.notice.value, isNull);
  });

  testWidgets('an alert opens its thread in a tab of its own, and none shows '
      'for a thread in the shown tab or on the shown Page', (tester) async {
    final kit = PageKit();
    final host = FakeAgentHost()
      ..threadList = [
        threadOf('one', title: 'Fix login', running: true),
        threadOf('two', title: 'Write docs', running: true),
      ]
      ..sessions['one'] = (FakeSession()..sessionTitle = 'Fix login')
      ..sessions['two'] = (FakeSession()..sessionTitle = 'Write docs');
    final state = SessionState(host);
    addTearDown(state.dispose);
    await tester.pump();
    await state.loadStart();
    await kit.show(
      tester,
      const [TextPart('Plan')],
      session: state,
      notifications: NotificationSettingsController(
        system,
        const NotificationSettings(inApp: true),
      ),
    );
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.addConversationBlock,
        page: kit.page,
        conversation: BridgeConversationThread(
          environment: host.environment,
          thread: 'two',
          title: 'Write docs',
        ),
      ),
    );
    await tester.pumpAndSettle();
    state.dismissNotice();
    var run = 0;
    Future<void> failed(String id) async {
      host.announceThreads([
        for (final (known, title) in [
          ('one', 'Fix login'),
          ('two', 'Write docs'),
        ])
          known == id
              ? threadOf(
                  known,
                  title: title,
                  state: BridgeThreadState.failed,
                  signals: signalsOf(run: 'run-${++run}'),
                )
              : threadOf(known, title: title, running: true),
      ]);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 50));
      await tester.pumpAndSettle();
    }

    await failed('two');
    expect(state.notice.value, isNull);
    await failed('one');
    expect(state.notice.value?.text, 'Thread failed: Fix login');
    state.notice.value!.open!();
    await tester.pumpAndSettle();
    expect(state.thread.key.thread, 'one');
    expectOne(
      find.descendant(
        of: find.byType(TabStrip),
        matching: find.text('Fix login'),
      ),
    );
    expect(
      find.byWidgetPredicate(
        (widget) =>
            widget is Semantics && widget.properties.role == SemanticsRole.tab,
      ),
      findsNWidgets(2),
    );
    expect(state.notice.value, isNull);
    await failed('one');
    expect(state.notice.value, isNull);
    await failed('two');
    expect(state.notice.value?.text, 'Thread failed: Write docs');
    state.dismissNotice();

    kit.workspace.open.value = OpenPage(
      kit.workspace.areas.value.first.id,
      kit.page,
    );
    await tester.pumpAndSettle();
    await failed('one');
    expect(state.notice.value?.text, 'Thread failed: Fix login');
    state.notice.value!.open!();
    await tester.pumpAndSettle();
    expect(state.thread.key.thread, 'one');
    expect(state.notice.value, isNull);
  });

  testWidgets('a host that was lost tells what happened meanwhile', (
    tester,
  ) async {
    final bench = await show(tester, alerts);
    away(tester);
    bench.state.failHost(null, 'offline');
    await tester.pump();
    await bench.state.addHost(
      null,
      FakeAgentHost()
        ..environment = bench.host.environment
        ..threadList = [done('one', 'Fix login')],
    );
    await tester.pump();
    expect(system.log.first, 'show one: Thread completed / Fix login');
  });

  testWidgets('a limited run alerts once, also after its thread was read and '
      'marked unread', (tester) async {
    final bench = await show(tester, alerts);
    away(tester);
    final limited = signalsOf(run: 'run-1', failedRun: true);
    for (final state in [
      BridgeThreadState.limited,
      null,
      BridgeThreadState.limited,
    ]) {
      await change(tester, bench, [
        threadOf('one', title: 'Fix login', state: state, signals: limited),
      ]);
    }
    expect(system.log, [
      'show one: Usage limit reached / Fix login',
      'badge 1',
    ]);
  });

  testWidgets('a failed run alerts once, whatever its thread shows between', (
    tester,
  ) async {
    BridgeThreadSummary failed(String run, BridgeThreadState? state) =>
        threadOf(
          'one',
          title: 'Fix login',
          state: state,
          signals: signalsOf(run: run, failedRun: true),
        );
    final bench = await show(
      tester,
      alerts,
      threads: [failed('run-0', BridgeThreadState.waiting)],
    );
    away(tester);
    await change(tester, bench, [failed('run-0', null)]);
    expect(system.log, isEmpty);

    for (final (run, between, asks) in [
      ('run-1', BridgeThreadState.waiting, false),
      ('run-2', BridgeThreadState.pendingApproval, true),
    ]) {
      system.log.clear();
      for (final state in [BridgeThreadState.failed, between, null]) {
        await change(tester, bench, [failed(run, state)]);
      }
      expect(system.log.where((line) => line.startsWith('show')), [
        'show one: Thread failed / Fix login',
        if (asks) 'show one: Approval needed / Fix login',
      ]);
    }
  });

  testWidgets('an agent host at two addresses tells once', (tester) async {
    final bench = await show(tester, alerts);
    final again = FakeAgentHost()
      ..environment = bench.host.environment
      ..threadList = [threadOf('one', title: 'Fix login', running: true)];
    await bench.state.addHost('again', again);
    await tester.pumpAndSettle();
    away(tester);
    await change(tester, bench, [done('one', 'Fix login')]);
    again.announceThreads([done('one', 'Fix login')]);
    await tester.pump(const Duration(milliseconds: 50));
    expect(system.log, ['show one: Thread completed / Fix login', 'badge 1']);

    system.log.clear();
    await bench.state.removeHost('again');
    await tester.pump();
    expect(system.log, isEmpty);
  });

  testWidgets('an alert macOS refuses does not count on the Dock, and Liquid '
      'says so once', (tester) async {
    final bench = await show(tester, alerts);
    system.refusal = StateError('refused');
    away(tester);
    await change(tester, bench, [
      done('one', 'Fix login'),
      done('two', 'Write docs'),
    ]);
    expect(system.log.last, 'badge 0');
    expect(
      [for (final notice in bench.state.notices.value) notice.text],
      [
        'macOS did not show a thread notification. Allow notifications for '
            'Liquid in your system settings.',
      ],
    );
  });

  test('a refused alert reaches its caller', () async {
    TestWidgetsFlutterBinding.ensureInitialized();
    const channel = MethodChannel('liquid/notifications');
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          ..setMockMethodCallHandler(
            channel,
            (call) async => throw PlatformException(code: 'show'),
          );
    addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
    await expectLater(
      ChannelNotifications().show(
        (environment: 'env', thread: 'one'),
        title: 'Thread failed',
        body: 'Fix login',
      ),
      throwsA(isA<PlatformException>()),
    );
  });

  testWidgets('Settings › General asks macOS only when notifications are '
      'chosen, and keeps the old choice when it refuses', (tester) async {
    final settings = NotificationSettingsController(system);
    await showChat(
      tester,
      open: null,
      size: const Size(1400, 1000),
      notifications: settings,
    );
    await tap(tester, find.byTooltip('Settings'));
    await tap(tester, find.text(SettingsSection.general.label).first);
    expectOne(find.text('Thread notifications'));
    await tap(tester, find.text('Sound only'));
    expect(settings.value.mode, NotificationMode.sound);
    expect(system.log, isEmpty);

    system.permission = () async => false;
    await tap(tester, find.text('Notifications with sound'));
    expect(system.log, ['ask']);
    expect(settings.value.mode, NotificationMode.sound);
    expectOne(
      find.textContaining('Allow notifications in your system settings'),
    );

    system.permission = () async => throw StateError('none');
    await tap(tester, find.text('Notifications only'));
    expectOne(find.textContaining('unavailable on this device'));

    system.permission = () async => true;
    await tap(tester, find.text('Notifications only'));
    expect(settings.value.mode, NotificationMode.notifications);
    expectOne(find.textContaining('System alerts when a thread finishes'));
  });

  test('the choice is kept, and starts off', () {
    expect(const NotificationSettings().watches, isFalse);
    const chosen = NotificationSettings(
      mode: NotificationMode.sound,
      inApp: true,
    );
    final read = NotificationSettings.fromJson(chosen.toJson());
    expect((read.mode, read.inApp), (chosen.mode, chosen.inApp));
  });
}
