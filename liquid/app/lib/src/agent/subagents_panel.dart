import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/details.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'chat_settings.dart';
import 'model_options.dart';
import 'side_thread_trigger.dart';
import 'ticking.dart';

extension on BridgeSubagent {
  bool get active => switch (state) {
    .queued || .running || .waiting => endedMs == null,
    _ => false,
  };

  bool get failed => state == .failed;
}

class const SubagentsPanel({super.key, required final SessionState state})
    extends StatefulWidget {
  @override
  State<SubagentsPanel> createState() => _SubagentsPanelState();
}

class _SubagentsPanelState() extends State<SubagentsPanel> {
  final _open = <String, bool>{};
  final _stopping = <String>{};

  Future<void> _stop(String id) async {
    if (!_stopping.add(id)) return;
    setState(() {});
    await widget.state.thread.stopSubagent(id);
    if (mounted) setState(() => _stopping.remove(id));
  }

  void _toggle(String key, bool open) => setState(() => _open[key] = !open);

  ({String? title, VoidCallback open})? _remote(BridgeSubagent row) {
    final (environment, thread) = (row.placeEnvironment, row.placeThread);
    if (environment == null || thread == null) return null;
    final state = widget.state;
    final host = state.hostIn(environment)?.host;
    return (
      title: host == null
          ? null
          : state.listedThread(thread, host)?.thread.title,
      open: host == null
          ? () => state.sideChats?.openLinkedThread(
              state.thread.key,
              environment,
              thread,
            )
          : () => unawaited(state.openSource(thread, environment: environment)),
    );
  }

  static List<BridgeSubagent> _below(List<BridgeSubagent> all, int at) => [
    ...all.skip(at + 1).takeWhile((row) => row.depth > all[at].depth),
  ];

  List<Widget> _rows(List<BridgeSubagent> all) {
    final rows = <Widget>[];
    var at = 0;
    while (at < all.length) {
      final row = all[at];
      final below = _below(all, at);
      final open =
          !row.workflow ||
          (_open[row.key] ?? (row.active || below.any((row) => row.active)));
      rows.add(
        _SubagentRow(
          key: ValueKey(row.key),
          row: row,
          model: _model(row.model),
          open: row.workflow ? open : null,
          onToggle: () => _toggle(row.key, open),
          stopping: _stopping.contains(row.stop),
          onOpen: row.threadId == null
              ? null
              : (intent) => unawaited(
                  widget.state.thread.openRelated(
                    row.threadId!,
                    intent: intent,
                  ),
                ),
          remote: _remote(row),
          onStop: row.stop == null ? null : () => unawaited(_stop(row.stop!)),
        ),
      );
      if (!row.workflow) {
        at++;
        continue;
      }
      if (open) rows.addAll(_phases(row, below));
      at += below.length + 1;
    }
    return rows;
  }

  List<Widget> _phases(BridgeSubagent workflow, List<BridgeSubagent> below) {
    final groups = <({String? phase, List<BridgeSubagent> rows})>[];
    for (final row in below) {
      final member = row.depth == workflow.depth + 1;
      if (groups.isEmpty || (member && row.phase != groups.last.phase)) {
        groups.add((phase: row.phase, rows: [row]));
      } else {
        groups.last.rows.add(row);
      }
    }
    final widgets = <Widget>[];
    for (final (:phase, :rows) in groups) {
      if (phase == null) {
        widgets.addAll(_rows(rows));
        continue;
      }
      final members = [
        for (final row in rows)
          if (row.depth == workflow.depth + 1) row,
      ];
      final key = '${workflow.key} $phase';
      final open = _open[key] ?? members.any((row) => row.active);
      widgets.add(
        _PhaseRow(
          title: phase,
          depth: workflow.depth + 1,
          members: members,
          open: open,
          onToggle: () => _toggle(key, open),
        ),
      );
      if (open) widgets.addAll(_rows(rows));
    }
    return widgets;
  }

  String? _model(String? slug) {
    if (slug == null) return null;
    for (final provider in widget.state.thread.providers.value) {
      for (final model in provider.models) {
        if (model.id == slug) return model.chipName;
      }
    }
    return slug;
  }

