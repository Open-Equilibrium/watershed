import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/workflows.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'workflow_definitions.dart';
import 'workflow_question.dart';

const _active = {'running', 'waiting', 'paused'};
const _stopped = {'failed', 'paused'};

String pausedNext(BridgeWorkflowDetail detail, DateTime now) {
  if (detail.retired) {
    return 'cannot go on until its workflow version is registered again';
  }
  final resumes = switch (detail.resumesAt) {
    final at? => DateTime.tryParse(at),
    null => null,
  };
  if (resumes == null) return 'waits for you to resume it';
  final left = resumes.difference(now);
  return left > Duration.zero
      ? 'tries again by itself in ${formatDuration(left.inMilliseconds)}'
      : 'about to try again by itself';
}

enum _View { runs, queue, definitions }

class WorkflowsPage extends StatefulWidget {
  const WorkflowsPage({
    super.key,
    required this.state,
    required this.onClose,
    this.onOpenLabs,
  });

  final SessionState state;
  final VoidCallback onClose;
  final VoidCallback? onOpenLabs;

  @override
  State<WorkflowsPage> createState() => _WorkflowsPageState();
}

class _WorkflowsPageState extends State<WorkflowsPage> {
  String _filter = 'all';
  _View _view = _View.runs;
  bool? _on;
  BridgeWorkflowInbox? _inbox;
  bool _inboxFailed = false;
  int _inboxReads = 0;
  String? _open;
  BridgeWorkflowDetail? _detail;
  bool _detailFailed = false;
  int _detailReads = 0;
  bool _busy = false;
  String? _file;
  final _editing = ValueNotifier(false);
  final _answered =
      <String, ({BridgeWorkflowQuestion question, String choice})>{};

  HostBackend? get _host => widget.state.startHost;

  @override
  void initState() {
    super.initState();
    unawaited(_start());
  }

  @override
  void dispose() {
    _editing.dispose();
    super.dispose();
  }

  Future<void> _leave(VoidCallback then) async {
    if (_editing.value) {
      final leave =
          await showDialog<bool>(
            context: context,
            builder: (context) => const DangerDialog(
              title:
                  'Leave without saving? Your changes to this file are lost.',
              action: 'Leave',
              children: [],
            ),
          ) ??
          false;
      if (!leave || !mounted) return;
    }
    then();
  }

  Future<void> _start() async {
    final host = _host;
    var on = true;
    if (host != null) {
      try {
        on = (await host.hostSettings()).workflows;
      } on Object {
        on = true;
      }
    }
    if (!mounted) return;
    setState(() => _on = on);
    if (on) await _readInbox();
  }

  Future<void> _readInbox() async {
    final host = _host;
    if (host == null) {
      setState(() => _inboxFailed = true);
      return;
    }
    final read = ++_inboxReads;
    try {
      final inbox = await host.workflowRuns();
      if (!mounted || read != _inboxReads) return;
      setState(() {
        _inbox = inbox;
        _inboxFailed = false;
      });
    } on Object catch (error) {
      if (!mounted || read != _inboxReads) return;
      widget.state.notify(
        NoticeLevel.error,
        'Could not load workflow runs. $error',
      );
      setState(() => _inboxFailed = _inbox == null);
    }
  }

  Future<void> _readDetail(String runId) async {
    final host = _host;
    if (host == null) return;
    final read = ++_detailReads;
    try {
      final detail = await host.workflowRun(runId);
      if (!mounted || read != _detailReads || _open != runId) return;
      setState(() {
        _detail = detail;
        _detailFailed = false;
      });
    } on Object catch (error) {
      if (!mounted || read != _detailReads || _open != runId) return;
      widget.state.notify(NoticeLevel.error, 'Could not read this run. $error');
      setState(() => _detailFailed = _detail == null);
    }
  }

  void _openRun(String runId) {
    setState(() {
      _open = runId;
      _detail = null;
      _detailFailed = false;
    });
    unawaited(_readDetail(runId));
  }

  void _closeRun() {
    setState(() => _open = null);
    unawaited(_readInbox());
  }

  void _show(_View view) {
    if (view == _view) return;
    setState(() {
      _view = view;
      _open = null;
      _file = null;
    });
    if (view != _View.definitions) unawaited(_readInbox());
  }

