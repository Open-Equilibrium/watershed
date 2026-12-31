import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../confirm.dart';
import '../controls.dart';
import '../owns.dart';
import '../format.dart';
import '../rust/api/workflows.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../text.dart';
import '../theme/icons.dart';
import '../theme/text_figures.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agent_ask.dart';
import 'failures.dart';
import 'git_list.dart';
import 'page_notice.dart';
import 'workflow_definitions.dart';
import 'workflow_ask.dart';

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
  return left > .zero
      ? 'tries again by itself in ${formatDuration(left.inMilliseconds)}'
      : 'about to try again by itself';
}

enum _View() {
  runs,
  queue,
  definitions,
}

class const WorkflowsPage({
  super.key,
  required final SessionState state,
  required final VoidCallback onClose,
  final VoidCallback? onOpenLabs,
  final ValueListenable<Object?>? settings,
}) extends StatefulWidget {
  @override
  State<WorkflowsPage> createState() => _WorkflowsPageState();
}

class _WorkflowsPageState() extends State<WorkflowsPage> with Owns {
  String _filter = 'all';
  _View _view = .runs;
  bool? _on;
  BridgeWorkflowInbox? _inbox;
  bool _inboxFailed = false;
  String? _open;
  BridgeWorkflowDetail? _detail;
  bool _detailFailed = false;
  int _detailReads = 0;
  bool _busy = false;
  String? _file;
  final _answered =
      <String, ({BridgeWorkflowQuestion question, String choice})>{};

  HostBackend? _host;
  StreamSubscription<BridgeWorkflowInbox>? _watch;

  void _stop() {
    unawaited(_watch?.cancel());
    _watch = null;
  }

  void _follow(HostBackend host) {
    _stop();
    _watch = host.workflows().listen(
      (inbox) {
        setState(() {
          _inbox = inbox;
          _inboxFailed = false;
        });
        if (_open case final run?) unawaited(_readDetail(run));
      },
      onError: (Object error) {
        widget.state.failed('Could not load workflow runs', error);
        setState(() => _inboxFailed = true);
      },
    );
  }

  @override
  void dispose() {
    _stop();
    super.dispose();
  }

  void _connect() {
    final host = widget.state.startHost;
    if (_on != null && !_inboxFailed && identical(host, _host)) return;
    _stop();
    _detailReads++;
    setState(() {
      _host = host;
      _on = null;
      _inboxFailed = host == null;
      _inbox = null;
      _detail = null;
      _open = _file = null;
      _answered.clear();
    });
    unawaited(_start());
  }

  @override
  void initState() {
    super.initState();
    listen(widget.settings, _settingsChanged);
    listen(widget.state.hostProblems, _connect);
    _connect();
  }

  void _settingsChanged() {
    _stop();
    if (widget.settings?.value == null) unawaited(_start());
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
    if (!mounted || !identical(host, _host)) return;
    setState(() => _on = on);
    if (on && host != null) _follow(host);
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
      widget.state.failed('Could not read this run', error);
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
  }

