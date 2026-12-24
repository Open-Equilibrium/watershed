import 'dart:async';

import 'package:flutter/material.dart';

import '../agent_hosts/agent_hosts.dart';
import '../controls.dart';
import '../rust/api/host_notices.dart';
import '../rust/api/hosts.dart';
import '../session/backend.dart';
import '../session/host_notices.dart';
import '../session/session_state.dart';
import '../session/update_rows.dart';
import '../settings/host_settings_pane.dart';
import '../text.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

const runningTurnsText =
    'Running turns continue. If an update waits for them, new messages to '
    'that provider wait too.';

class const UpdateAllDialog({
  super.key,
  required final SessionState state,
  required final String Function(String? address) nameOf,
  final AgentHostsController? hosts,
  final UpdateScope? only,
  final bool results = false,
}) extends StatefulWidget {
  @override
  State<UpdateAllDialog> createState() => _UpdateAllDialogState();
}

class _UpdateAllDialogState() extends State<UpdateAllDialog> {
  late final HostNotices _notices = widget.state.hostNotices;
  late final Map<String?, String?> _environments;
  late final List<(String, String)> _manual;
  late final List<String?> _absent;
  late List<UpdateRow> _rows;
  late Set<UpdateKey> _settled;
  late bool _asked;
  final _reaches = <String?, BridgeReach>{};

  bool _inScope(String? address) =>
      widget.only == null || widget.only!.address == address;

  @override
  void initState() {
    super.initState();
    _environments = {
      for (final address in _notices.updates.value.keys)
        address: widget.state.environmentOf(address),
    };
    _settled = _notices.dismissed.value;
    final live = [
      for (final update in liveUpdates(_notices.shownUpdates, _settled))
        if (_inScope(update.row.address)) update,
    ];
    _rows = [
      for (final (:row, :status) in live)
        if (status.stage != .none) row,
    ];
    _manual = [
      for (final (:row, :status) in live)
        if (status.stage == .none && status.update.state == .idle)
          (
            widget.nameOf(row.address),
            '${status.update.name} needs a manual update',
          ),
    ];
    _absent = [
      if (widget.only == null)
        for (final address
            in widget.hosts?.addresses ?? widget.state.hostAddresses)
          if (!widget.state.answers(address)) address,
    ];
    final open = live.where((update) => update.status.open);
    _asked = widget.results
        ? open.every((update) => update.status.stage == .failed)
        : open.isEmpty;
    if (_asked) return;
    for (final address in _absent) {
      unawaited(_reach(address));
    }
  }

  Future<void> _reach(String? address) async {
    try {
      final reach = await widget.hosts?.reach(address);
      if (mounted && reach != null) setState(() => _reaches[address] = reach);
    } on Object catch (error) {
      debugPrint('Liquid could not check an agent host: $error');
    }
  }

  List<BridgeProviderUpdate>? _reported(String? address) =>
      _hostOf(address) == null ? null : _notices.updatesAt(address);

  HostBackend? _hostOf(String? address) =>
      widget.state.hostOf(address, _environments[address]);

  List<LiveUpdate> _status() => [
    for (final row in _rows)
      (
        row: row,
        status: updateStatus(
          row,
          _reported(row.address),
          settled: _settled,
          asked: _asked,
        ),
      ),
  ];

  void _start(Iterable<UpdateRow> rows) {
    for (final row in rows) {
      _notices.start(row, _hostOf(row.address));
    }
    setState(() {
      _settled = _settled.union(_notices.dismissed.value);
      _asked = true;
    });
  }