  Future<String?> _answer(
    BridgeWorkflowQuestion question,
    String choice,
    String? reason,
  ) async {
    final host = _host;
    if (host == null) return 'Not connected';
    try {
      await host.answerWorkflow(question.runId, question.name, choice, reason);
    } on Object catch (error) {
      return '$error';
    }
    if (!mounted) return null;
    setState(
      () => _answered[questionKey(question)] = (
        question: question,
        choice: choice,
      ),
    );
    if (_open case final open?) {
      unawaited(_readDetail(open));
    } else {
      unawaited(_readInbox());
    }
    return null;
  }

  Future<void> _act(
    String failure,
    Future<void> Function(HostBackend host, String runId) action,
  ) async {
    final host = _host;
    final open = _open;
    if (host == null || open == null || _busy) return;
    setState(() => _busy = true);
    try {
      await action(host, open);
    } on Object catch (error) {
      widget.state.notify(NoticeLevel.error, '$failure. $error');
    }
    if (!mounted) return;
    setState(() => _busy = false);
    unawaited(_readDetail(open));
  }

  Future<void> _cancel(BridgeWorkflowRun run) async {
    if (_busy) return;
    setState(() => _busy = true);
    final confirmed =
        await showDialog<bool>(
          context: context,
          builder: (context) => DangerDialog(
            title:
                'Cancel ${run.title}? Its agents stop and the run cannot be resumed.',
            action: 'Cancel run',
            children: const [],
          ),
        ) ??
        false;
    if (!mounted) return;
    setState(() => _busy = false);
    if (!confirmed) return;
    await _act(
      'Could not cancel the run',
      (host, runId) => host.cancelWorkflow(runId),
    );
  }