  void _show(_View view) {
    if (view == _view) return;
    setState(() {
      _view = view;
      _open = null;
      _file = null;
    });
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
      return 'Could not answer: ${messageOf(error)}';
    }
    if (!mounted || !identical(host, _host)) return null;
    setState(
      () => _answered[questionKey(question)] = (
        question: question,
        choice: choice,
      ),
    );
    if (_open case final open?) unawaited(_readDetail(open));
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
    await widget.state.reported(failure, () async {
      await action(host, open);
    });
    if (!mounted) return;
    setState(() => _busy = false);
    if (_open == open) unawaited(_readDetail(open));
  }

  Future<void> _cancel(WorkflowRunSummary run) async {
    if (_busy) return;
    setState(() => _busy = true);
    final confirmed = await confirmDanger(
      context,
      title:
          'Cancel ${run.title}? Its agents stop and the run cannot be resumed.',
      action: 'Cancel run',
    );
    if (!mounted) return;
    setState(() => _busy = false);
    if (!confirmed || _detail?.run.runId != run.runId) return;
    await _act(
      'Could not cancel the run',
      (host, runId) => host.cancelWorkflow(runId),
    );
  }

  bool _shown(WorkflowRunSummary run) => switch (_filter) {
    'active' => _active.contains(run.status),
    'ended' => !_active.contains(run.status),
    _ => true,
  };

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return ColoredBox(
      color: ws.card,
      child: Column(
        crossAxisAlignment: .stretch,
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
    final editing = _view == .definitions;
    final file = _file;
    return Container(
      height: 44,
      padding: const .symmetric(horizontal: WsMetrics.space4),
      decoration: ruledBox(ws),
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
            _Crumb('Workflows', style: crumb, onTap: () => _show(.runs)),
            Text('/', style: crumb),
            if (file == null)
              Text('Definitions', style: title)
            else ...[
              _Crumb(
                'Definitions',
                style: crumb,
                onTap: () => setState(() => _file = null),
              ),
              Text('/', style: crumb),
              Flexible(
                child: Text(file, overflow: .ellipsis, style: title.mono),
              ),
            ],
          ] else
            Text('Workflows', style: title),
          const Spacer(),
          if (_on == true && !editing) ...[
            Segments<_View>(
              dense: true,
              options: const [(.queue, 'Needs you'), (.runs, 'All runs')],
              selected: _view,
              onSelect: _show,
            ),
            if (MediaQuery.sizeOf(context).width < 480)
              LiquidIconButton(
                icon: LucideIcons.filePlus,
                tooltip: 'Definitions',
                onPressed: () => _show(.definitions),
              )
            else
              SecondaryButton(
                label: 'Definitions',
                icon: LucideIcons.filePlus,
                onPressed: () => _show(.definitions),
              ),
          ],
          LiquidIconButton(
            icon: LucideIcons.x,
            tooltip: 'Close',
            onPressed: widget.onClose,
          ),
        ],
      ),
    );
  }

  Widget _body(BuildContext context) {
    final on = _on;
    if (on == null) return const PageNotice('Loading workflow runs…');
    if (!on) return _Off(onOpenLabs: widget.onOpenLabs);
    if (_view == .definitions) {
      final host = _host;
      if (host == null) return const PageNotice('No environment connected');
      return WorkflowDefinitionsView(
        host: host,
        file: _file,
        onOpen: (file) => setState(() => _file = file),
        drafts: widget.state.workflowDrafts[host] ??= {},
      );
    }
    if (_open != null) return _detailView(context);
    final inbox = _inbox;
    if (inbox == null) {
      return PageNotice(
        _inboxFailed
            ? 'Could not load workflow runs'
            : 'Loading workflow runs…',
      );
    }
    return _view == .queue ? _queue(inbox) : _list(inbox);
  }

  String? _runTitle(BridgeWorkflowInbox inbox, String runId) =>
      inbox.runs.where((run) => run.runId == runId).firstOrNull?.title;

  Widget _question(BridgeWorkflowQuestion question, String? runTitle) {
    final key = questionKey(question);
    final answered = _answered[key]?.choice;
    return Padding(
      key: ValueKey(key),
      padding: const .only(bottom: WsMetrics.space3),
      child: answered == null
          ? WorkflowAsk(
              state: widget.state,
              question: question,
              runTitle: runTitle,
              onAnswer: (choice, reason) => _answer(question, choice, reason),
            )
          : AskLine(
              '${question.title} · ${question.choices.where((choice) => choice.value == answered).firstOrNull?.shown ?? answered}',
              done: true,
            ),
    );
  }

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
      padding: const .all(WsMetrics.space4),
      children: [
        for (final question in [...open, ...done])
          _question(question, _runTitle(inbox, question.runId)),
        if (waiting == 0)
          PageNotice(
            _answered.isEmpty ? 'Nothing waits on you.' : 'Queue clear.',
          ),
      ],
    );
  }

  Widget _list(BridgeWorkflowInbox inbox) {
    final runs = inbox.runs;
    final shown = runs.where(_shown).toList();
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Padding(
          padding: const .all(WsMetrics.space4),
          child: Align(
            alignment: .centerLeft,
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
              ? const PageNotice('No workflow runs yet')
              : shown.isEmpty
              ? const PageNotice('No run matches the filter.')
              : ListView(
                  children: [
                    for (final run in shown)
                      GitSummaryRow(
                        title: run.title,
                        metadata: [run.workflow, run.status, ?run.detail],
                        updated: run.updated,
                        onTap: () => _openRun(run.runId),
                      ),
                  ],
                ),
        ),
      ],
    );
  }

  Widget _detailView(BuildContext context) {
    final detail = _detail;
    if (detail == null) {
      return PageNotice(
        _detailFailed ? 'Could not read this run.' : 'Loading…',
      );
    }
    final ws = context.ws;
    final run = detail.run;
    final muted = smallStyle(ws.textMuted);
    final paused = run.status == 'paused';
    return ListView(
      padding: const .all(WsMetrics.space4),
      children: [
        Row(
          spacing: WsMetrics.space2,
          children: [
            Expanded(
              child: Text(
                run.title,
                style: compactStyle(ws.text, WsMetrics.fwMedium),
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
            padding: const .only(top: WsMetrics.space3),
            child: Column(
              crossAxisAlignment: .start,
              children: [
                Text(step.name, style: compactStyle(ws.text)),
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

String _meta(WorkflowRunSummary run, {bool withDetail = true}) {
  final updated = DateTime.tryParse(run.updated);
  return [
    run.workflow,
    run.status,
    if (withDetail) ?run.detail,
    if (updated != null) formatAgo(updated.millisecondsSinceEpoch, .now()),
  ].join(' · ');
}

class const _PauseCard({
  required final BridgeWorkflowDetail detail,
  required final bool busy,
  required final VoidCallback onResume,
}) extends StatelessWidget {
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
    final muted = smallStyle(ws.textMuted);
    return Container(
      margin: const .only(top: WsMetrics.space3),
      padding: const .all(WsMetrics.space3),
      decoration: roundedBox(null, border: ws.danger.withValues(alpha: 0.4)),
      child: Column(
        crossAxisAlignment: .stretch,
        spacing: WsMetrics.space2,
        children: [
          Row(
            spacing: WsMetrics.space2,
            children: [
              Icon(LucideIcons.x, size: 14, color: ws.danger),
              Expanded(
                child: Column(
                  crossAxisAlignment: .start,
                  children: [
                    Text(
                      step == null ? 'Paused' : 'Paused at ${step.name}',
                      style: compactStyle(ws.text, WsMetrics.fwMedium),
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
            Text(reason, style: compactStyle(ws.text)),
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

class const _Off({required final VoidCallback? onOpenLabs})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = compactStyle(ws.textMuted);
    return Center(
      child: Column(
        mainAxisSize: .min,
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
                  style: muted.copyWith(color: ws.text, decoration: .underline),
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

class const _Crumb(
  final String text, {
  required final TextStyle style,
  required final VoidCallback onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => MouseRegion(
    cursor: SystemMouseCursors.click,
    child: TapButton(
      behavior: .deferToChild,
      onTap: onTap,
      child: Text(text, style: style),
    ),
  );
}