  void _retry() {
    final again = {
      for (final (:row, :status) in _status())
        if (status.open) row: asReported(row, _notices.updatesAt(row.address)),
    };
    _rows = [for (final row in _rows) again[row] ?? row];
    _start(again.values);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: .merge([_notices.updateNews, widget.state.hostProblems]),
    builder: (context, _) {
      final shown = _status();
      final open = [
        for (final (:row, :status) in shown)
          if (status.open) row,
      ];
      return shown.isEmpty
          ? const ActionDialog(
              title: 'Nothing to update',
              actions: [],
              children: [],
            )
          : _asked || open.isEmpty
          ? _progress(context, shown, open.isNotEmpty)
          : _question(context, shown, open);
    },
  );

  String _hosts(Iterable<String?> addresses) => switch ([...addresses]) {
    [final only] => widget.nameOf(only),
    final several => countOf(several.length, 'agent host'),
  };

  Map<String?, List<LiveUpdate>> _byHost(List<LiveUpdate> rows) {
    final hosts = <String?, List<LiveUpdate>>{};
    for (final shown in rows) {
      (hosts[shown.row.address] ??= []).add(shown);
    }
    return hosts;
  }

  Widget _sub(BuildContext context, String text) => Semantics(
    liveRegion: true,
    child: Text(text, style: smallStyle(context.ws.textMuted)),
  );

  Widget _question(
    BuildContext context,
    List<LiveUpdate> shown,
    List<UpdateRow> open,
  ) {
    final ws = context.ws;
    final skipped = [
      for (final address in _absent)
        (
          widget.nameOf(address),
          switch (_reaches[address]) {
            .hostOlder => 'its Meta-Harness is too old',
            .hostNewer => 'newer than this Liquid',
            _ => 'not connected',
          },
        ),
      ..._manual,
    ];
    return ActionDialog(
      title: 'Update ${_hosts({for (final row in open) row.address})}?',
      actions: [PrimaryButton(label: 'Update', onPressed: () => _start(open))],
      children: [
        _sub(context, countOf(open.length, 'provider update')),
        Text(runningTurnsText, style: smallStyle(ws.textMuted)),
        for (final MapEntry(key: address, value: rows) in _byHost(
          shown,
        ).entries)
          _HostUpdate(
            icon: Icon(
              address == null ? LucideIcons.laptop : LucideIcons.server,
              size: WsMetrics.iconSm,
              color: ws.textMuted,
            ),
            name: widget.nameOf(address),
            children: [
              for (final (:row, :status) in rows)
                status.open
                    ? _ProviderRow(
                        versionStep(row.shown.first),
                        style: smallStyle(ws.text),
                        detail: updateDetail(row, status),
                        failed: status.stage == .failed,
                      )
                    : _ProviderRow(
                        '${updateTitle(status)} · ${status.stage.word}',
                        detail: status.stage == .none
                            ? null
                            : updateDetail(row, status),
                      ),
            ],
          ),
        if (skipped.isNotEmpty)
          SettingsFold(
            title: '${skipped.length} skipped',
            titleStyle: smallStyle(ws.textMuted),
            open: true,
            children: [
              for (final (name, reason) in skipped)
                Padding(
                  padding: const .only(bottom: WsMetrics.space1),
                  child: Row(
                    crossAxisAlignment: .start,
                    spacing: WsMetrics.space3,
                    children: [
                      Expanded(child: Text(name, style: smallStyle(ws.text))),
                      Expanded(
                        flex: 2,
                        child: Text(reason, style: smallStyle(ws.textMuted)),
                      ),
                    ],
                  ),
                ),
            ],
          ),
      ],
    );
  }