  bool _shown(BridgeWorkflowRun run) => switch (_filter) {
    'active' => _active.contains(run.status),
    'ended' => !_active.contains(run.status),
    _ => true,
  };

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return ColoredBox(
      color: ws.canvas,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _header(context),
          Expanded(child: _body(context)),
        ],
      ),
    );
  }

  Widget _header(BuildContext context) {
    final ws = context.ws;
    final title = TextStyle(fontWeight: WsMetrics.fwMedium, color: ws.text);
    final crumb = TextStyle(color: ws.textMuted);
    final editing = _view == _View.definitions;
    final file = _file;
    return Container(
      height: 44,
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space4),
      decoration: BoxDecoration(
        border: Border(bottom: BorderSide(color: ws.border)),
      ),
      child: Row(
        spacing: WsMetrics.space2,
        children: [
          if (_open != null && !editing)
            LiquidIconButton(
              icon: LucideIcons.arrowLeft,
              tooltip: 'Back to the list',
              onPressed: _closeRun,
            ),
          if (editing) ...[
            _Crumb(
              'Workflows',
              style: crumb,
              onTap: () => _leave(() => _show(_View.runs)),
            ),
            Text('/', style: crumb),
            if (file == null)
              Text('Definitions', style: title)
            else ...[
              _Crumb(
                'Definitions',
                style: crumb,
                onTap: () => _leave(() => setState(() => _file = null)),
              ),
              Text('/', style: crumb),
              Flexible(
                child: Text(
                  file,
                  overflow: TextOverflow.ellipsis,
                  style: title.copyWith(
                    fontFamily: WsMetrics.fontMono.first,
                    fontFamilyFallback: WsMetrics.fontMono,
                  ),
                ),
              ),
            ],
          ] else
            Text('Workflows', style: title),
          const Spacer(),
          if (_on == true && !editing) ...[
            Segments<_View>(
              dense: true,
              options: const [
                (_View.queue, 'Needs you'),
                (_View.runs, 'All runs'),
              ],
              selected: _view,
              onSelect: _show,
            ),
            SecondaryButton(
              label: 'Definitions',
              icon: LucideIcons.filePlus,
              onPressed: () => _show(_View.definitions),
            ),
          ],
          LiquidIconButton(
            icon: LucideIcons.x,
            tooltip: 'Close',
            onPressed: () => _leave(widget.onClose),
          ),
        ],
      ),
    );
  }

  Widget _body(BuildContext context) {
    final on = _on;
    if (on == null) return const _Notice('Loading workflow runs…');
    if (!on) return _Off(onOpenLabs: widget.onOpenLabs);
    if (_view == _View.definitions) {
      final host = _host;
      if (host == null) return const _Notice('No environment connected');
      return WorkflowDefinitionsView(
        host: host,
        file: _file,
        onOpen: (file) => setState(() => _file = file),
        dirty: _editing,
      );
    }
    if (_open != null) return _detailView(context);
    final inbox = _inbox;
    if (inbox == null) {
      return _Notice(
        _inboxFailed
            ? 'Could not load workflow runs'
            : 'Loading workflow runs…',
      );
    }
    return _view == _View.queue ? _queue(inbox) : _list(inbox);
  }

  String? _runTitle(BridgeWorkflowInbox inbox, String runId) =>
      inbox.runs.where((run) => run.runId == runId).firstOrNull?.title;

  Widget _question(BridgeWorkflowQuestion question, String? runTitle) =>
      WorkflowQuestionCard(
        key: ValueKey(questionKey(question)),
        question: question,
        runTitle: runTitle,
        answered: switch (_answered[questionKey(question)]) {
          final answered? =>
            question.choices
                    .where((choice) => choice.value == answered.choice)
                    .firstOrNull
                    ?.shown ??
                answered.choice,
          null => null,
        },
        onAnswer: (choice, reason) => _answer(question, choice, reason),
      );

  Widget _queue(BridgeWorkflowInbox inbox) {
    final open = inbox.questions;
    final listed = {for (final question in open) questionKey(question)};
    final done = [
      for (final MapEntry(:key, :value) in _answered.entries)
        if (!listed.contains(key)) value.question,
    ];
    final waiting = open
        .where((question) => !_answered.containsKey(questionKey(question)))
        .length;
    return ListView(
      padding: const EdgeInsets.all(WsMetrics.space4),
      children: [
        for (final question in [...open, ...done])
          _question(question, _runTitle(inbox, question.runId)),
        if (waiting == 0)
          _Notice(_answered.isEmpty ? 'Nothing waits on you.' : 'Queue clear.'),
      ],
    );
  }

  Widget _list(BridgeWorkflowInbox inbox) {
    final runs = inbox.runs;
    final shown = runs.where(_shown).toList();
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.all(WsMetrics.space4),
          child: Align(
            alignment: Alignment.centerLeft,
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
        ),
        Expanded(
          child: runs.isEmpty
              ? const _Notice('No workflow runs yet')
              : shown.isEmpty
              ? const _Notice('No run matches the filter.')
              : ListView(
                  children: [
                    for (final run in shown)
                      _RunRow(run: run, onTap: () => _openRun(run.runId)),
                  ],
                ),
        ),
      ],
    );
  }

  Widget _detailView(BuildContext context) {
    final detail = _detail;
    if (detail == null) {
      return _Notice(_detailFailed ? 'Could not read this run.' : 'Loading…');
    }
    final ws = context.ws;
    final run = detail.run;
    final muted = TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textMuted);
    final paused = run.status == 'paused';
    return ListView(
      padding: const EdgeInsets.all(WsMetrics.space4),
      children: [
        Row(
          spacing: WsMetrics.space2,
          children: [
            Expanded(
              child: Text(
                run.title,
                style: TextStyle(
                  fontSize: WsMetrics.fsCompact,
                  fontWeight: WsMetrics.fwMedium,
                  color: ws.text,
                ),
              ),
            ),
            if (run.ended == null)
              Tooltip(
                message: 'Cancel run',
                child: SecondaryButton(
                  label: 'Stop',
                  icon: LucideIcons.square,
                  color: ws.danger,
                  onPressed: _busy ? null : () => _cancel(run),
                  disabledReason: 'Wait until the last action finishes',
                ),
              ),
          ],
        ),
        const SizedBox(height: WsMetrics.space1),
        Text(_meta(run, withDetail: !paused), style: muted),
        if (paused)
          _PauseCard(
            detail: detail,
            busy: _busy,
            onResume: () => _act(
              'Could not resume the run',
              (host, runId) => host.resumeWorkflow(runId),
            ),
          ),
        if (detail.questions.isNotEmpty)
          const SizedBox(height: WsMetrics.space3),
        for (final question in detail.questions) _question(question, null),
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
                    switch (step.ahead) {
                      final ahead? when step.status == 'queued' && ahead > 0 =>
                        'queued, $ahead ahead',
                      _ => step.status,
                    },
                    if (step.attempts > 1) '${step.attempts} attempts',
                  ].join(' · '),
                  style: muted,
                ),
                if (step.detail case final detail?) Text(detail, style: muted),
              ],
            ),
          ),
      ],
    );
  }
}

