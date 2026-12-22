import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/host_notices.dart';
import '../session/session_state.dart';
import '../settings/provider_updates.dart' show versionLabel;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'side_row.dart';

enum UpdateTone { loading, warning, error, success }

typedef UpdateNotice = ({
  UpdateTone tone,
  String title,
  String description,
  String? address,
  Set<String> keys,
});

typedef HostUpdates = Map<String?, List<BridgeProviderUpdate>>;

const updateSuccessShown = Duration(seconds: 3);

bool _active(BridgeProviderUpdate update) =>
    update.state == BridgeUpdateState.queued ||
    update.state == BridgeUpdateState.running;

bool _finished(BridgeProviderUpdate update) => switch (update.state) {
  BridgeUpdateState.succeeded ||
  BridgeUpdateState.failed ||
  BridgeUpdateState.unchanged => true,
  _ => false,
};

String _keyOf(String? address, BridgeProviderUpdate update) =>
    '${address ?? ''} ${update.instance} ${update.state.name} '
    '${update.finishedMs}';

Set<String> finishedUpdates(String? address, HostUpdates hosts) => {
  for (final update in hosts[address] ?? const <BridgeProviderUpdate>[])
    if (_finished(update)) _keyOf(address, update),
};

UpdateNotice? updateNotice(HostUpdates hosts, Set<String> dismissed) {
  final active = <String, (String?, BridgeProviderUpdate)>{};
  final finished = <String, (String?, BridgeProviderUpdate)>{};
  for (final MapEntry(key: address, value: updates) in hosts.entries) {
    for (final update in updates) {
      final key = _keyOf(address, update);
      if (_active(update)) {
        final known = active[update.driver]?.$2;
        if (known == null || (!_default(known) && _default(update))) {
          active[update.driver] = (address, update);
        }
      } else if (_finished(update) && !dismissed.contains(key)) {
        final known = finished[update.driver]?.$2;
        if (known == null || _outranks(update, known)) {
          finished[update.driver] = (address, update);
        }
      }
    }
  }
  if (active.isNotEmpty) return _loading([...active.values]);
  final latest = finished.values
      .map((entry) => entry.$2)
      .fold<BridgeProviderUpdate?>(
        null,
        (best, update) =>
            best == null || _at(update) > _at(best) ? update : best,
      );
  if (latest == null) return null;
  final group = [
    for (final entry in finished.values)
      if (entry.$2.state == latest.state) entry,
  ];
  return _ended(
    latest.state,
    [for (final (_, update) in group) update],
    group.first.$1,
    {for (final (address, update) in group) _keyOf(address, update)},
  );
}

bool _default(BridgeProviderUpdate update) => update.instance == update.driver;

bool _outranks(BridgeProviderUpdate next, BridgeProviderUpdate known) =>
    _default(next) == _default(known) ? _at(next) > _at(known) : _default(next);

int _at(BridgeProviderUpdate update) => update.finishedMs ?? 0;

String _names(List<BridgeProviderUpdate> updates) {
  final names = [for (final update in updates) update.name];
  return switch (names) {
    [final only] => only,
    [final first, final second] => '$first and $second',
    _ => '${names.sublist(0, names.length - 1).join(', ')}, and ${names.last}',
  };
}

UpdateNotice _loading(List<(String?, BridgeProviderUpdate)> active) {
  final updates = [for (final (_, update) in active) update];
  final one = updates.length == 1;
  return (
    tone: UpdateTone.loading,
    title: one
        ? 'Updating ${updates.single.name}'
        : 'Updating ${updates.length} providers',
    description:
        '${_names(updates)} ${one ? 'update in progress.' : 'updates are in progress.'}',
    address: active.first.$1,
    keys: const {},
  );
}

