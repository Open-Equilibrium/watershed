import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../owns.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'end_work.dart';
import 'notice_box.dart';

const _foldedLines = 3;
const _foldsFrom = 180;

class const ThreadProblems({super.key, required final SessionState state})
    extends StatefulWidget {
  @override
  State<ThreadProblems> createState() => _ThreadProblemsState();
}

class _ThreadProblemsState() extends State<ThreadProblems> with Owns {
  late final ThreadSession _thread = widget.state.thread;
  late final _dismissed = widget.state.dismissedProblems;
  late var _run = _thread.status.value;
  var _refreshing = false;
  int _reads = 0;
  bool _stale = false;

  @override
  void initState() {
    super.initState();
    for (final source in [
      _thread.model,
      _thread.providers,
      _thread.startRoot,
      widget.state.hostNotices.updates,
      widget.state.providerChanges,
    ]) {
      listen(source, _read);
    }
    listen(_thread.status, _statusChanged);
    listen(_thread.activity, _rebuild);
    listen(_thread.tools, _rebuild);
    listen(_thread.queued, _rebuild);
    listen(_dismissed, _rebuild);
    unawaited(_read());
  }

  void _rebuild() => setState(() {});

  void _statusChanged() {
    final ended =
        _run != RunStatus.idle && _thread.status.value == RunStatus.idle;
    _run = _thread.status.value;
    if (ended) unawaited(_read());
    _rebuild();
  }

  Future<void> _read() async {
    final read = ++_reads;
    try {
      await widget.state.providerStatuses.ask(
        _thread.viewAddress,
        (host) => host.providerStatuses(),
        (_) {
          if (read == _reads) _stale = false;
        },
      );
    } on Object {
      if (read == _reads) _stale = true;
    }
    if (mounted) _rebuild();
  }

  List<ProviderStatus> get _statuses {
    final address = _thread.viewAddress;
    final environment = _thread.environment;
    if (environment != null &&
        !widget.state.lastAnsweredAt(address, environment)) {
      return const [];
    }
    return widget.state.providerStatuses.last(address) ?? const [];
  }

  Future<void> _refresh(ProviderStatus status) async {
    final host = _thread.viewHost;
    if (host == null || _refreshing) return;
    setState(() => _refreshing = true);
    await widget.state.act(
      () => host.refreshProvider(status.instance),
      'refresh the provider status',
    );
    await _read();
    if (mounted) setState(() => _refreshing = false);
  }

  void _dismiss(String key) => _dismissed.value = {..._dismissed.value, key};

  String _key(List<Object?> parts) =>
      [_thread.address, _thread.environment, ...parts].join('\u0000');

