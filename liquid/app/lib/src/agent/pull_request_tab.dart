import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../diff/diff_settings.dart';
import '../rust/api/git.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/markdown_view.dart';
import 'pull_request_actions.dart';
import 'pull_request_checks.dart';
import 'pull_request_code.dart';
import 'pull_request_composer.dart';
import 'pull_request_guide.dart';
import 'pull_request_timeline.dart';
import 'session_menus.dart';

class PullRequestTab extends StatelessWidget {
  const PullRequestTab({super.key, required this.state, this.diffSettings});

  final SessionState state;
  final DiffSettingsController? diffSettings;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder<GitState>(
    valueListenable: state.thread.git,
    builder: (context, git, _) => ValueListenableBuilder<BridgeGitStatus?>(
      valueListenable: git.status,
      builder: (context, status, _) {
        final pr = status?.pullRequest;
        if (pr == null) {
          return const _Notice('This thread’s branch has no pull request yet.');
        }
        return ValueListenableBuilder<BridgePullRequestDetail?>(
          valueListenable: git.pullRequest,
          builder: (context, detail, _) => PullRequestView(
            key: ValueKey(pr.url),
            state: state,
            git: git.backend,
            pr: pr,
            detail: detail,
            diffSettings: diffSettings,
          ),
        );
      },
    ),
  );
}

class _Notice extends StatelessWidget {
  const _Notice(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Center(
    child: Padding(
      padding: const EdgeInsets.all(WsMetrics.space4),
      child: Text(
        text,
        textAlign: TextAlign.center,
        style: TextStyle(color: context.ws.textMuted),
      ),
    ),
  );
}

typedef _ReadFiles = ({
  List<BridgePullRequestFile> files,
  bool more,
  List<BridgeFileViewed>? viewed,
  DateTime at,
});

enum _PullRequestTab { summary, guide, timeline, code }

class PullRequestView extends StatefulWidget {
  const PullRequestView({
    super.key,
    required this.state,
    required this.git,
    this.project,
    required this.pr,
    required this.detail,
    this.onRefresh,
    this.diffSettings,
  });

  final SessionState state;
  final GitBackend git;
  final String? project;
  final BridgeBranchPullRequest pr;
  final BridgePullRequestDetail? detail;
  final Future<void> Function()? onRefresh;
  final DiffSettingsController? diffSettings;

  @override
  State<PullRequestView> createState() => _PullRequestViewState();
}

class _PullRequestViewState extends State<PullRequestView> {
  var _tab = _PullRequestTab.code;
  String? _reveal;
  late Future<_ReadFiles> _files = _readFiles();
  late Future<_ReadFiles?> _guideFiles = _wholeOf(_files);
  var _threads = const <BridgeReviewThread>[];
  var _threadReads = 0;
  late Future<List<BridgeTimelineEvent>> _timeline;
  var _events = const <BridgeTimelineEvent>[];
  BridgeReviewGuide? _guide;
  Timer? _guidePoll;
  var _guideWatch = 0;
  String? _commit;
  DiffSettingsController? _ownSettings;

  DiffSettingsController get _diffSettings =>
      widget.diffSettings ?? (_ownSettings ??= DiffSettingsController());

  @override
  void initState() {
    super.initState();
    _timeline = _readTimeline()..ignore();
    unawaited(_readThreads());
    unawaited(_readGuide(watch: true));
  }

  @override
  void dispose() {
    _guidePoll?.cancel();
    _ownSettings?.dispose();
    super.dispose();
  }

  Future<List<BridgeTimelineEvent>> _readTimeline() async {
    final events = await widget.git.pullRequestTimeline(widget.pr.number);
    if (mounted) setState(() => _events = events);
    return events;
  }

  Future<BridgeReviewGuide?> _readGuide({bool watch = false}) async {
    try {
      final guide = await widget.git.reviewGuide(widget.pr.number);
      if (!mounted) return null;
      setState(() => _guide = guide);
      if (watch && guide.run?.failed == false) _watchGuide(guide);
      return guide;
    } on Object {
      return null;
    }
  }

