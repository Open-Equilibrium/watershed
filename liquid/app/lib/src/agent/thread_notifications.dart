import 'package:flutter/widgets.dart';

import '../notifications/notification_gate.dart';
import '../notifications/notification_settings.dart';
import '../notifications/system_notifications.dart';
import '../rust/api/session.dart';
import '../session/session_state.dart';
import 'thread_list.dart';

typedef _Watched = ({String environment, NotificationGate gate});

class ThreadNotifications {
  ThreadNotifications(
    this._state,
    this._settings, {
    required this.isShown,
    required this.onOpen,
  }) {
    _mode = _settings.value.mode;
    _lifecycle = AppLifecycleListener(onResume: _withdrawAll);
    _system.onOpen = _openNotified;
    _state.recent.addListener(_observe);
    _state.hostProblems.addListener(_observe);
    _state.sidebar.addListener(_scopeChanged);
    _state.open.addListener(_threadOpened);
    _settings.addListener(_settingsChanged);
    _observe();
  }

  final SessionState _state;
  final NotificationSettingsController _settings;
  final bool Function(HostThread listed) isShown;
  final void Function(HostThread listed) onOpen;

  late final AppLifecycleListener _lifecycle;
  late NotificationMode _mode;

  final _watched = <String?, _Watched>{};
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
    _state.open.removeListener(_threadOpened);
    _settings.removeListener(_settingsChanged);
    _lifecycle.dispose();
    _unwatch((_) => true);
    _withdrawAll();
    _system.onOpen = null;
  }

  void _unwatch(bool Function(String? address) test) =>
      _watched.removeWhere((address, watched) {
        if (!test(address)) return false;
        watched.gate.dispose();
        return true;
      });

  void _observe() {
    if (!_settings.value.watches) return _unwatch((_) => true);
    final addresses = _state.hostAddresses.toSet();
    _unwatch((address) {
      if (addresses.contains(address)) return false;
      _withdraw([
        for (final thread in _shown.keys)
          if (thread.environment == _watched[address]!.environment) thread,
      ]);
      return true;
    });
    for (final address in addresses) {
      final environment = _state.environmentOf(address);
      if (environment == null) {
        _watched[address]?.gate.pause();
        continue;
      }
      if (_watched[address]?.environment != environment) {
        _unwatch((watched) => watched == address);
      }
      final gate = (_watched[address] ??= (
        environment: environment,
        gate: NotificationGate(
          (thread, kind) =>
              _present((environment: environment, thread: thread), kind),
        ),
      )).gate;
      final threads = [
        for (final listed in _state.recent.value)
          if (listed.address == address && !listed.thread.signals.child) listed,
      ];
      gate.retain({for (final listed in threads) listed.thread.id});
      for (final listed in threads) {
        _seen(environment, listed);
        gate.observe(
          listed.thread.id,
          _observation(listed.thread),
          archived: listed.thread.archived,
          silenced:
              listed.thread.signals.quiet ||
              !_inScope(listed) ||
              _snoozed(listed.thread),
        );
      }
    }
  }

  static ThreadObservation _observation(BridgeThreadSummary thread) {
    final signals = thread.signals;
    final need = _need(thread);
    return ThreadObservation(
      attention: need == null
          ? null
          : '${need.name}:${signals.request ?? signals.run}',
      request: need == null ? null : signals.request,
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

  HostThread? _listed(NotifiedThread thread) => _state.recent.value
      .where(
        (listed) =>
            listed.thread.id == thread.thread &&
            _state.environmentOf(listed.address) == thread.environment,
      )
      .firstOrNull;

  void _present(NotifiedThread thread, NotificationKind kind) {
    final listed = _listed(thread);
    if (listed == null || !_inScope(listed)) return;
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
    _system.show(thread, title: title, body: listed.thread.title);
    _shown[thread] = listed.thread.visitedMs ?? 0;
    _system.badge(_shown.length);
  }

  void _open(NotifiedThread thread) {
    if (_listed(thread) case final listed?) onOpen(listed);
  }

  void _openNotified(NotifiedThread thread) {
    _withdraw([thread]);
    _open(thread);
  }

  void _seen(String environment, HostThread listed) {
    final thread = (environment: environment, thread: listed.thread.id);
    final before = _shown[thread];
    if (before != null && (listed.thread.visitedMs ?? 0) > before) {
      _withdraw([thread]);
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
    bool hidden(NotifiedThread thread) {
      final listed = _listed(thread);
      return listed == null || !_inScope(listed);
    }

    _withdraw(_shown.keys.where(hidden).toList());
    _closeNotices(hidden);
    _observe();
  }

  void _threadOpened() {
    final ThreadKey(:environment, :thread) = _state.open.value;
    _closeNotices(
      (notified) => notified == (environment: environment, thread: thread),
    );
  }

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