  static String _summary(List<BridgeSubagent> all) {
    final counted = [
      for (final row in all)
        if (!row.workflow) row,
    ];
    int count(bool Function(BridgeSubagent row) test) =>
        counted.where(test).length;
    final counts = {
      'working': count((row) => row.active),
      'done': count((row) => row.state == .done),
      'failed': count((row) => row.failed),
      'stopped': count((row) => row.state == .stopped),
      'idle': count(
        (row) => !row.active && (row.state == .idle || row.state == .waiting),
      ),
    };
    return [
      for (final MapEntry(:key, :value) in counts.entries)
        if (value > 0) '$value $key',
      plural(counted.length, 'subagent'),
    ].join(' · ');
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final thread = widget.state.thread;
    return ListenableBuilder(
      listenable: .merge([
        thread.lineage,
        thread.providers,
        widget.state.recent,
      ]),
      builder: (context, _) {
        final all = thread.lineage.value?.subagents;
        if (all == null || all.isEmpty) {
          return Center(
            child: Text(
              all == null ? 'Loading…' : 'No subagents yet',
              style: compactStyle(ws.textMuted),
            ),
          );
        }
        return Column(
          crossAxisAlignment: .stretch,
          children: [
            Expanded(
              child: ListView(
                padding: const .all(WsMetrics.space2),
                children: _rows(all),
              ),
            ),
            Container(
              padding: const .symmetric(
                horizontal: WsMetrics.space4,
                vertical: WsMetrics.space2,
              ),
              decoration: BoxDecoration(
                border: Border(top: BorderSide(color: ws.border)),
              ),
              child: Text(_summary(all), style: smallStyle(ws.textMuted)),
            ),
          ],
        );
      },
    );
  }
}

double _indent(int depth) =>
    WsMetrics.space3 + math.min(depth, 3) * WsMetrics.space6;

String? _elapsed(int? started, int? ended) {
  if (started == null) return null;
  final until = ended ?? DateTime.now().millisecondsSinceEpoch;
  return formatWorkingDuration(until - started);
}

class const _SubagentRow({
  super.key,
  required final BridgeSubagent row,
  required final String? model,
  required final bool? open,
  required final VoidCallback onToggle,
  required final bool stopping,
  required final ValueChanged<SideThreadIntent>? onOpen,
  required final ({String? title, VoidCallback open})? remote,
  required final VoidCallback? onStop,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final meta = [?model, ?row.branch, ?row.detail].join(' · ');
    final updated = row.active ? null : row.updatedMs;
    final toggle = open;
    final title = remote?.title ?? row.title;
    return SideThreadTrigger(
      onOpen: onOpen,
      builder: (context, beside) => _button(
        context,
        title,
        meta,
        updated,
        toggle,
        beside ?? remote?.open,
      ),
    );
  }

  Widget _button(
    BuildContext context,
    String title,
    String meta,
    int? updated,
    bool? toggle,
    VoidCallback? open,
  ) {
    final ws = context.ws;
    return ChromeButton(
      label: '$title, ${SubagentStatus.of(row)}',
      tooltip: remote == null
          ? open == null
                ? null
                : '$title\nOpen subagent'
          : '$title\nOpen on ${row.place}',
      cursor: open == null
          ? SystemMouseCursors.basic
          : SystemMouseCursors.click,
      onPressed: open ?? () {},
      builder: (context, hovered, focused) => Container(
        padding: .fromLTRB(
          _indent(row.depth),
          WsMetrics.space2,
          WsMetrics.space2,
          WsMetrics.space2,
        ),
        decoration: roundedBox(
          (hovered || focused) && open != null ? ws.hover : null,
        ),
        child: Row(
          spacing: WsMetrics.space3,
          children: [
            Icon(
              row.workflow ? LucideIcons.workflow : LucideIcons.bot,
              size: WsMetrics.iconMd,
              color: ws.textFaint,
            ),
            Expanded(
              child: Column(
                crossAxisAlignment: .stretch,
                children: [
                  Row(
                    spacing: WsMetrics.space2,
                    children: [
                      Expanded(
                        child: Row(
                          spacing: WsMetrics.space2,
                          children: [
                            Flexible(
                              child: Text(
                                title,
                                maxLines: 1,
                                overflow: .ellipsis,
                                style: compactStyle(
                                  ws.text,
                                  WsMetrics.fwMedium,
                                ),
                              ),
                            ),
                            if (row.place case final place?)
                              Text(
                                'on $place',
                                style: smallStyle(ws.textMuted),
                              ),
                            if (row.children > 0) ...[
                              Icon(
                                LucideIcons.gitFork,
                                size: WsMetrics.iconSm,
                                color: ws.textFaint,
                              ),
                              Text(
                                '${row.children}',
                                style: smallStyle(ws.textMuted),
                              ),
                            ],
                          ],
                        ),
                      ),
                      SubagentStatus(row),
                    ],
                  ),
                  if (meta.isNotEmpty || updated != null)
                    Row(
                      spacing: WsMetrics.space2,
                      children: [
                        Expanded(
                          child: Text(
                            meta,
                            maxLines: 1,
                            overflow: .ellipsis,
                            style: smallStyle(
                              row.failed ? ws.danger : ws.textMuted,
                            ),
                          ),
                        ),
                        if (updated != null)
                          Text(
                            formatAgo(updated, .now()),
                            style: smallStyle(ws.textFaint),
                          ),
                      ],
                    ),
                ],
              ),
            ),
            if (onStop case final stop?)
              LiquidIconButton(
                icon: LucideIcons.square,
                tooltip: row.workflow
                    ? 'Stop entire workflow'
                    : 'Stop subagent',
                semanticsLabel: row.workflow
                    ? 'Stop entire workflow'
                    : 'Stop subagent ${row.title}',
                onPressed: stopping ? null : stop,
                disabledReason: 'Stopping…',
              ),
            if (toggle != null)
              LiquidIconButton(
                icon: toggle
                    ? LucideIcons.chevronDown
                    : LucideIcons.chevronRight,
                tooltip: '${toggle ? 'Collapse' : 'Expand'} ${row.title}',
                onPressed: onToggle,
              ),
          ],
        ),
      ),
    );
  }
}