  Future<void> _writeGuide() async {
    final before = _guide;
    try {
      await widget.git.generateReviewGuide(widget.pr.number);
    } on Object catch (error) {
      widget.state.notify(
        NoticeLevel.error,
        'Could not start a review guide. $error',
      );
      return;
    }
    if (!mounted) return;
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
        state.notify(NoticeLevel.info, 'Review guide ready', open: _openGuide);
        return;
      } else if (run != null && run.failed && run.at != failedAt) {
        state.notify(
          NoticeLevel.error,
          'Review guide failed',
          open: _openGuide,
        );
        return;
      } else if (guide != null && running) {
        return;
      }
      final waited = DateTime.now().difference(started);
      if (waited >= (running ? guideWatchLimit : guideGiveUpAfter)) return;
      _guidePoll = Timer(guidePollEvery, () => unawaited(poll()));
    }

    _guidePoll = Timer(guidePollEvery, () => unawaited(poll()));
  }

  void _openGuide() {
    if (mounted) setState(() => _tab = _PullRequestTab.guide);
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
      state.notify(
        NoticeLevel.error,
        'Could not load the conversations of #${pr.number}. $error',
      );
    }
  }

  Future<void> _refresh() async {
    if (!mounted) return;
    unawaited(_readThreads());
    unawaited(_readGuide(watch: _guidePoll?.isActive != true));
    setState(() {
      _files = _readFiles();
      _guideFiles = _wholeOf(_files);
      _timeline = _readTimeline()..ignore();
    });
    await (widget.onRefresh ?? widget.state.thread.git.value.readPullRequest)();
  }

  _ReadFiles? _lastFiles;
  _ReadFiles? _wholeFiles;
  String? _lastCommit;

  Future<_ReadFiles?> _wholeOf(Future<_ReadFiles> read) => _commit == null
      ? read.then<_ReadFiles?>((files) => files, onError: (Object _) => null)
      : Future.value(_wholeFiles);

  Future<_ReadFiles> _readFiles() async {
    final state = widget.state;
    final at = DateTime.now();
    final viewed = widget.git
        .pullRequestViewed(widget.pr.number)
        .then<List<BridgeFileViewed>?>(
          (read) => read,
          onError: (Object error) {
            if (mounted && widget.detail?.viewedFiles != null) {
              state.notify(
                NoticeLevel.error,
                'Could not load which files you viewed. $error',
              );
            }
            return null;
          },
        );
    final commit = _commit;
    final BridgePullRequestDiff diff;
    try {
      diff = await widget.git.pullRequestFiles(
        widget.pr.number,
        commit: commit,
      );
    } on Object catch (error) {
      final last = _lastFiles;
      if (last == null || _lastCommit != commit) rethrow;
      if (mounted) {
        state.notify(
          NoticeLevel.error,
          'Could not load the changed files. $error',
        );
      }
      return last;
    }
    _lastCommit = commit;
    final read = _lastFiles = (
      files: diff.files,
      more: diff.more,
      viewed: await viewed,
      at: at,
    );
    if (commit == null) _wholeFiles = read;
    return read;
  }

  void _reloadTimeline() {
    if (!mounted) return;
    setState(() {
      _timeline = _readTimeline()..ignore();
    });
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final detail = widget.detail;
    final pr = widget.pr;
    final presentation = pullRequestPresentation(
      detail?.state ?? pr.state,
      detail?.draft ?? pr.draft,
      ws,
    );
    final muted = TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textMuted);
    final numbers = monoStyle(context)
        .copyWith(fontSize: WsMetrics.fsSmall, fontWeight: WsMetrics.fwRegular);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(
            WsMetrics.space4,
            WsMetrics.space4,
            WsMetrics.space4,
            WsMetrics.space3,
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: WsMetrics.space3,
            children: [
              Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                spacing: WsMetrics.space2,
                children: [
                  Padding(
                    padding: const EdgeInsets.only(top: 2),
                    child: Icon(
                      presentation.icon,
                      size: 16,
                      color: presentation.tone,
                    ),
                  ),
                  Expanded(
                    child: Text(
                      detail?.title ?? pr.title,
                      style: TextStyle(
                        fontSize: WsMetrics.fsCompact,
                        fontWeight: WsMetrics.fwMedium,
                        color: ws.text,
                      ),
                    ),
                  ),
                  LiquidIconButton(
                    icon: LucideIcons.externalLink,
                    tooltip: 'Open in browser',
                    onPressed: () =>
                        unawaited(openInBrowser(widget.state, pr.url)),
                  ),
                  if (detail case final detail?)
                    PullRequestMoreMenu(
                      state: widget.state,
                      git: widget.git,
                      project: widget.project,
                      detail: detail,
                      refresh: _refresh,
                      threads: _threads,
                      timeline: _events,
                      guide: _guide,
                      onWriteGuide: () => unawaited(_writeGuide()),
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
                        refresh: _refresh,
                      ),
                    Icon(LucideIcons.arrowLeft, size: 14, color: ws.textMuted),
                    Text(detail.head, style: numbers),
                  ],
                ],
              ),
              if (detail case final detail?)
                Row(
                  spacing: WsMetrics.space2,
                  children: [
                    Text(
                      '${detail.files} '
                      '${detail.files == 1 ? 'changed file' : 'changed files'}',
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
                        color: detail.removed > 0 ? ws.danger : ws.textMuted,
                      ),
                    ),
                    const Spacer(),
                    PullRequestPrimary(
                      state: widget.state,
                      git: widget.git,
                      detail: detail,
                      refresh: _refresh,
                    ),
                  ],
                ),
              Segments<_PullRequestTab>(
                dense: true,
                options: const [
                  (_PullRequestTab.summary, 'Summary'),
                  (_PullRequestTab.guide, 'Guide'),
                  (_PullRequestTab.timeline, 'Timeline'),
                  (_PullRequestTab.code, 'Code'),
                ],
                selected: _tab,
                onSelect: (tab) => setState(() {
                  _tab = tab;
                  _reveal = null;
                }),
              ),
            ],
          ),
        ),
        Expanded(
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space4),
            child: Stack(
              fit: StackFit.expand,
              children: [
                Visibility(
                  visible: _tab == _PullRequestTab.code,
                  maintainState: true,
                  child: _Loaded(
                    future: _files,
                    builder: (read) => PullRequestCode(
                      state: widget.state,
                      git: widget.git,
                      project: widget.project,
                      number: pr.number,
                      url: pr.url,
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
                      onCommit: (commit) => setState(() {
                        _commit = commit;
                        _files = _readFiles();
                        _guideFiles = _wholeOf(_files);
                      }),
                    ),
                  ),
                ),
                if (_tab == _PullRequestTab.summary) _summary(detail, muted),
                if (_tab == _PullRequestTab.guide)
                  FutureBuilder(
                    future: _guideFiles,
                    builder: (context, read) =>
                        read.connectionState == ConnectionState.done
                        ? PullRequestGuide(
                            guide: _guide,
                            files: read.data?.files,
                            onWrite: () => unawaited(_writeGuide()),
                            onOpenCode: (path) => setState(() {
                              _tab = _PullRequestTab.code;
                              _reveal = path;
                            }),
                          )
                        : Text('Loading…', style: muted),
                  ),
                if (_tab == _PullRequestTab.timeline)
                  _Loaded(
                    future: _timeline,
                    builder: (events) => PullRequestTimeline(events: events),
                  ),
              ],
            ),
          ),
        ),
        PullRequestComposer(
          state: widget.state,
          git: widget.git,
          number: pr.number,
          url: pr.url,
          onSent: () {
            _reloadTimeline();
            unawaited(_readThreads());
          },
        ),
      ],
    );
  }

  Widget _summary(BridgePullRequestDetail? detail, TextStyle muted) {
    if (detail == null) return Text('Loading…', style: muted);
    return SingleChildScrollView(
      padding: const EdgeInsets.only(bottom: WsMetrics.space4),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: WsMetrics.space3,
        children: [
          if (detail.body.trim().isEmpty)
            Text(
              'No description provided.',
              style: muted.copyWith(fontStyle: FontStyle.italic),
            )
          else
            MarkdownView(text: detail.body, chat: true),
          if (detail.checksState != 'none')
            Text(
              rollupLabel(detail.checksState),
              style: TextStyle(
                fontSize: WsMetrics.fsCompact,
                fontWeight: WsMetrics.fwMedium,
                color: context.ws.text,
              ),
            ),
          if (detail.checksSummary.isNotEmpty)
            Text(detail.checksSummary, style: muted),
          for (final check in detail.checks)
            PullRequestCheckRow(state: widget.state, check: check),
        ],
      ),
    );
  }
}

class _Loaded<T> extends StatelessWidget {
  const _Loaded({required this.future, required this.builder});

  final Future<T> future;
  final Widget Function(T value) builder;

  @override
  Widget build(BuildContext context) => FutureBuilder<T>(
    future: future,
    builder: (context, snapshot) {
      if (snapshot.hasData) return builder(snapshot.requireData);
      final muted = TextStyle(
        fontSize: WsMetrics.fsSmall,
        color: context.ws.textMuted,
      );
      return Text(
        snapshot.hasError ? 'Could not load this tab.' : 'Loading…',
        style: muted,
      );
    },
  );
}