  @override
  Widget build(BuildContext context) {
    final instance = _thread.model.value?.instance;
    final status = _statuses
        .where((status) => status.instance == instance)
        .firstOrNull;
    final notices = [
      if (_thread.tools.reachesLost) _lost(),
      if (status case ProviderStatus(setup: SetupOffer(:final missing?)))
        _setup(status, missing)
      else if (status case ProviderStatus(:final problem?))
        _provider(status, problem),
      if (_thread.activity.value.failure case final failure?) _failure(failure),
    ].nonNulls.toList();
    if (notices.isEmpty) return const SizedBox.shrink();
    return ConstrainedBox(
      constraints: BoxConstraints(
        maxHeight: MediaQuery.sizeOf(context).height * 0.4,
      ),
      child: SingleChildScrollView(
        padding: const .fromLTRB(
          WsMetrics.space4,
          WsMetrics.space4,
          WsMetrics.space4,
          0,
        ),
        child: Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: readingWidth),
            child: Column(spacing: WsMetrics.space2, children: notices),
          ),
        ),
      ),
    );
  }

  Widget _lost() => NoticeBox(
    icon: LucideIcons.triangleAlert,
    iconColor: context.ws.warning,
    title: 'This thread still reaches tools it lost',
    description: lostTools,
    actions: [
      SecondaryButton(
        key: const Key('end work here'),
        label: '${endingLabel(1, _thread.queuedMessages)}…',
        onPressed: () => showEndWork(context, widget.state, [_thread.place]),
      ),
    ],
  );

  Widget? _setup(ProviderStatus status, SetupNeed missing) {
    final key = _key([status.instance, missing.name]);
    if (_dismissed.value.contains(key)) return null;
    final install = missing == .install;
    final place = widget.state.hostLabel?.call(_thread.address) ?? 'this host';
    final open = widget.state.openProvider;
    return NoticeBox(
      icon: LucideIcons.info,
      iconColor: context.ws.warning,
      title:
          '${status.name} is not ${install ? 'set up' : 'signed in'} on $place',
      description: install
          ? 'Install it and sign in. It takes about a minute.'
          : 'Sign in to use it here.',
      actions: [
        if (open != null)
          SecondaryButton(
            label: 'Set up ${status.name}',
            onPressed: () => open(_thread.address, status.instance),
          ),
        LiquidIconButton(
          icon: LucideIcons.x,
          tooltip: 'Dismiss ${status.name} setup',
          onPressed: () => _dismiss(key),
        ),
      ],
    );
  }

  Widget? _provider(ProviderStatus status, ProviderProblem problem) {
    final key = _key([status.instance, problem.title, problem.message]);
    if (_dismissed.value.contains(key)) return null;
    final ws = context.ws;
    return NoticeBox(
      icon: LucideIcons.info,
      iconColor: problem.warning ? ws.warning : ws.danger,
      title: problem.title,
      description: _stale
          ? 'Liquid could not check this provider. This status may be out of date.'
          : null,
      below: _FoldedText(problem.message),
      actions: [
        Semantics(
          label: 'Refresh ${status.name} provider status',
          child: SecondaryButton(
            label: _refreshing ? 'Refreshing...' : 'Refresh',
            disabledReason: 'Refreshing...',
            onPressed: _refreshing ? null : () => unawaited(_refresh(status)),
          ),
        ),
        LiquidIconButton(
          icon: LucideIcons.x,
          tooltip:
              'Dismiss ${status.name} provider '
              '${problem.warning ? 'warning' : 'error'}',
          onPressed: () => _dismiss(key),
        ),
      ],
    );
  }

  Widget? _failure(ThreadFailure failure) {
    final key = _key([_thread.key.thread, failure.source, failure.message]);
    if (_dismissed.value.contains(key)) return null;
    return NoticeBox(
      icon: LucideIcons.circleAlert,
      iconColor: context.ws.danger,
      below: _FoldedText(failure.message, full: failure.detail),
      actions: [
        LiquidIconButton(
          icon: LucideIcons.x,
          tooltip: 'Dismiss error',
          onPressed: () => _dismiss(key),
        ),
      ],
    );
  }
}

class const _FoldedText(final String text, {final String? full})
    extends StatefulWidget {
  @override
  State<_FoldedText> createState() => _FoldedTextState();
}

class _FoldedTextState() extends State<_FoldedText> {
  var _open = false;

  @override
  Widget build(BuildContext context) {
    final text = widget.text;
    final folds =
        widget.full != null || text.length > _foldsFrom || text.contains('\n');
    return Column(
      crossAxisAlignment: .start,
      children: [
        SelectionArea(
          child: Text(
            _open ? widget.full ?? text : text,
            maxLines: folds && !_open ? _foldedLines : null,
            overflow: folds && !_open ? .ellipsis : null,
            style: smallStyle(context.ws.textMuted),
          ),
        ),
        if (folds)
          Transform.translate(
            offset: const Offset(-buttonPadding, 0),
            child: GhostButton(
              label: _open ? 'Show less' : 'Show full error',
              onPressed: () => setState(() => _open = !_open),
            ),
          ),
      ],
    );
  }
}