class const _PhaseRow({
  required final String title,
  required final int depth,
  required final List<BridgeSubagent> members,
  required final bool open,
  required final VoidCallback onToggle,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final settled = members.where((row) => !row.active).length;
    final started = [for (final row in members) ?row.startedMs];
    final ended = [for (final row in members) ?row.endedMs];
    final running = settled < members.length;
    return ChromeButton(
      label: '$title, $settled of ${members.length}',
      expanded: open,
      onPressed: onToggle,
      builder: (context, hovered, focused) => Container(
        height: WsMetrics.rowMenu,
        padding: .only(left: _indent(depth), right: WsMetrics.space3),
        decoration: roundedBox(hovered || focused ? ws.hover : null),
        child: Row(
          spacing: WsMetrics.space2,
          children: [
            Icon(
              open ? LucideIcons.chevronDown : LucideIcons.chevronRight,
              size: WsMetrics.iconSm,
              color: ws.textFaint,
            ),
            Expanded(
              child: Text(
                title,
                maxLines: 1,
                overflow: .ellipsis,
                style: smallStyle(ws.textMuted),
              ),
            ),
            Ticking(
              active: running && started.isNotEmpty,
              since: started.isEmpty ? null : started.reduce(math.min),
              builder: (context) => Text(
                [
                  '$settled/${members.length}',
                  ?_elapsed(
                    started.isEmpty ? null : started.reduce(math.min),
                    running || ended.isEmpty ? null : ended.reduce(math.max),
                  ),
                ].join(' · '),
                style: smallStyle(ws.textMuted),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class const SubagentStatus(final BridgeSubagent row, {super.key})
    extends StatelessWidget {
  static String of(BridgeSubagent row) => switch (row.ask) {
    .approval => 'Needs approval',
    .input => 'Needs input',
    null when row.cached => 'Cached',
    null => switch (row.state) {
      .queued => 'Queued',
      .running => 'Running',
      .waiting => 'Waiting',
      .done => 'Done',
      .failed => 'Failed',
      .stopped => 'Stopped',
      .idle => 'Idle',
    },
  };

  Color _statusColor(WsPalette ws) => row.ask != null
      ? ws.warning
      : row.failed
      ? ws.danger
      : ws.textMuted;

  @override
  Widget build(BuildContext context) => Ticking(
    active: row.active && row.startedMs != null,
    since: row.startedMs,
    builder: (context) {
      final ws = context.ws;
      final elapsed = row.cached ? null : _elapsed(row.startedMs, row.endedMs);
      final labelled =
          row.active ||
          row.failed ||
          row.ask != null ||
          row.state == .waiting ||
          elapsed == null;
      return Text.rich(
        TextSpan(
          children: [
            if (labelled)
              TextSpan(
                text: of(row),
                style: TextStyle(color: _statusColor(ws)),
              ),
            if (labelled && elapsed != null) const TextSpan(text: ' · '),
            if (elapsed != null) TextSpan(text: elapsed),
          ],
        ),
        style: smallStyle(ws.textMuted),
      );
    },
  );
}
