import 'dart:async';

import 'package:flutter/widgets.dart';

import '../notifications/notification_gate.dart';
import '../notifications/notification_settings.dart';
import '../notifications/system_notifications.dart';
import '../rust/api/session.dart';
import '../session/session_state.dart';
import 'thread_list.dart';

class ThreadNotifications {
  ThreadNotifications(
    this._state,
    this._settings, {
    required this.shown,
    required this.isShown,
    required this.onOpen,
  }) {
    _mode = _settings.value.mode;
    _lifecycle = AppLifecycleListener(onResume: _withdrawAll);
    _system.onOpen = _openNotified;
    _state.recent.addListener(_observe);
    _state.hostProblems.addListener(_observe);
    _state.sidebar.addListener(_scopeChanged);
    shown.addListener(_shownChanged);
    _settings.addListener(_settingsChanged);
    _observe();
  }

  final SessionState _state;
  final NotificationSettingsController _settings;
  final Listenable shown;
  final bool Function(HostThread listed) isShown;
  final void Function(HostThread listed) onOpen;

  late final AppLifecycleListener _lifecycle;
  late NotificationMode _mode;
  bool _refused = false;

  final _gates = <String, NotificationGate>{};
  final _shown = <NotifiedThread, int>{};
  final _notices = <NotifiedThread, Notice>{};

  SystemNotifications get _system => _settings.system;

  bool get _focused => switch (WidgetsBinding.instance.lifecycleState) {
    null || AppLifecycleState.resumed => true,
    _ => false,
  };

  void dispose() {
    _state.recent.removeListener(_observe);
    _state.hostProblems.removeListener(_observe);
    _state.sidebar.removeListener(_scopeChanged);
    shown.removeListener(_shownChanged);
    _settings.removeListener(_settingsChanged);
    _lifecycle.dispose();
    _unwatch(const {});
    _withdrawAll();
    _system.onOpen = null;
  }

  void _unwatch(Set<String> kept) => _gates.removeWhere((environment, gate) {
    if (kept.contains(environment)) return false;
    gate.dispose();
    return true;
  });

  void _observe() {
    if (!_settings.value.watches) return _unwatch(const {});
    final answering = {
      for (final address in _state.hostAddresses)
        ?_state.environmentOf(address),
    };
    final rows = <String, Map<String, List<HostThread>>>{
      for (final environment in answering) environment: {},
    };
    for (final listed in _state.recent.value) {
      if (listed.thread.signals.child) continue;
      ((rows[listed.environment] ??= {})[listed.thread.id] ??= []).add(listed);
    }
    _unwatch(rows.keys.toSet());
    _withdraw([
      for (final thread in _shown.keys)
        if (!rows.containsKey(thread.environment)) thread,
    ]);
    for (final MapEntry(key: environment, value: threads) in rows.entries) {
      final gate = _gates[environment] ??= NotificationGate(
        (thread, kind) =>
            _present((environment: environment, thread: thread), kind),
      );
      if (!answering.contains(environment)) {
        gate.pause();
        continue;
      }
      gate.retain(threads.keys.toSet());
      for (final MapEntry(key: id, value: rows) in threads.entries) {
        final thread = _answering(rows).thread;
        _seen((environment: environment, thread: id), thread);
        gate.observe(
          id,
          _observation(thread),
          archived: thread.archived,
          silenced:
              thread.signals.quiet || !rows.any(_inScope) || _snoozed(thread),
        );
      }
    }
  }

  HostThread _answering(List<HostThread> rows) => rows.firstWhere(
    (listed) => _state.answers(listed.address),
    orElse: () => rows.first,
  );

  static ThreadObservation _observation(BridgeThreadSummary thread) {
    final signals = thread.signals;
    final need = _need(thread);
    final failed = switch (need) {
      BridgeThreadState.limited || BridgeThreadState.failed => true,
      _ => false,
    };
    final failure = 'failed:${signals.run}';
    return ThreadObservation(
      attention: switch (need) {
        null => null,
        _ when failed => failure,
        _ => '${need.name}:${signals.request ?? signals.run}',
      },
      request: need == null ? null : signals.request,
      failure: signals.run != null && (failed || signals.failedRun)
          ? failure
          : null,
      finishedMs: need == null ? signals.finishedMs : null,
      backgroundWake: signals.backgroundWake,
    );
  }

