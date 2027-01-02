import 'package:flutter/material.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/notifications/notification_gate.dart';
import 'package:liquid/src/notifications/notification_settings.dart';
import 'package:liquid/src/notifications/system_notifications.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core/thread_state.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/settings_page.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

class _System() implements SystemNotifications {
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

  BridgeThreadSummary done(String id, String title) => threadOf(
    id,
    title: title,
    state: .completed,
    signals: signalsOf(run: 'run-1', finishedMs: _nowMs),
  );

  Future<ChatBench> show(WidgetTester tester, NotificationSettings settings) =>
      showChat(
        tester,
        open: null,
        size: const Size(1200, 900),
        clock: () => _now,
        notifications: NotificationSettingsController(system, settings),
        threads: [
          threadOf('one', title: 'Fix login', running: true),
          threadOf('two', title: 'Write docs', running: true),
        ],
      );

  void away(WidgetTester tester) {
    tester.binding.handleAppLifecycleStateChanged(.inactive);
    addTearDown(() => tester.binding.handleAppLifecycleStateChanged(.resumed));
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

  const alerts = NotificationSettings(mode: .notifications);

  testWidgets('the open thread ending is spoken once even with notices off', (
    tester,
  ) async {
    final bench = await show(tester, const NotificationSettings());
    await tap(tester, find.text('Write docs').first);
    final heard = heardAnnouncements();
    await change(tester, bench, [done('two', 'Write docs')]);
    expect(heard.single, contains('completed'));
    expect(bench.state.notice.value, isNull);
    heard.clear();
    await change(tester, bench, [
      threadOf(
        'two',
        title: 'Write docs',
        state: .failed,
        signals: signalsOf(run: 'another'),
      ),
    ]);
    expect(heard.single, contains('failed'));
  });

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
      (ThreadState.pendingApproval, 'Approval needed'),
      (ThreadState.awaitingInput, 'Input needed'),
      (ThreadState.failed, 'Thread failed'),
      (ThreadState.limited, 'Usage limit reached'),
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

    tester.binding.handleAppLifecycleStateChanged(.resumed);
    await tester.pump();
    expect(system.log, ['withdraw one two', 'badge 0']);

    for (final id in ['two', 'one']) {
      system.open!((environment: bench.host.environment, thread: id));
      await tester.pumpAndSettle();
      expect(bench.state.thread.key.thread, id);
    }
  });

  testWidgets('nothing shows when Liquid has the focus, for snoozed, quiet or '
      'hidden threads, or when notifications are off', (tester) async {
    final bench = await show(
      tester,
      const NotificationSettings(mode: .notificationsAndSound),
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
    expectTextWith('Allow notifications in your system settings');

    system.permission = () async => throw StateError('none');
    await tap(tester, find.text('Notifications only'));
    expectOne(find.textContaining('unavailable on this device'));

    system.permission = () async => true;
    await tap(tester, find.text('Notifications only'));
    expect(settings.value.mode, NotificationMode.notifications);
    expectOne(find.textContaining('System alerts when a thread finishes'));
  });

  testWidgets('Linux withdraws a request answered on another device', (
    tester,
  ) async {
    final settings = NotificationSettingsController(system);
    expect(await settings.choose(.notifications), isNull);
    final bench = await show(tester, settings.value);
    away(tester);
    await change(tester, bench, [
      threadOf(
        'one',
        state: .awaitingInput,
        signals: signalsOf(request: 'q'),
      ),
    ]);
    expect(system.log, contains(startsWith('show one:')));
    await change(tester, bench, [threadOf('one', running: true)]);
    expect(system.log, contains('withdraw one'));
  }, variant: TargetPlatformVariant.only(.linux));

  testWidgets('a limited run alerts once, whatever its thread shows between', (
    tester,
  ) async {
    final bench = await show(tester, alerts);
    away(tester);
    final signals = signalsOf(run: 'run-1', failedRun: true);
    for (final state in [ThreadState.limited, ThreadState.waiting, null]) {
      await change(tester, bench, [
        threadOf('one', title: 'Fix login', state: state, signals: signals),
      ]);
    }
    expect(system.log, [
      'show one: Usage limit reached / Fix login',
      'badge 1',
    ]);
  });

  test('the choice is kept, and starts off', () {
    expect(const NotificationSettings().watches, isFalse);
    const chosen = NotificationSettings(mode: .sound, inApp: true);
    final read = NotificationSettings.fromJson(chosen.toJson());
    expect((read.mode, read.inApp), (chosen.mode, chosen.inApp));
  });

  testWidgets('the in-app notice opens its thread', (tester) async {
    final bench = await show(tester, const NotificationSettings(inApp: true));
    await tap(tester, find.text('Write docs').first);
    await change(tester, bench, [
      done('one', 'Fix login'),
      threadOf('two', title: 'Write docs', running: true),
    ]);
    await tap(tester, find.text('Open thread'));
    expect(bench.state.thread.key.thread, 'one');
    expect(
      find.byWidgetPredicate(
        (widget) => widget is Semantics && widget.properties.role == .tab,
      ),
      findsNWidgets(2),
    );
  });

  testWidgets('resolving successive approvals clears all actions', (
    tester,
  ) async {
    final bench = await show(tester, const NotificationSettings(inApp: true));
    for (final request in ['first', 'second']) {
      await change(tester, bench, [
        threadOf(
          'two',
          title: 'Write docs',
          state: .pendingApproval,
          signals: signalsOf(run: 'run', request: request),
        ),
      ]);
      expect(bench.state.notice.value?.open, isNotNull);
    }
    await change(tester, bench, [
      threadOf('two', title: 'Write docs', running: true),
    ]);
    expect(bench.state.notices.value.where((n) => n.open != null), isEmpty);
  });

  testWidgets('removing a thread withdraws its completion action', (
    tester,
  ) async {
    final bench = await show(tester, const NotificationSettings(inApp: true));
    await change(tester, bench, [done('two', 'Write docs')]);
    expect(bench.state.notice.value?.open, isNotNull);
    await change(tester, bench, []);
    expect(bench.state.notice.value?.open, isNull);
  });
}
