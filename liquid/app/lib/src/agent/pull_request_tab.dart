import 'dart:async';
import 'dart:math' show min;

import 'package:flutter/material.dart';

import '../controls.dart';
import '../diff/diff_settings.dart';
import '../format.dart';
import '../rust/api/git.dart';
import '../rust/third_party/meta_harness_core.dart' as core;
import '../session/backend.dart';
import '../session/review_drafts.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'armed_action.dart';
import 'checkout_pull_request.dart';
import 'failures.dart';
import 'page_notice.dart';
import 'pull_request_actions.dart';
import 'pull_request_approve.dart';
import 'pull_request_artifacts.dart';
import 'pull_request_checkout.dart';
import 'pull_request_checks.dart';
import 'pull_request_code.dart';
import 'pull_request_composer.dart';
import 'remote_text.dart';
import 'pull_request_guide.dart';
import 'pull_request_prompts.dart';
import 'pull_request_review.dart';
import 'pull_request_stack.dart';
import 'pull_request_summary.dart';
import 'pull_request_timeline.dart';
import 'session_menus.dart';
import '../owns.dart';

class const PullRequestTab({
  super.key,
  required final SessionState state,
  final DiffSettingsController? diffSettings,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ValueListenableBuilder<GitState>(
    valueListenable: state.thread.git,
    builder: (context, git, _) => ValueListenableBuilder<BridgeGitStatus?>(
      valueListenable: git.status,
      builder: (context, status, _) {
        final pr = status?.pullRequest;
        if (pr == null) {
          return const PageNotice(
            'This thread’s branch has no pull request yet.',
            align: .center,
          );
        }
        return ValueListenableBuilder<BridgePullRequestDetail?>(
          valueListenable: git.pullRequest,
          builder: (context, detail, _) => PullRequestView(
            key: ValueKey((git, pr.url)),
            state: state,
            git: git.backend,
            environment: state.thread.key.environment,
            pr: pr,
            detail: detail,
            onRefresh: git.refreshPullRequest,
            diffSettings: diffSettings,
          ),
        );
      },
    ),
  );
}

typedef _ReadFiles = ({
  List<BridgePullRequestFile> files,
  bool more,
  List<BridgeFileViewed>? viewed,
  DateTime at,
});

enum _PullRequestTab() {
  summary,
  guide,
  timeline,
  code,
  artifacts,
}

class const PullRequestView({
  super.key,
  required final SessionState state,
  required final GitBackend git,
  required final String? environment,
  final StartPlace? project,
  required final core.BranchPullRequest pr,
  required final BridgePullRequestDetail? detail,
  required final Future<void> Function() onRefresh,
  final DiffSettingsController? diffSettings,
}) extends StatefulWidget {
  @override
  State<PullRequestView> createState() => _PullRequestViewState();
}

class _PullRequestViewState() extends State<PullRequestView> with Owns {
  var _tab = _PullRequestTab.code;
  String? _reveal;
  late Future<_ReadFiles> _whole = _readFiles();
  late Future<_ReadFiles> _files = _whole;
  late Future<_ReadFiles?> _guideFiles = _orNull(_whole);
  var _threads = const <BridgeReviewThread>[];
  var _threadReads = 0;
  var _activityReads = 0;
  late Future<core.PullRequestActivity> _reading;
  core.PullRequestActivity? _activity;
  late final _texts = widget.state.pullRequestTexts.putIfAbsent(
    _place,
    () => (
      comment: TextEditingController(),
      title: RemoteEdit(),
      description: RemoteEdit(),
    ),
  );
  late final _composer = own(FocusNode(debugLabel: 'Pull request composer'));
  Timer? _follow;
  BridgePullRequestDetail? _newer;
  String? _shownHead;
  var _stack = const StackRead.of(null);
  int _stackReads = 0;
  var _guidesOn = false;
  BridgeReviewGuide? _guide;
  var _guideUnread = false;
  Timer? _guidePoll;
  var _guideWatch = 0;
  String? _commit;
  DiffSettingsController? _ownSettings;
  var _artifactRefreshes = 0;
  var _artifactsOpened = false;

  BridgePullRequestDetail? get _detail => _newer ?? widget.detail;

  List<core.TimelineEvent> get _events => _activity?.events ?? const [];

  PullRequestPlace get _place =>
      (environment: widget.environment, url: widget.pr.url);

  DiffSettingsController get _diffSettings =>
      widget.diffSettings ?? (_ownSettings ??= own(DiffSettingsController()));

  @override
  void initState() {
    super.initState();
    _reading = _readActivity()..ignore();
    unawaited(_readThreads());
    listen(widget.state.sourceControlSaved, () => unawaited(_readGuides()));
    unawaited(_readGuides());
    _show(widget.detail);
    _followHead();
  }

  @override
  void didUpdateWidget(PullRequestView old) {
    super.didUpdateWidget(old);
    if (identical(old.detail, widget.detail)) return;
    final first = _detail == null || old.detail == null;
    _newer = null;
    _show(widget.detail);
    if (first) _followHead();
  }

  void _show(BridgePullRequestDetail? detail) {
    if (detail == null) return;
    _shownHead ??= detail.headSha;
    if (_stackReads == 0 && detail.may.stacks) unawaited(_readStack());
  }

  Future<void> _readStack() async {
    final read = ++_stackReads;
    final held = _stack.stack;
    _stack = _stack.again();
    StackRead answer;
    try {
      answer = .of(await widget.git.pullRequestStack(widget.pr.number));
    } on Object {
      answer = .failed(held);
    }
    if (mounted && read == _stackReads) setState(() => _stack = answer);
  }

  void _followHead() {
    _follow?.cancel();
    final detail = _detail;
    if (widget.project == null || detail?.state != 'open') return;
    _follow = Timer(pullRequestInterval(detail!.checks), () async {
      final shown = WidgetsBinding.instance.lifecycleState;
      if (shown == null || shown == AppLifecycleState.resumed) {
        try {
          final newer = await widget.git.pullRequest(widget.pr.number);
          if (mounted) setState(() => _newer = newer);
        } on Object {
          if (!mounted) return;
        }
      }
      if (mounted) _followHead();
    });
  }

  @override
  void dispose() {
    final (:comment, :title, :description) = _texts;
    if (comment.text.isEmpty && !title.open && !description.open) {
      widget.state.pullRequestTexts.remove(_place);
    }
    _guidePoll?.cancel();
    _follow?.cancel();
    super.dispose();
  }

  Future<core.PullRequestActivity> _readActivity() async {
    final read = ++_activityReads;
    final activity = await widget.git.pullRequestActivity(widget.pr.number);
    if (mounted && read == _activityReads) {
      setState(() => _activity = activity);
    }
    return activity;
  }

  Future<void> _readGuides({bool watch = true}) async {
    final PullRequestView(:state, :environment, :project) = widget;
    final host = state.hostOf(
      project == null ? state.thread.viewAddress : project.address,
      environment,
    );
    final bool on;
    try {
      on = (await host?.hostSettings())?.reviewGuides ?? false;
    } on Object {
      return;
    }
    if (!mounted) return;
    setState(() {
      _guidesOn = on;
      if (!on && _tab == .guide) _tab = .summary;
    });
    if (on) {
      await _readGuide(watch: watch);
    } else {
      _guidePoll?.cancel();
      _guideWatch++;
    }
  }

  Future<BridgeReviewGuide?> _readGuide({bool watch = false}) async {
    try {
      final guide = await widget.git.reviewGuide(widget.pr.number);
      if (!mounted) return null;
      setState(() {
        _guide = guide;
        _guideUnread = false;
      });
      if (watch && guide.run?.failed == false) _watchGuide(guide);
      return guide;
    } on Object {
      if (mounted) setState(() => _guideUnread = true);
      return null;
    }
  }

  Future<void> _writeGuide() async {
    final before = _guide;
    final started = await widget.state.reported(
      'Could not start a review guide',
      () => widget.git.generateReviewGuide(widget.pr.number),
    );
    if (!started || !mounted) return;
    setState(
      () => _guide = BridgeReviewGuide(
        guide: before?.guide,
        run: BridgeGuideRun(
          failed: false,
          headSha: before?.currentHeadSha ?? '',
          at: DateTime.now().toUtc().toIso8601String(),
        ),
        currentHeadSha: before?.currentHeadSha,
      ),
    );
    _watchGuide(before);
  }

  void _watchGuide(BridgeReviewGuide? before) {
    _guidePoll?.cancel();
    final watch = ++_guideWatch;
    final started = DateTime.now();
    var running = before?.run?.failed == false;
    final generated = before?.guide?.generatedAt;
    final failedAt = before?.run?.failed == true ? before?.run?.at : null;
    Future<void> poll() async {
      final guide = await _readGuide();
      if (!mounted || watch != _guideWatch) return;
      final run = guide?.run;
      final state = widget.state;
      if (run != null && !run.failed) {
        running = true;
      } else if (guide?.guide case final written?
          when written.generatedAt != generated) {
        state.notify(.info, 'Review guide ready', open: _openGuide);
        return;
      } else if (run != null && run.failed && run.at != failedAt) {
        state.notify(.error, 'Review guide failed', open: _openGuide);
        return;
      } else if (guide != null && running) {
        return;
      }
      final waited = DateTime.now().difference(started);
      if (waited >= (running ? guideWatchLimit : guideGiveUpAfter)) {
        setState(() {
          _guide = BridgeReviewGuide(
            guide: _guide?.guide,
            currentHeadSha: _guide?.currentHeadSha,
          );
          _guideUnread = true;
        });
        state.notify(
          .warning,
          'The review guide is taking too long',
          open: _openGuide,
        );
        return;
      }
      _guidePoll = Timer(guidePollEvery, () => unawaited(poll()));
    }

    _guidePoll = Timer(guidePollEvery, () => unawaited(poll()));
  }

  void _openGuide() {
    if (mounted && _guidesOn) setState(() => _tab = _PullRequestTab.guide);
  }

  Future<void> _readThreads() async {
    if (!mounted) return;
    final PullRequestView(:state, :pr) = widget;
    final read = ++_threadReads;
    try {
      final threads = await widget.git.pullRequestThreads(pr.number);
      if (mounted && read == _threadReads) setState(() => _threads = threads);
    } on Object catch (error) {
      if (!mounted || read != _threadReads) return;
      state.failed('Could not load the conversations of #${pr.number}', error);
    }
  }

  Future<void> _refresh() async {
    if (!mounted) return;
    unawaited(_readThreads());
    unawaited(_readGuides(watch: _guidePoll?.isActive != true));
    setState(() {
      _reading = _readActivity()..ignore();
      _artifactRefreshes++;
    });
    if (_detail?.may.stacks ?? false) unawaited(_readStack());
    await widget.onRefresh();
  }

  Future<void> _reload() async {
    final PullRequestView(:state, :git, :pr) = widget;
    try {
      await git.forgetPullRequest(pr.number);
    } on Object {
      if (!mounted) return;
    }
    final newer = await state.tryRead(
      git.pullRequest(pr.number),
      'Could not read this pull request',
    );
    if (!mounted) return;
    if (newer != null) {
      final files = await state.tryRead(
        _readFiles(),
        'Could not load the changed files',
      );
      if (!mounted) return;
      setState(() {
        _newer = newer;
        if (files == null) return;
        _shownHead = newer.headSha;
        _whole = Future.value(files);
        _guideFiles = _orNull(_whole);
        if (_commit == null) _files = _whole;
      });
    }
    await _refresh();
  }

  static Future<_ReadFiles?> _orNull(Future<_ReadFiles> read) =>
      read.then<_ReadFiles?>((files) => files, onError: (Object _) => null);

  Future<void> _resolveConflicts(BridgePullRequestDetail detail) =>
      fillOrCheckOut(
        widget.state,
        widget.git,
        detail.url,
        (inThisThread) => resolveConflicts(
          detail,
          pullRequestTerms(widget.state, detail.url),
          inThisThread: inThisThread,
        ),
        project: widget.project,
      );

  Future<bool> _react(String subject, String content, bool reacted) =>
      reactToPullRequest(
        widget.state,
        widget.git,
        widget.pr.number,
        subject,
        content,
        reacted,
        _reloadTimeline,
      );

  void _selectCommit(String? commit) => setState(() {
    _commit = commit;
    _files = commit == null ? _whole : _readFiles(commit);
  });

  Future<_ReadFiles> _readFiles([String? commit]) async {
    final state = widget.state;
    final at = DateTime.now();
    final viewed = widget.git
        .pullRequestViewed(widget.pr.number)
        .then<List<BridgeFileViewed>?>(
          (read) => read,
          onError: (Object error) {
            if (mounted && widget.detail?.viewedFiles != null) {
              state.failed('Could not load which files you viewed', error);
            }
            return null;
          },
        );
    final diff = await widget.git.pullRequestFiles(
      widget.pr.number,
      commit: commit,
    );
    return (files: diff.files, more: diff.more, viewed: await viewed, at: at);
  }

  Future<void> _reloadTimeline() async {
    if (!mounted) return;
    setState(() {
      _reading = _readActivity()..ignore();
    });
    await _reading.then<void>((_) {}, onError: (Object _) {});
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final detail = _detail;
    final pr = widget.pr;
    final head = _shownHead;
    final newer = detail?.headSha;
    final unseen =
        detail?.state == 'open' &&
        head != null &&
        newer != null &&
        newer != head;
    final presentation = pullRequestPresentation(
      detail?.state ?? pr.state,
      detail?.draft ?? pr.draft,
      ws,
    );
    final muted = smallStyle(ws.textMuted);
    final numbers = monoStyle(context)
        .copyWith(fontSize: WsMetrics.fsSmall, fontWeight: WsMetrics.fwRegular);
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Padding(
          padding: const .fromLTRB(
            WsMetrics.space4,
            WsMetrics.space4,
            WsMetrics.space4,
            WsMetrics.space3,
          ),
          child: Column(
            crossAxisAlignment: .stretch,
            spacing: WsMetrics.space3,
            children: [
              Row(
                crossAxisAlignment: .start,
                spacing: WsMetrics.space2,
                children: [
                  Padding(
                    padding: const .only(top: 2),
                    child: Icon(
                      presentation.icon,
                      size: 16,
                      color: presentation.tone,
                    ),
                  ),
                  Expanded(
                    child: RemoteText(
                      state: widget.state,
                      edit: _texts.title,
                      text: detail?.rawTitle ?? detail?.title ?? pr.title,
                      canEdit: detail?.may.edit ?? false,
                      fieldLabel: 'Pull request title',
                      failure: 'The title could not be saved',
                      write: (title) => widget.git.updatePullRequest(
                        pr.number,
                        core.PullRequestEdit(title: title),
                      ),
                      onSaved: widget.onRefresh,
                      shown: Text(
                        detail?.title ?? pr.title,
                        style: compactStyle(ws.text, WsMetrics.fwMedium),
                      ),
                    ),
                  ),
                  LiquidIconButton(
                    icon: LucideIcons.externalLink,
                    tooltip: 'Open in browser',
                    onPressed: () => unawaited(openLink(widget.state, pr.url)),
                  ),
                  if (detail case final detail?)
                    PullRequestMoreMenu(
                      state: widget.state,
                      git: widget.git,
                      project: widget.project,
                      detail: detail,
                      head: head,
                      stacked:
                          _stack.owns(detail) || _stack.blocks(detail) != null,
                      refresh: _refresh,
                      onReload: _reload,
                      threads: _threads,
                      timeline: _events,
                      guide: _guide,
                      onWriteGuide: _guidesOn
                          ? () => unawaited(_writeGuide())
                          : null,
                    ),
                ],
              ),
              Row(
                spacing: WsMetrics.space2,
                children: [
                  Text('#${pr.number}', style: muted),
                  Text(presentation.label, style: muted),
                  if (detail case final detail?) ...[
                    Text(detail.base, style: numbers),
                    if (detail.updateMethods.isNotEmpty)
                      PullRequestBehind(
                        state: widget.state,
                        git: widget.git,
                        detail: detail,
                        refresh: _reload,
                      ),
                    Icon(LucideIcons.arrowLeft, size: 14, color: ws.textMuted),
                    Text(detail.head, style: numbers),
                  ],
                ],
              ),
              if (detail case final detail?)
                Wrap(
                  alignment: .spaceBetween,
                  crossAxisAlignment: .center,
                  spacing: WsMetrics.space2,
                  runSpacing: WsMetrics.space2,
                  children: [
                    Row(
                      mainAxisSize: .min,
                      spacing: WsMetrics.space2,
                      children: [
                        Text(
                          plural(detail.files, 'changed file'),
                          style: muted,
                        ),
                        Text(
                          '+${detail.added}',
                          style: numbers.copyWith(
                            color: detail.added > 0 ? ws.success : ws.textMuted,
                          ),
                        ),
                        Text(
                          '−${detail.removed}',
                          style: numbers.copyWith(
                            color: detail.removed > 0
                                ? ws.danger
                                : ws.textMuted,
                          ),
                        ),
                      ],
                    ),
                    _actions(detail),
                  ],
                ),
              if (unseen)
                WarningNotice(
                  'New commits were pushed. A merge or review still applies '
                  'to ${head.substring(0, min(7, head.length))}.',
                  actions: [
                    ActionButton(
                      label: 'Load new commits',
                      busy: 'Loading…',
                      run: (_) => _reload(),
                    ),
                  ],
                ),
              Segments<_PullRequestTab>(
                dense: true,
                options: [
                  (.summary, 'Summary'),
                  if (_guidesOn) (.guide, 'Guide'),
                  (.timeline, 'Timeline'),
                  (.code, 'Code'),
                  if (detail?.may.artifacts ?? false) (.artifacts, 'Artifacts'),
                ],
                selected: _tab,
                onSelect: (tab) => setState(() {
                  _tab = tab;
                  _reveal = null;
                  _artifactsOpened |= tab == .artifacts;
                }),
              ),
            ],
          ),
        ),
        Expanded(
          child: Padding(
            padding: const .symmetric(horizontal: WsMetrics.space4),
            child: Stack(
              fit: .expand,
              children: [
                Visibility(
                  visible: _tab == _PullRequestTab.code,
                  maintainState: true,
                  child: _Loaded(
                    key: ValueKey(_commit),
                    future: _files,
                    recovery: _commit == null
                        ? null
                        : SecondaryButton(
                            label: 'All commits',
                            onPressed: () => _selectCommit(null),
                          ),
                    builder: (read) => PullRequestCode(
                      state: widget.state,
                      git: widget.git,
                      project: widget.project,
                      number: pr.number,
                      place: _place,
                      detail: detail,
                      files: read.files,
                      more: read.more,
                      viewed: read.viewed,
                      readAt: read.at,
                      threads: _threads,
                      onThreadsChanged: _readThreads,
                      settings: _diffSettings,
                      commits: [
                        for (final event in _events)
                          if (event.kind == 'commit' && event.oid != null)
                            event,
                      ],
                      commit: _commit,
                      reveal: _reveal,
                      onCommit: _selectCommit,
                    ),
                  ),
                ),
                if (_tab == _PullRequestTab.summary)
                  detail == null
                      ? Text('Loading…', style: muted)
                      : PullRequestSummary(
                          state: widget.state,
                          git: widget.git,
                          detail: detail,
                          edit: _texts.description,
                          activity: _activity,
                          onChanged: widget.onRefresh,
                          onReacted: _reloadTimeline,
                        ),
                if (_tab == _PullRequestTab.guide)
                  FutureBuilder(
                    future: _guideFiles,
                    builder: (context, read) => read.connectionState == .done
                        ? PullRequestGuide(
                            guide: _guide,
                            unread: _guideUnread,
                            onRead: () => unawaited(_readGuide(watch: true)),
                            files: read.data?.files,
                            onWrite: () => unawaited(_writeGuide()),
                            onOpenCode: (path) => setState(() {
                              _tab = _PullRequestTab.code;
                              _reveal = path;
                            }),
                          )
                        : Text('Loading…', style: muted),
                  ),
                if (detail case final detail? when _artifactsOpened)
                  Visibility(
                    visible: _tab == _PullRequestTab.artifacts,
                    maintainState: true,
                    child: PullRequestArtifacts(
                      state: widget.state,
                      git: widget.git,
                      url: detail.url,
                      number: pr.number,
                      head: head ?? detail.headSha,
                      refreshes: _artifactRefreshes,
                      active: _tab == _PullRequestTab.artifacts,
                    ),
                  ),
                if (_tab == _PullRequestTab.timeline)
                  _Loaded(
                    future: _reading,
                    held: _activity,
                    builder: (activity) => PullRequestTimeline(
                      events: activity.events,
                      onReact: detail?.may.react ?? false ? _react : null,
                    ),
                  ),
              ],
            ),
          ),
        ),
        FutureBuilder(
          future: _guideFiles,
          builder: (context, read) => PullRequestComposer(
            state: widget.state,
            git: widget.git,
            number: pr.number,
            place: _place,
            text: _texts.comment,
            focus: _composer,
            detail: detail,
            head: head,
            files:
                read.data?.files ??
                (read.connectionState == .done ? const [] : null),
            refresh: _refresh,
            onSent: () {
              unawaited(_reloadTimeline());
              unawaited(_readThreads());
            },
          ),
        ),
      ],
    );
  }

  Widget _actions(BridgePullRequestDetail detail) {
    final PullRequestView(:state, :git, :project) = widget;
    final head = _shownHead ?? detail.headSha;
    return Wrap(
      spacing: WsMetrics.space2,
      runSpacing: WsMetrics.space2,
      crossAxisAlignment: .center,
      children: [
        if (project case final start?)
          PullRequestCheckOut(
            state: state,
            git: git,
            url: detail.url,
            start: start,
          ),
        PullRequestStackMenu(
          state: state,
          git: git,
          detail: detail,
          read: _stack,
          head: head,
          refresh: _refresh,
          onRetry: () => setState(() => unawaited(_readStack())),
          onOpenLayer: (number) => unawaited(
            openLink(
              state,
              detail.url.replaceFirst(RegExp(r'\d+$'), '$number'),
            ),
          ),
        ),
        ListenableBuilder(
          listenable: .merge([state.reviewDrafts, _texts.comment]),
          builder: (context, _) => PullRequestApprove(
            state: state,
            git: git,
            detail: detail,
            activity: _activity,
            head: head,
            drafting:
                _texts.comment.text.trim().isNotEmpty ||
                (state.reviewDrafts.value[_place]?.isNotEmpty ?? false),
            onFinish: _composer.requestFocus,
            refresh: _refresh,
          ),
        ),
        PullRequestPrimary(
          state: state,
          git: git,
          detail: detail,
          head: head,
          stacked: _stack.owns(detail),
          blocked: _stack.blocks(detail),
          refresh: _refresh,
          onResolve: () => _resolveConflicts(detail),
        ),
      ],
    );
  }
}

class const _Loaded<T>({
  super.key,
  final Widget? recovery,
  required final Future<T> future,
  required final Widget Function(T value) builder,
  final T? held,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => FutureBuilder<T>(
    future: future,
    initialData: held,
    builder: (context, snapshot) {
      if (snapshot.hasData) return builder(snapshot.requireData);
      final message = snapshot.hasError
          ? 'Could not load this tab.'
          : 'Loading…';
      if (snapshot.hasError && recovery != null) {
        return Align(
          alignment: .topCenter,
          child: WarningNotice(message, actions: [recovery!]),
        );
      }
      return Text(message, style: smallStyle(context.ws.textMuted));
    },
  );
}