  static BridgeThreadState? _need(BridgeThreadSummary thread) =>
      switch (thread.state) {
        BridgeThreadState.pendingApproval ||
        BridgeThreadState.awaitingInput ||
        BridgeThreadState.needsYou ||
        BridgeThreadState.limited ||
        BridgeThreadState.failed => thread.state,
        null when thread.signals.failedRun => BridgeThreadState.failed,
        _ => null,
      };

  bool _snoozed(BridgeThreadSummary thread) {
    final placement = thread.placement;
    if (isSnoozed(placement, _state.clock())) return true;
    final finished = thread.signals.finishedMs;
    return finished != null &&
        finished >= (placement.snoozedMs ?? 0) &&
        isSnoozed(placement, DateTime.fromMillisecondsSinceEpoch(finished));
  }

  bool _inScope(HostThread listed) =>
      _state.sidebar.value.shows((address: listed.address, root: listed.root));

  List<HostThread> _rows(NotifiedThread thread) => [
    for (final listed in _state.recent.value)
      if (listed.thread.id == thread.thread &&
          listed.environment == thread.environment)
        listed,
  ];

  bool _hidden(NotifiedThread thread) => !_rows(thread).any(_inScope);

  void _present(NotifiedThread thread, NotificationKind kind) {
    final rows = _rows(thread).where(_inScope).toList();
    if (rows.isEmpty) return;
    final listed = _answering(rows);
    final (:mode, :inApp) = (
      mode: _settings.value.mode,
      inApp: _settings.value.inApp,
    );
    final need = kind == NotificationKind.completion
        ? null
        : _need(listed.thread);
    final title = switch (need) {
      null => 'Thread completed',
      BridgeThreadState.pendingApproval => 'Approval needed',
      BridgeThreadState.limited => 'Usage limit reached',
      BridgeThreadState.failed => 'Thread failed',
      _ => 'Input needed',
    };
    if (mode.heard) _system.play(kind);
    if (_focused) {
      if (inApp && !isShown(listed)) {
        _notices[thread] = _state.notify(
          switch (need) {
            null => NoticeLevel.info,
            BridgeThreadState.failed => NoticeLevel.error,
            _ => NoticeLevel.warning,
          },
          '$title: ${listed.thread.title}',
          open: () => _open(thread),
          openLabel: 'Open thread',
        );
      }
      return;
    }
    if (!mode.shown) return;
    unawaited(_show(thread, title, listed.thread.title));
    _shown[thread] = listed.thread.visitedMs ?? 0;
    _system.badge(_shown.length);
  }

  Future<void> _show(NotifiedThread thread, String title, String body) async {
    try {
      await _system.show(thread, title: title, body: body);
      _refused = false;
    } on Object {
      if (_shown.remove(thread) == null) return;
      _system.badge(_shown.length);
      if (_refused) return;
      _refused = true;
      _state.notify(
        NoticeLevel.warning,
        'macOS did not show a thread notification. Allow notifications for '
        'Liquid in your system settings.',
      );
    }
  }

  void _open(NotifiedThread thread) {
    _closeNotices((notified) => notified == thread);
    final rows = _rows(thread);
    if (rows.isNotEmpty) onOpen(_answering(rows));
  }

  void _openNotified(NotifiedThread thread) {
    _withdraw([thread]);
    _open(thread);
  }

  void _seen(NotifiedThread notified, BridgeThreadSummary thread) {
    final before = _shown[notified];
    if (before != null && (thread.visitedMs ?? 0) > before) {
      _withdraw([notified]);
    }
  }

  void _withdraw(List<NotifiedThread> threads) {
    final gone = [
      for (final thread in threads)
        if (_shown.remove(thread) != null) thread,
    ];
    if (gone.isEmpty) return;
    _system
      ..withdraw(gone)
      ..badge(_shown.length);
  }

  void _withdrawAll() => _withdraw(_shown.keys.toList());

  void _scopeChanged() {
    _withdraw(_shown.keys.where(_hidden).toList());
    _closeNotices(_hidden);
    _observe();
  }

  void _shownChanged() =>
      _closeNotices((notified) => _rows(notified).any(isShown));

  void _closeNotices(bool Function(NotifiedThread thread) test) =>
      _notices.removeWhere((thread, notice) {
        if (!test(thread)) return false;
        _state.withdraw(notice);
        return true;
      });

  void _settingsChanged() {
    final mode = _settings.value.mode;
    if (mode != _mode) {
      _mode = mode;
      _withdrawAll();
    }
    if (!_settings.value.watches) _closeNotices((_) => true);
    _observe();
  }
}