UpdateNotice _ended(
  BridgeUpdateState state,
  List<BridgeProviderUpdate> updates,
  String? address,
  Set<String> keys,
) {
  final first = updates.first;
  final one = updates.length == 1;
  final count = updates.length;
  return switch (state) {
    BridgeUpdateState.failed => (
      tone: UpdateTone.error,
      title: !one
          ? '$count provider updates failed'
          : [
              first.name,
              if (first.latest case final latest?) versionLabel(latest),
              'update failed',
            ].join(' '),
      description:
          (one ? first.message : null) ??
          '${_names(updates)} failed to update. Check provider settings for '
              'details.',
      address: address,
      keys: keys,
    ),
    BridgeUpdateState.unchanged => (
      tone: UpdateTone.warning,
      title: one
          ? '${first.name} still needs an update'
          : '$count providers still need updates',
      description:
          '${_names(updates)} still ${one ? 'appears' : 'appear'} outdated. '
          'Review provider settings for details.',
      address: address,
      keys: keys,
    ),
    _ => (
      tone: UpdateTone.success,
      title: !one
          ? '$count providers updated'
          : switch (first.version) {
              final version? =>
                '${first.name} updated: ${versionLabel(version)}',
              null => '${first.name} updated',
            },
      description: one
          ? 'New sessions will use the updated provider.'
          : 'New sessions will use the updated providers.',
      address: address,
      keys: keys,
    ),
  };
}

class ProviderUpdatePill extends StatefulWidget {
  const ProviderUpdatePill({
    super.key,
    required this.state,
    required this.onProviders,
  });

  final SessionState state;
  final ValueChanged<String?> onProviders;

  @override
  State<ProviderUpdatePill> createState() => _ProviderUpdatePillState();
}

class _ProviderUpdatePillState extends State<ProviderUpdatePill> {
  final _dismissed = <String>{};
  var _known = <String?>{};
  UpdateNotice? _notice;
  Timer? _leaving;

  late final _updates = widget.state.hostNotices.updates;

  @override
  void initState() {
    super.initState();
    _updates.addListener(_changed);
    _read();
  }

  @override
  void dispose() {
    _updates.removeListener(_changed);
    _leaving?.cancel();
    super.dispose();
  }

  void _changed() => setState(_read);

  void _read() {
    final hosts = _updates.value;
    for (final address in hosts.keys) {
      if (!_known.contains(address)) {
        _dismissed.addAll(finishedUpdates(address, hosts));
      }
    }
    _known = {...hosts.keys};
    final notice = updateNotice(hosts, _dismissed);
    final before = _notice;
    _notice = notice;
    if (before != null &&
        notice != null &&
        setEquals(before.keys, notice.keys)) {
      return;
    }
    _leaving?.cancel();
    if (notice?.tone == UpdateTone.success) {
      _leaving = Timer(updateSuccessShown, _dismiss);
    }
  }

  void _dismiss() => setState(() {
    _dismissed.addAll(_notice?.keys ?? const {});
    _read();
  });

  @override
  Widget build(BuildContext context) {
    final notice = _notice;
    if (notice == null) return const SizedBox.shrink();
    final ws = context.ws;
    final (icon, color, fill) = switch (notice.tone) {
      UpdateTone.loading => (null, ws.text, ws.subtle),
      UpdateTone.success => (LucideIcons.checkCircle, ws.text, ws.subtle),
      UpdateTone.warning => (
        LucideIcons.download,
        ws.warning,
        ws.warningSubtle,
      ),
      UpdateTone.error => (
        LucideIcons.triangleAlert,
        ws.danger,
        ws.dangerSubtle,
      ),
    };
    final dismissible =
        notice.tone == UpdateTone.warning || notice.tone == UpdateTone.error;
    return Container(
      key: const Key('provider-update'),
      margin: const EdgeInsets.symmetric(vertical: WsMetrics.space1),
      decoration: BoxDecoration(
        color: fill,
        borderRadius: BorderRadius.circular(WsMetrics.radius),
      ),
      child: Row(
        children: [
          Expanded(
            child: Tooltip(
              message: notice.description,
              child: SideTap(
                onTap: () => widget.onProviders(notice.address),
                child: Padding(
                  padding: const EdgeInsets.symmetric(
                    horizontal: sideInset,
                    vertical: WsMetrics.space2,
                  ),
                  child: Row(
                    spacing: sideInset,
                    children: [
                      icon == null
                          ? SizedBox.square(
                              dimension: WsMetrics.iconSm,
                              child: CircularProgressIndicator(
                                strokeWidth: 1.5,
                                color: color,
                              ),
                            )
                          : Icon(icon, size: WsMetrics.iconSm, color: color),
                      Expanded(
                        child: Text(notice.title, style: smallStyle(color)),
                      ),
                    ],
                  ),
                ),
              ),
            ),
          ),
          if (dismissible)
            LiquidIconButton(
              icon: LucideIcons.x,
              tooltip: 'Dismiss until provider status changes',
              semanticsLabel: 'Dismiss provider update notice',
              onPressed: _dismiss,
            ),
        ],
      ),
    );
  }
}
