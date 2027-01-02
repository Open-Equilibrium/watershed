import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:flutter/semantics.dart';

import '../notifications/notification_gate.dart';
import '../notifications/notification_settings.dart';
import '../notifications/system_notifications.dart';
import '../rust/api/session.dart';
import '../rust/third_party/meta_harness_core/thread_state.dart';
import '../session/session_state.dart';
import 'thread_list.dart';

class ThreadNotifications(
  final SessionState _state,
  final NotificationSettingsController _settings, {
  required final ValueChanged<String> announce,
  required final Listenable shown,
  required final bool Function(HostThread listed) isShown,
  required final void Function(HostThread listed) onOpen,
}) {
  this {
    _mode = _settings.value.mode;
    _lifecycle = AppLifecycleListener(onResume: _withdrawAll);
    _system.onOpen = _openNotified;
    SemanticsBinding.instance.addSemanticsEnabledListener(_observe);
    _state.recent.addListener(_observe);
    _state.hostProblems.addListener(_observe);
    _state.sidebar.addListener(_scopeChanged);
    shown.addListener(_shownChanged);
    _settings.addListener(_settingsChanged);
    _observe();
  }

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
    SemanticsBinding.instance.removeSemanticsEnabledListener(_observe);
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
    if (!_settings.value.watches &&
        !SemanticsBinding.instance.semanticsEnabled) {
      return _unwatch(const {});
    }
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
    bool missing(NotifiedThread thread) =>
        rows[thread.environment]?[thread.thread] == null;
    _withdraw(_shown.keys.where(missing).toList());
    _closeNotices(missing);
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
        final target = (environment: environment, thread: id);
        final observed = _observation(thread);
        final answered = gate.awaitingInput(id) && observed.attention == null;
        final before = _shown[target];
        if (answered || thread.archived) {
          _closeNotice(target);
          _withdraw([target]);
        } else if (before != null && (thread.visitedMs ?? 0) > before) {
          _withdraw([target]);
        }
        gate.observe(
          id,
          observed,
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
      .limited || .failed => true,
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

  static ThreadState? _need(BridgeThreadSummary thread) =>
      switch (thread.state) {
        .pendingApproval ||
        .awaitingInput ||
        .needsYou ||
        .limited ||
        .failed => thread.state,
        null when thread.signals.failedRun => .failed,
        _ => null,
      };

  bool _snoozed(BridgeThreadSummary thread) {
    final placement = thread.placement;
    if (isSnoozed(placement, _state.clock())) return true;
    final finished = thread.signals.finishedMs;
    return finished != null &&
        finished >= (placement.snoozedMs ?? 0) &&
        isSnoozed(placement, .fromMillisecondsSinceEpoch(finished));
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
    final need = kind == .completion ? null : _need(listed.thread);
    final title = switch (need) {
      null => 'Thread completed',
      .pendingApproval => 'Approval needed',
      .limited => 'Usage limit reached',
      .failed => 'Thread failed',
      _ => 'Input needed',
    };
    if (mode.heard) _system.play(kind);
    if (_focused) {
      if (isShown(listed)) {
        if (need == null || need == .failed || need == .limited) {
          announce(title);
        }
      } else if (inApp) {
        _closeNotice(thread);
        _notices[thread] = _state.notify(
          switch (need) {
            null => .info,
            .failed => .error,
            _ => .warning,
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
        .warning,
        'The system did not show a thread notification. Allow notifications '
        'for Liquid in your system settings.',
      );
    }
  }

  void _open(NotifiedThread thread) {
    _closeNotice(thread);
    for (final row in _rows(thread)) {
      if (_state.connectedThread(row) case final current?) {
        return onOpen(current);
      }
    }
  }

  void _openNotified(NotifiedThread thread) {
    _withdraw([thread]);
    _open(thread);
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
      _notices.keys.where(test).toList().forEach(_closeNotice);

  void _closeNotice(NotifiedThread thread) {
    if (_notices.remove(thread) case final notice?) _state.withdraw(notice);
  }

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