  Widget _progress(BuildContext context, List<LiveUpdate> shown, bool open) {
    final hosts = _byHost(shown);
    final stages = {
      for (final MapEntry(key: address, value: rows) in hosts.entries)
        address: hostStage(rows.map((shown) => shown.status.stage)),
    };
    final busy = stages.containsValue(UpdateStage.updating);
    final done = stages.values
        .where((stage) => stage == .updated || stage == .none)
        .length;
    final one = stages.length == 1;
    final names = _hosts(stages.keys);
    return ActionDialog(
      title: busy
          ? 'Updating $names'
          : one
          ? switch (stages.values.single) {
              .updated => '$names updated',
              .failed => '$names failed',
              .left || .offered => '$names not updated',
              .offline => '$names is not connected',
              .updating || .none => 'Nothing to update',
            }
          : done == stages.length
          ? '$names updated'
          : '$done of $names updated',
      dismiss: 'Close',
      actions: [if (open) PrimaryButton(label: 'Retry', onPressed: _retry)],
      children: [
        if (busy)
          _sub(
            context,
            one
                ? 'You can close this.'
                : '$done of ${stages.length} updated. You can close this.',
          ),
        for (final MapEntry(key: address, value: rows) in hosts.entries)
          _HostUpdate(
            icon: _StageIcon(stages[address]!),
            name: widget.nameOf(address),
            word: stages[address]!.word,
            children: [
              for (final (:row, :status) in rows)
                _ProviderRow(
                  status.stage == .updated && stages[address] != .updated
                      ? '${updateTitle(status)} · ${status.stage.word}'
                      : updateTitle(status),
                  detail: updateDetail(row, status),
                  failed: status.stage == .failed,
                ),
            ],
          ),
      ],
    );
  }
}

class const _ProviderRow(
  final String title, {
  final TextStyle? style,
  final String? detail,
  final bool failed = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Column(
      crossAxisAlignment: .start,
      children: [
        Text(title, style: style ?? smallStyle(ws.textMuted)),
        if (detail case final detail?)
          SelectableText(
            detail,
            style: smallStyle(failed ? ws.danger : ws.textMuted),
          ),
      ],
    );
  }
}

class const _StageIcon(final UpdateStage stage) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final (icon, color) = switch (stage) {
      .updating => (null, ws.accent),
      .updated => (LucideIcons.checkCircle, ws.success),
      .none => (LucideIcons.checkCircle, ws.textMuted),
      .failed => (LucideIcons.triangleAlert, ws.danger),
      .left || .offered => (LucideIcons.download, ws.warning),
      .offline => (LucideIcons.unplug, ws.textMuted),
    };
    return icon == null
        ? SizedBox.square(
            dimension: WsMetrics.iconSm,
            child: CircularProgressIndicator(strokeWidth: 1.5, color: color),
          )
        : Icon(icon, size: WsMetrics.iconSm, color: color);
  }
}

class const _HostUpdate({
  required final Widget icon,
  required final String name,
  required final List<Widget> children,
  final String? word,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Row(
    crossAxisAlignment: .start,
    spacing: WsMetrics.space3,
    children: [
      Padding(padding: const .only(top: 2), child: icon),
      Expanded(
        child: Column(
          crossAxisAlignment: .start,
          children: [
            Row(
              spacing: WsMetrics.space3,
              children: [
                Expanded(
                  child: Text(
                    name,
                    style: compactStyle(context.ws.text, WsMetrics.fwMedium),
                  ),
                ),
                if (word case final word?)
                  Text(word, style: smallStyle(context.ws.textMuted)),
              ],
            ),
            ...children,
          ],
        ),
      ),
    ],
  );
}

class const UpdatesLine({
  super.key,
  required final HostNotices notices,
  required final VoidCallback onUpdateAll,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: notices.updateNews,
    builder: (context, _) {
      final counts = offeredCounts(notices.shownUpdates);
      if (counts.isEmpty) return const SizedBox.shrink();
      return Row(
        spacing: WsMetrics.space3,
        children: [
          Expanded(
            child: Text(
              '${countOf(counts.values.reduce((sum, count) => sum + count), 'update')} on '
              '${countOf(counts.length, 'agent host')}',
              style: compactStyle(context.ws.text, WsMetrics.fwMedium),
            ),
          ),
          PrimaryButton(
            label: 'Update all…',
            focusable: true,
            onPressed: onUpdateAll,
          ),
        ],
      );
    },
  );
}
