import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/host_notices.dart';
import '../session/session_state.dart';
import '../session/sidebar_settings.dart';
import '../session/update_rows.dart';
import '../settings/provider_updates.dart' show versionLabel;
import '../text.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'side_row.dart';

enum UpdateTone() {
  available,
  loading,
  warning,
  error,
  success,
}

typedef UpdateNotice = ({
  UpdateTone tone,
  String title,
  String description,
  Set<UpdateKey> keys,
});

const updateSuccessShown = Duration(seconds: 3);

UpdateNotice? updateNotice(
  HostUpdates hosts,
  Set<UpdateKey> dismissed, {
  required String Function(String? address) nameOf,
  bool Function(UpdateRow row)? hidden,
}) {
  final live = liveUpdates(hosts, dismissed);
  final going = [
    for (final update in live)
      if (update.status.stage case .updating || .failed || .updated) update,
  ];
  return going.isEmpty
      ? _available(live, nameOf, hidden ?? (_) => false)
      : {for (final (:row, status: _) in going) row.address}.length > 1
      ? _severalHosts(going, nameOf)
      : _oneHost(going);
}

UpdateNotice? _available(
  List<LiveUpdate> live,
  String Function(String? address) nameOf,
  bool Function(UpdateRow row) hidden,
) {
  final offered = [
    for (final (:row, :status) in live)
      if (status.open) row,
  ];
  if (offered.every(hidden)) return null;
  final addresses = {for (final row in offered) row.address};
  return (
    tone: .available,
    title:
        'Updates for ${addresses.length == 1 ? nameOf(addresses.single) : countOf(addresses.length, 'agent host')}',
    description: countOf(offered.length, 'provider update'),
    keys: const {},
  );
}

Set<UpdateKey> _endings(Iterable<LiveUpdate> ended) => {
  for (final (:row, status: _) in ended)
    for (final update in row.shown)
      if (updateEnded(update)) updateKey(row.address, update),
};

UpdateNotice _severalHosts(
  List<LiveUpdate> going,
  String Function(String? address) nameOf,
) {
  Set<String?> having(UpdateStage stage) => {
    for (final (:row, :status) in going)
      if (status.stage == stage) row.address,
  };
  final total = {for (final (:row, status: _) in going) row.address}.length;
  final active = having(.updating);
  final failed = having(.failed);
  if (active.isNotEmpty) {
    return (
      tone: .loading,
      title: '${total - active.union(failed).length} of $total updated',
      description: 'Updating $total agent hosts',
      keys: const {},
    );
  }
  if (failed.isEmpty) {
    return (
      tone: .success,
      title: '$total agent hosts updated',
      description: 'New sessions will use the updated providers.',
      keys: _endings(going),
    );
  }
  return (
    tone: .error,
    title:
        '${failed.length == 1 ? nameOf(failed.single) : countOf(failed.length, 'agent host')} failed',
    description:
        [
          for (final (row: _, :status) in going)
            if (status.stage == .failed) ?status.update.message,
        ].firstOrNull ??
        '${total - failed.length} of $total agent hosts updated',
    keys: _endings(going),
  );
}

UpdateNotice _oneHost(List<LiveUpdate> going) {
  final active = <String, BridgeProviderUpdate>{};
  final finished = <String, LiveUpdate>{};
  for (final live in going) {
    final (:stage, :update, open: _) = live.status;
    if (stage == .updating) {
      final known = active[update.driver];
      if (known == null || !isDefault(known) && isDefault(update)) {
        active[update.driver] = update;
      }
    } else {
      final known = finished[update.driver]?.status.update;
      if (known == null || _outranks(update, known)) {
        finished[update.driver] = live;
      }
    }
  }
  if (active.isNotEmpty) return _loading([...active.values]);
  final latest = finished.values
      .map((live) => live.status.update)
      .reduce((best, update) => _at(update) > _at(best) ? update : best);
  final group = [
    for (final live in finished.values)
      if (live.status.update.state == latest.state) live,
  ];
  return _ended(latest.state, [
    for (final live in group) live.status.update,
  ], _endings(group));
}

bool _outranks(BridgeProviderUpdate next, BridgeProviderUpdate known) =>
    isDefault(next) == isDefault(known)
    ? _at(next) > _at(known)
    : isDefault(next);

int _at(BridgeProviderUpdate update) => update.finishedMs ?? 0;

String _names(List<BridgeProviderUpdate> updates) {
  final names = [for (final update in updates) update.name];
  return switch (names) {
    [final only] => only,
    [final first, final second] => '$first and $second',
    _ => '${names.sublist(0, names.length - 1).join(', ')}, and ${names.last}',
  };
}

