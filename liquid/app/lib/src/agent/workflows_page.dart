import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/workflows.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

const _active = {'running', 'waiting', 'paused'};

class WorkflowsPage extends StatefulWidget {
  const WorkflowsPage({super.key, required this.state, required this.onClose});

  final SessionState state;
  final VoidCallback onClose;

  @override
  State<WorkflowsPage> createState() => _WorkflowsPageState();
}

class _WorkflowsPageState extends State<WorkflowsPage> {
  String _filter = 'all';
  late final Future<List<BridgeWorkflowRun>?> _runs = _read();
  String? _open;
  Future<BridgeWorkflowDetail?>? _detail;

  Future<List<BridgeWorkflowRun>?> _read() {
    final host = widget.state.startHost;
    if (host == null) return Future.value(null);
    return host.workflowRuns().then<List<BridgeWorkflowRun>?>(
      (runs) => runs,
      onError: (Object error) {
        widget.state.notify(
          NoticeLevel.error,
          'Could not load workflow runs. $error',
        );
        return null;
      },
    );
  }

  void _openRun(String runId) {
    final host = widget.state.startHost;
    setState(() {
      _open = runId;
      _detail = host
          ?.workflowRun(runId)
          .then<BridgeWorkflowDetail?>(
            (detail) => detail,
            onError: (Object error) {
              widget.state.notify(
                NoticeLevel.error,
                'Could not read this run. $error',
              );
              return null;
            },
          );
    });
  }

  bool _shown(BridgeWorkflowRun run) => switch (_filter) {
    'active' => _active.contains(run.status),
    'ended' => !_active.contains(run.status),
    _ => true,
  };

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final open = _open;
    return ColoredBox(
      color: ws.canvas,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Container(
            height: 38,
            padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space4),
            decoration: BoxDecoration(
              border: Border(bottom: BorderSide(color: ws.border)),
            ),
            child: Row(
              spacing: WsMetrics.space2,
              children: [
                if (open != null)
                  LiquidIconButton(
                    icon: LucideIcons.arrowLeft,
                    tooltip: 'Back to the list',
                    onPressed: () => setState(() => _open = null),
                  ),
                Text(
                  'Workflows',
                  style: TextStyle(
                    fontWeight: WsMetrics.fwMedium,
                    color: ws.text,
                  ),
                ),
                const Spacer(),
                LiquidIconButton(
                  icon: LucideIcons.x,
                  tooltip: 'Close',
                  onPressed: widget.onClose,
                ),
              ],
            ),
          ),
          if (open == null)
            Padding(
              padding: const EdgeInsets.all(WsMetrics.space4),
              child: Segments<String>(
                options: const [
                  ('all', 'All'),
                  ('active', 'Active'),
                  ('ended', 'Ended'),
                ],
                selected: _filter,
                onSelect: (value) => setState(() => _filter = value),
              ),
            ),
          Expanded(child: open == null ? _list(context) : _detailView(context)),
        ],
      ),
    );
  }

  Widget _list(BuildContext context) => FutureBuilder<List<BridgeWorkflowRun>?>(
    future: _runs,
    builder: (context, snapshot) {
      if (snapshot.connectionState != ConnectionState.done) {
        return const _Notice('Loading workflow runs');
      }
      final runs = snapshot.data;
      if (runs == null) return const _Notice('Could not load workflow runs');
      if (runs.isEmpty) return const _Notice('No workflow runs yet');
      final shown = runs.where(_shown).toList();
      if (shown.isEmpty) return const _Notice('No run matches the filter.');
      return ListView(
        children: [
          for (final run in shown)
            _RunRow(run: run, onTap: () => _openRun(run.runId)),
        ],
      );
    },
  );

  Widget _detailView(BuildContext context) =>
      FutureBuilder<BridgeWorkflowDetail?>(
        future: _detail,
        builder: (context, snapshot) {
          if (snapshot.connectionState != ConnectionState.done) {
            return const _Notice('Loading…');
          }
          final detail = snapshot.data;
          if (detail == null) return const _Notice('Could not read this run.');
          final ws = context.ws;
          return ListView(
            padding: const EdgeInsets.all(WsMetrics.space4),
            children: [
              Text(
                detail.run.title,
                style: TextStyle(
                  fontSize: WsMetrics.fsCompact,
                  fontWeight: WsMetrics.fwMedium,
                  color: ws.text,
                ),
              ),
              const SizedBox(height: WsMetrics.space1),
              Text(
                _meta(detail.run),
                style: TextStyle(
                  fontSize: WsMetrics.fsSmall,
                  color: ws.textMuted,
                ),
              ),
              for (final step in detail.steps)
                Padding(
                  padding: const EdgeInsets.only(top: WsMetrics.space3),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        step.name,
                        style: TextStyle(
                          fontSize: WsMetrics.fsCompact,
                          color: ws.text,
                        ),
                      ),
                      Text(
                        [
                          step.kind,
                          step.status,
                          if (step.attempts > 1) '${step.attempts} attempts',
                        ].join(' · '),
                        style: TextStyle(
                          fontSize: WsMetrics.fsSmall,
                          color: ws.textMuted,
                        ),
                      ),
                      if (step.detail case final detail?)
                        Text(
                          detail,
                          style: TextStyle(
                            fontSize: WsMetrics.fsSmall,
                            color: ws.textMuted,
                          ),
                        ),
                    ],
                  ),
                ),
            ],
          );
        },
      );
}

String _meta(BridgeWorkflowRun run) {
  final updated = DateTime.tryParse(run.updated);
  return [
    run.workflow,
    run.status,
    ?run.detail,
    if (updated != null)
      formatAgo(updated.millisecondsSinceEpoch, DateTime.now()),
  ].join(' · ');
}

class _RunRow extends StatelessWidget {
  const _RunRow({required this.run, required this.onTap});

  final BridgeWorkflowRun run;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return InkWell(
      onTap: onTap,
      hoverColor: ws.hover,
      child: Padding(
        padding: const EdgeInsets.symmetric(
          horizontal: WsMetrics.space4,
          vertical: WsMetrics.space2,
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              run.title,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: WsMetrics.fsCompact,
                fontWeight: WsMetrics.fwMedium,
                color: ws.text,
              ),
            ),
            Text(
              _meta(run),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: WsMetrics.fsSmall,
                color: ws.textMuted,
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _Notice extends StatelessWidget {
  const _Notice(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Center(
    child: Padding(
      padding: const EdgeInsets.all(WsMetrics.space4),
      child: Text(text, style: TextStyle(color: context.ws.textMuted)),
    ),
  );
}