String _meta(BridgeWorkflowRun run, {bool withDetail = true}) {
  final updated = DateTime.tryParse(run.updated);
  return [
    run.workflow,
    run.status,
    if (withDetail) ?run.detail,
    if (updated != null)
      formatAgo(updated.millisecondsSinceEpoch, DateTime.now()),
  ].join(' · ');
}

class _PauseCard extends StatelessWidget {
  const _PauseCard({
    required this.detail,
    required this.busy,
    required this.onResume,
  });

  final BridgeWorkflowDetail detail;
  final bool busy;
  final VoidCallback onResume;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final steps = detail.steps;
    final at = steps.lastIndexWhere((step) => _stopped.contains(step.status));
    final step = at < 0 ? null : steps[at];
    final kept = steps
        .take(at < 0 ? 0 : at)
        .any((step) => step.status == 'completed');
    final updated = DateTime.tryParse(detail.run.updated);
    final now = DateTime.now();
    final muted = TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textMuted);
    return Container(
      margin: const EdgeInsets.only(top: WsMetrics.space3),
      padding: const EdgeInsets.all(WsMetrics.space3),
      decoration: BoxDecoration(
        border: Border.all(color: ws.danger.withValues(alpha: 0.4)),
        borderRadius: BorderRadius.circular(WsMetrics.radiusLg),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: WsMetrics.space2,
        children: [
          Row(
            spacing: WsMetrics.space2,
            children: [
              Icon(LucideIcons.x, size: 14, color: ws.danger),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      step == null ? 'Paused' : 'Paused at ${step.name}',
                      style: TextStyle(
                        fontSize: WsMetrics.fsCompact,
                        fontWeight: WsMetrics.fwMedium,
                        color: ws.text,
                      ),
                    ),
                    Text(
                      [
                        if (step != null && step.attempts > 1)
                          'try ${step.attempts}',
                        if (updated != null)
                          formatAgo(updated.millisecondsSinceEpoch, now),
                        pausedNext(detail, now),
                      ].join(' · '),
                      style: muted,
                    ),
                  ],
                ),
              ),
              PrimaryButton(
                label: 'Resume',
                onPressed: busy ? null : onResume,
                disabledReason: 'Wait until the last action finishes',
              ),
            ],
          ),
          if (detail.run.detail case final reason?)
            Text(
              reason,
              style: TextStyle(fontSize: WsMetrics.fsCompact, color: ws.text),
            ),
          if (kept)
            Text(
              'Only the failed step runs again; what finished before it is kept.',
              style: muted,
            ),
        ],
      ),
    );
  }
}

class _Off extends StatelessWidget {
  const _Off({required this.onOpenLabs});

  final VoidCallback? onOpenLabs;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = TextStyle(fontSize: WsMetrics.fsCompact, color: ws.textMuted);
    return Center(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        spacing: WsMetrics.space1,
        children: [
          Text(
            'Workflows are off',
            style: TextStyle(fontWeight: WsMetrics.fwMedium, color: ws.text),
          ),
          Wrap(
            children: [
              Text('Turn them on for this server in ', style: muted),
              if (onOpenLabs case final open?)
                _Crumb(
                  'Settings → Labs',
                  style: muted.copyWith(
                    color: ws.text,
                    decoration: TextDecoration.underline,
                  ),
                  onTap: open,
                )
              else
                Text('Settings → Labs', style: muted),
              Text('.', style: muted),
            ],
          ),
        ],
      ),
    );
  }
}

class _Crumb extends StatelessWidget {
  const _Crumb(this.text, {required this.style, required this.onTap});

  final String text;
  final TextStyle style;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => MouseRegion(
    cursor: SystemMouseCursors.click,
    child: GestureDetector(
      onTap: onTap,
      child: Text(text, style: style),
    ),
  );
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