UpdateNotice _loading(List<BridgeProviderUpdate> updates) {
  final one = updates.length == 1;
  return (
    tone: .loading,
    title: one
        ? 'Updating ${updates.single.name}'
        : 'Updating ${updates.length} providers',
    description:
        '${_names(updates)} ${one ? 'update in progress.' : 'updates are in progress.'}',
    keys: const {},
  );
}

UpdateNotice _ended(
  BridgeUpdateState state,
  List<BridgeProviderUpdate> updates,
  Set<UpdateKey> keys,
) {
  final first = updates.first;
  final one = updates.length == 1;
  final count = updates.length;
  return switch (state) {
    .failed => (
      tone: .error,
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
      keys: keys,
    ),
    .unchanged => (
      tone: .warning,
      title: one
          ? '${first.name} still needs an update'
          : '$count providers still need updates',
      description:
          '${_names(updates)} still ${one ? 'appears' : 'appear'} outdated. '
          'Review provider settings for details.',
      keys: keys,
    ),
    _ => (
      tone: .success,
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
      keys: keys,
    ),
  };
}

class const ProviderUpdatePill({
  super.key,
  required final SessionState state,
  required final void Function({required bool results}) onUpdates,
}) extends StatefulWidget {
  @override
  State<ProviderUpdatePill> createState() => _ProviderUpdatePillState();
}

class _ProviderUpdatePillState() extends State<ProviderUpdatePill> {
  UpdateNotice? _notice;
  Timer? _leaving;

  late final _notices = widget.state.hostNotices;
  late final _news = Listenable.merge([
    _notices.updateNews,
    _notices.dismissed,
    widget.state.sidebar,
  ]);

  @override
  void initState() {
    super.initState();
    _news.addListener(_changed);
    _read();
  }

  @override
  void dispose() {
    _news.removeListener(_changed);
    _leaving?.cancel();
    super.dispose();
  }

  void _changed() => setState(_read);

  void _read() {
    final before = _notice;
    final notice = updateNotice(
      _notices.shownUpdates,
      _notices.dismissed.value,
      nameOf: widget.state.hostNameOf,
      hidden: _hidden,
    );
    _notice = notice;
    if (before != null &&
        notice != null &&
        before.tone == notice.tone &&
        setEquals(before.keys, notice.keys)) {
      return;
    }
    _leaving?.cancel();
    if (notice?.tone == .success) {
      _leaving = Timer(updateSuccessShown, _dismiss);
    }
  }

  bool _hidden(UpdateRow row) {
    final hidden = widget.state.sidebar.value.hiddenUpdates;
    return _hides(row).every(hidden.contains);
  }

  Iterable<UpdateHide> _hides(UpdateRow row) => [
    for (final update in row.shown)
      if (updateOffered(update))
        if (widget.state.environmentOf(row.address) case final environment?)
          (
            environment: environment,
            instance: update.instance,
            latest: update.latest,
          ),
  ];

  void _dismiss() {
    final notice = _notice;
    if (notice == null) return;
    final hidden = [
      if (notice.tone != .success)
        for (final (:row, :status) in liveUpdates(
          _notices.shownUpdates,
          _notices.dismissed.value,
        ))
          if (status.open &&
              (notice.tone == .available ||
                  row.shown.any(
                    (update) =>
                        notice.keys.contains(updateKey(row.address, update)),
                  )))
            ..._hides(row),
    ];
    if (hidden.isNotEmpty) unawaited(widget.state.sidebar.hideUpdates(hidden));
    _notices.dismiss(notice.keys);
  }

  @override
  Widget build(BuildContext context) {
    final notice = _notice;
    if (notice == null) return const SizedBox.shrink();
    final ws = context.ws;
    final available = notice.tone == .available;
    final (icon, color, fill) = switch (notice.tone) {
      .available => (LucideIcons.download, ws.text, ws.subtle),
      .loading => (null, ws.text, ws.subtle),
      .success => (LucideIcons.checkCircle, ws.text, ws.subtle),
      .warning => (LucideIcons.download, ws.warning, ws.warningSubtle),
      .error => (LucideIcons.triangleAlert, ws.danger, ws.dangerSubtle),
    };
    final dismissible = notice.tone != .loading && notice.tone != .success;
    return Container(
      key: const Key('provider-update'),
      margin: const .symmetric(vertical: WsMetrics.space1),
      decoration: BoxDecoration(
        color: fill,
        borderRadius: .circular(WsMetrics.radius),
      ),
      child: Row(
        children: [
          Expanded(
            child: Tooltip(
              message: notice.description,
              child: SideTap(
                onTap: () => widget.onUpdates(results: !available),
                child: Padding(
                  padding: const .symmetric(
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
              tooltip: available
                  ? 'Dismiss until there is a newer version'
                  : 'Dismiss until provider status changes',
              semanticsLabel: 'Dismiss provider update notice',
              onPressed: _dismiss,
            ),
        ],
      ),
    );
  }
}
