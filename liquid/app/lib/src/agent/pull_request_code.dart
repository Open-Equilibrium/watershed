import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../diff/diff_model.dart';
import '../diff/diff_settings.dart';
import '../diff/file_tile.dart';
import '../diff/review_comment_views.dart';
import '../diff/review_comments.dart';
import '../diff/stacked_diff.dart';
import '../diff/test_files.dart';
import '../diff/whitespace.dart';
import '../menu.dart';
import '../rust/api/events.dart';
import '../rust/api/git.dart';
import '../rust/api/session.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../controls.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'pull_request_thread.dart';

const pendingReviewNote = 'Pending. Sent when you submit the review';

var _treeShown = false;

BridgeChangeStatus _statusOf(String patch) {
  final added = patch.contains('\nnew file mode');
  final deleted = patch.contains('\ndeleted file mode');
  if (added && !deleted) return BridgeChangeStatus.added;
  if (deleted && !added) return BridgeChangeStatus.deleted;
  if (patch.contains('\nrename from ')) return BridgeChangeStatus.renamed;
  return BridgeChangeStatus.modified;
}

bool _onLine(BridgeReviewThread thread, DiffLine line) {
  final at = thread.line;
  if (at == null || line.kind == DiffKind.hunk) return false;
  return thread.side == 'left'
      ? line.kind != DiffKind.added && line.oldNumber == at
      : line.kind != DiffKind.removed && line.newNumber == at;
}

BridgeReviewPosition? _positionOf(DiffLine line) => switch (line.kind) {
  DiffKind.added => BridgeReviewPosition(
    side: BridgeLineSide.added,
    newLine: line.newNumber,
  ),
  DiffKind.removed => BridgeReviewPosition(
    side: BridgeLineSide.deleted,
    oldLine: line.oldNumber,
  ),
  DiffKind.context => BridgeReviewPosition(
    side: BridgeLineSide.context,
    oldLine: line.oldNumber,
    newLine: line.newNumber,
  ),
  DiffKind.hunk => null,
};

BridgeLineComment? lineCommentOf(
  BridgeReviewComment shown,
  List<DiffLine> lines, {
  required bool range,
}) {
  final picked = lines
      .sublist(shown.startIndex, shown.endIndex + 1)
      .where((line) => line.kind != DiffKind.hunk)
      .toList();
  if (picked.isEmpty) return null;
  final end = _positionOf(picked.last)!;
  return BridgeLineComment(
    key: shown.filePath,
    position: end,
    start: range && picked.length > 1 ? _positionOf(picked.first) : null,
    body: shown.text,
  );
}

const _commitPage = 10;

class PullRequestCode extends StatefulWidget {
  const PullRequestCode({
    super.key,
    required this.state,
    required this.git,
    this.project,
    required this.number,
    required this.url,
    required this.detail,
    required this.files,
    this.more = false,
    required this.threads,
    required this.viewed,
    required this.readAt,
    required this.onThreadsChanged,
    required this.settings,
    this.commits = const [],
    this.commit,
    this.reveal,
    this.onCommit,
  });

  final SessionState state;
  final GitBackend git;
  final String? project;
  final int number;
  final String url;
  final BridgePullRequestDetail? detail;
  final List<BridgePullRequestFile> files;
  final bool more;
  final List<BridgeReviewThread> threads;
  final List<BridgeFileViewed>? viewed;
  final DateTime readAt;
  final VoidCallback onThreadsChanged;
  final DiffSettingsController settings;
  final List<BridgeTimelineEvent> commits;
  final String? commit;
  final String? reveal;
  final ValueChanged<String?>? onCommit;

  @override
  State<PullRequestCode> createState() => _PullRequestCodeState();
}

class _PullRequestCodeState extends State<PullRequestCode> {
  final _keys = <String, GlobalKey>{};
  final _scroll = ScrollController();
  final _collapsed = <String>{};
  final _folded = <String>{};
  final _shownResolved = <String>{};
  final _viewed = <String, String>{};
  late List<BridgeFileChange> _changes;
  late Map<String, List<DiffLine>> _lines;
  String? _lastTicked;
  var _generation = 0;
  String? _selected;
  ReviewDraft? _draft;
  final _draftText = TextEditingController();
  final _ticked = <String, DateTime?>{};
  final _commitsShown = ValueNotifier(_commitPage);
  bool? _whitespaceChoice;
  bool? _wrapChoice;
  late bool _readHidden = _hideWhitespace;

  bool get _hideWhitespace =>
      _whitespaceChoice ?? widget.settings.value.hideWhitespace;
  bool get _wrap => _wrapChoice ?? widget.settings.value.wordWrap;

  List<PendingLineComment> get _pending =>
      _drafts.value[widget.url] ?? const [];

  int _at(String key, BridgeReviewPosition? position) => position == null
      ? -1
      : (_lines[key] ?? const <DiffLine>[]).indexWhere(
          (line) => _positionOf(line) == position,
        );

  BridgeReviewComment? _placed(PendingLineComment entry) {
    final end = _at(entry.sent.key, entry.sent.position);
    final start = _at(entry.sent.key, entry.sent.start ?? entry.sent.position);
    if (start < 0 || end < start) return null;
    final shown = entry.shown;
    return BridgeReviewComment(
      sectionId: shown.sectionId,
      sectionTitle: shown.sectionTitle,
      filePath: shown.filePath,
      startIndex: start,
      endIndex: end,
      rangeLabel: shown.rangeLabel,
      text: shown.text,
      diff: shown.diff,
      fenceLanguage: shown.fenceLanguage,
    );
  }

  void _discard(PendingLineComment removed) =>
      widget.state.reviewDrafts.set(widget.url, [
        for (final entry in _pending)
          if (!identical(entry, removed)) entry,
      ]);

  @override
  void initState() {
    super.initState();
    _drafts.addListener(_redraw);
    widget.settings.addListener(_settingsChanged);
    if (widget.settings.value.filesCollapsed) {
      _collapsed.addAll(widget.files.map((file) => file.key));
    }
    _read();
    _seed();
  }

  void _settingsChanged() {
    if (_hideWhitespace != _readHidden && mounted) setState(_read);
  }

  void _seed() {
    final read = widget.viewed;
    if (read == null) return;
    _ticked.removeWhere((_, at) => at != null && at.isBefore(widget.readAt));
    _viewed.removeWhere((key, value) {
      if (_ticked.containsKey(key)) return false;
      if (value == 'viewed') _collapsed.remove(key);
      return true;
    });
    for (final file in read) {
      if (_ticked.containsKey(file.key)) continue;
      _viewed[file.key] = file.state;
      if (file.state == 'viewed') _collapsed.add(file.key);
    }
  }

  @override
  void didUpdateWidget(PullRequestCode old) {
    super.didUpdateWidget(old);
    if (!identical(old.files, widget.files)) _read();
    if (!identical(old.viewed, widget.viewed)) _seed();
    if (widget.reveal case final path? when path != old.reveal) {
      _selected = path;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) scrollToFile(this, _scroll, _keys, path);
      });
    }
  }

  late final _drafts = widget.state.reviewDrafts;

  void _redraw() {
    if (mounted) setState(() {});
  }

  @override
  void dispose() {
    _drafts.removeListener(_redraw);
    widget.settings.removeListener(_settingsChanged);
    _commitsShown.dispose();
    _scroll.dispose();
    _draftText.dispose();
    super.dispose();
  }

  void _read() {
    _generation++;
    _readHidden = _hideWhitespace;
    final draft = _draft;
    final ends = draft == null
        ? null
        : (
            anchor: _positionOf(_lines[draft.path]![draft.anchor]),
            end: _positionOf(_lines[draft.path]![draft.end]),
          );
    _changes = [
      for (final file in widget.files)
        BridgeFileChange(
          path: file.key,
          shown: file.path,
          status: _statusOf(file.patch),
          added: file.added,
          removed: file.removed,
        ),
    ];
    _lines = {
      for (final file in widget.files)
        file.key: _hideWhitespace
            ? ignoringWhitespace(parsePatch(file.patch))
            : parsePatch(file.patch),
    };
    if (draft == null || ends == null) return;
    final anchor = _at(draft.path, ends.anchor);
    final end = _at(draft.path, ends.end);
    _draft = anchor < 0 || end < 0
        ? null
        : (path: draft.path, anchor: anchor, end: end);
  }

  bool get _shift => HardwareKeyboard.instance.logicalKeysPressed.any(
    (key) =>
        key == LogicalKeyboardKey.shiftLeft ||
        key == LogicalKeyboardKey.shiftRight,
  );

  Future<void> _tick(String key) async {
    final target = _viewed[key] != 'viewed';
    final last = _lastTicked;
    final paths = _changes.map((change) => change.path).toList();
    var picked = [key];
    if (_shift && last != null && last != key && paths.contains(last)) {
      final from = paths.indexOf(last);
      final to = paths.indexOf(key);
      picked = paths.sublist(
        from < to ? from + 1 : to,
        from < to ? to + 1 : from,
      );
    }
    final changed = [
      for (final path in picked)
        if ((_viewed[path] == 'viewed') != target) path,
    ];
    if (changed.isEmpty) return;
    final before = {for (final path in changed) path: _viewed[path]};
    final folded = {
      for (final path in changed) path: _collapsed.contains(path),
    };
    setState(() {
      _lastTicked = key;
      for (final path in changed) {
        _ticked[path] = null;
        if (target) {
          _viewed[path] = 'viewed';
          _collapsed.add(path);
        } else {
          _viewed.remove(path);
          _collapsed.remove(path);
        }
      }
    });
    try {
      await widget.git.setPullRequestViewed(widget.number, [
        for (final path in changed)
          BridgeViewedChange(key: path, viewed: target),
      ]);
      for (final path in changed) {
        _ticked[path] = DateTime.now();
      }
    } on Object catch (error) {
      widget.state.notify(
        NoticeLevel.error,
        'Your ticks could not be saved. $error',
      );
      if (!mounted) return;
      setState(() {
        for (final MapEntry(key: path, value: state) in before.entries) {
          _ticked.remove(path);
          if (state == null) {
            _viewed.remove(path);
          } else {
            _viewed[path] = state;
          }
          if (folded[path] == true) {
            _collapsed.add(path);
          } else {
            _collapsed.remove(path);
          }
        }
      });
    }
  }

  bool _sameHunk(String path, int from, int to) => !_lines[path]!
      .sublist(math.min(from, to), math.max(from, to) + 1)
      .any((line) => line.kind == DiffKind.hunk);

  void _endDraft() {
    _draft = null;
    _draftText.clear();
  }

  DiffComments? _comments() {
    final detail = widget.detail;
    if (detail == null || !detail.inlineComment || widget.commit != null) {
      return null;
    }
    final placed = [
      for (final entry in _pending)
        if (_placed(entry) case final shown?) (entry: entry, shown: shown),
    ];
    return DiffComments(
      comments: [for (final (entry: _, :shown) in placed) shown],
      draft: _draft,
      sectionId: 'pull-request:${widget.number}',
      sectionTitle: '#${widget.number}',
      submitLabel: 'Add to review',
      note: pendingReviewNote,
      text: _draftText,
      onSelect: (path, index, {required extend}) => setState(() {
        final draft = _draft;
        _draft =
            extend &&
                draft != null &&
                draft.path == path &&
                _sameHunk(path, draft.anchor, index)
            ? (path: path, anchor: draft.anchor, end: index)
            : (path: path, anchor: index, end: index);
      }),
      onCancel: () => setState(_endDraft),
      onSubmit: (shown) {
        final sent = lineCommentOf(
          shown,
          _lines[shown.filePath] ?? const [],
          range: detail.rangeComment,
        );
        if (sent == null) return;
        widget.state.reviewDrafts.set(widget.url, [
          ..._pending,
          (path: _shownPath(shown.filePath), shown: shown, sent: sent),
        ]);
        setState(_endDraft);
      },
      onDelete: (shown) => _discard(
        placed.firstWhere((placed) => identical(placed.shown, shown)).entry,
      ),
    );
  }

  Widget? _viewedBox(BridgeFileChange change) {
    if (widget.detail?.viewedFiles == null) return null;
    final ws = context.ws;
    final state = _viewed[change.path];
    final changed = state == 'dismissed';
    final label = Text(
      changed ? 'Changed' : 'Viewed',
      style: TextStyle(
        fontSize: WsMetrics.fsSmall,
        color: changed ? ws.warning : ws.textMuted,
      ),
    );
    return Padding(
      padding: const EdgeInsets.only(left: WsMetrics.space3),
      child: InkWell(
        key: Key('viewed ${change.path}'),
        onTap: () => unawaited(_tick(change.path)),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          spacing: WsMetrics.space1,
          children: [
            Checkbox(
              value: state == 'viewed',
              visualDensity: VisualDensity.compact,
              materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
              onChanged: (_) => unawaited(_tick(change.path)),
            ),
            if (changed)
              Tooltip(
                message:
                    'This file has been pushed to since you marked it viewed.',
                child: label,
              )
            else
              label,
          ],
        ),
      ),
    );
  }

  PullRequestThreadView _thread(BridgeReviewThread thread) =>
      PullRequestThreadView(
        key: ValueKey(thread.id),
        state: widget.state,
        git: widget.git,
        project: widget.project,
        number: widget.number,
        url: widget.url,
        thread: thread,
        detail: widget.detail,
        onChanged: widget.onThreadsChanged,
      );

  Iterable<Widget> _below(BridgeFileChange change, DiffLine line) sync* {
    final here = [
      for (final thread in widget.threads)
        if (widget.commit == null &&
            thread.key == change.path &&
            _onLine(thread, line))
          thread,
    ];
    final resolved = [
      for (final thread in here)
        if (thread.resolved) thread,
    ];
    for (final thread in here) {
      if (!thread.resolved) yield _thread(thread);
    }
    if (resolved.isEmpty) return;
    final place = '${change.path}:${line.oldNumber}:${line.newNumber}';
    final shown = _shownResolved.contains(place);
    yield Align(
      alignment: Alignment.centerRight,
      child: LiquidIconButton(
        icon: LucideIcons.messagesSquare,
        caption: '${resolved.length}',
        on: shown,
        tooltip: resolved.length == 1
            ? 'Resolved conversation'
            : '${resolved.length} resolved conversations',
        onPressed: () => setState(
          () =>
              shown ? _shownResolved.remove(place) : _shownResolved.add(place),
        ),
      ),
    );
    if (shown) yield* resolved.map(_thread);
  }

  List<BridgeReviewThread> get _offDiff => [
    for (final thread in widget.threads)
      if (widget.commit != null ||
          !(_lines[thread.key] ?? const <DiffLine>[]).any(
            (line) => _onLine(thread, line),
          ))
        thread,
  ];

  String _shownPath(String key) =>
      _changes.firstWhere((change) => change.path == key).shown;

  Widget? _footer() {
    final threads = _offDiff;
    final pending = [
      for (final entry in _pending)
        if (_placed(entry) == null) entry,
    ];
    if (threads.isEmpty && pending.isEmpty) return null;
    final ws = context.ws;
    Widget heading(String text) => Padding(
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
      child: Text(
        text,
        style: TextStyle(
          fontSize: WsMetrics.fsCompact,
          fontWeight: WsMetrics.fwMedium,
          color: ws.text,
        ),
      ),
    );
    Widget place(String path, int? line) => Padding(
      padding: const EdgeInsets.fromLTRB(
        WsMetrics.space3,
        WsMetrics.space3,
        WsMetrics.space3,
        0,
      ),
      child: Text(
        line == null ? path : '$path:$line',
        style: monoStyle(context)
            .copyWith(fontSize: WsMetrics.fsSmall, color: ws.textMuted),
      ),
    );
    return Padding(
      padding: const EdgeInsets.only(top: WsMetrics.space4),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (pending.isNotEmpty)
            heading('Pending comments not on the current diff'),
          for (final entry in pending) ...[
            place(
              entry.path,
              entry.sent.position.newLine ?? entry.sent.position.oldLine,
            ),
            Padding(
              padding: const EdgeInsets.all(WsMetrics.space3),
              child: ReviewCommentBlock(
                comment: entry.shown,
                note: pendingReviewNote,
                onDelete: () => _discard(entry),
              ),
            ),
          ],
          if (threads.isNotEmpty)
            heading('Conversations not on the current diff'),
          for (final thread in threads) ...[
            place(thread.path, thread.line),
            _thread(thread),
          ],
        ],
      ),
    );
  }

  Widget _tree() {
    final rows = fileTree(_changes);
    bool hidden(FileRow row) => _folded.any(
      (folder) =>
          row.folder.startsWith('$folder/') ||
          (row.change != null && row.folder == folder),
    );
    return DecoratedBox(
      decoration: BoxDecoration(
        border: Border(left: BorderSide(color: context.ws.border)),
      ),
      child: ListView(
        padding: const EdgeInsets.all(WsMetrics.space3),
        children: [
          for (final row in rows)
            if (!hidden(row))
              FileTile(
                row: row,
                selected: row.change?.path == _selected,
                folded: _folded.contains(row.folder),
                onTap: (change) {
                  setState(() => _selected = change.path);
                  scrollToFile(this, _scroll, _keys, change.path);
                },
                onFold: (folder) => setState(() {
                  if (!_folded.remove(folder)) _folded.add(folder);
                }),
              ),
        ],
      ),
    );
  }

  bool _testHidden(String path) =>
      widget.settings.value.hideTestFiles && isTestFile(path);

  List<BridgeFileChange> get _visible => [
    for (final change in _changes)
      if (!_testHidden(change.path)) change,
  ];

  void _switchWhitespace() => setState(() {
    _whitespaceChoice = !_hideWhitespace;
    _read();
  });

  void _change(DiffSettings settings) =>
      unawaited(widget.settings.change(settings));

  Widget _scope() {
    final commits = widget.commits.reversed.toList();
    final picked = commits
        .where((commit) => commit.oid == widget.commit)
        .firstOrNull;
    final scope = picked == null ? 'All commits' : picked.text;
    final button = MenuButton<String?>(
      width: 320,
      listenable: _commitsShown,
      onOpen: () => _commitsShown.value = _commitPage,
      onSelected: widget.onCommit,
      trigger: (open) => SecondaryButton(
        icon: LucideIcons.gitCommit,
        label: scope,
        semanticsLabel: 'Diff scope: $scope',
        onPressed: open,
      ),
      entries: (choose) {
        final shown = commits.take(_commitsShown.value).toList();
        final left = commits.length - shown.length;
        return [
          MenuRow(
            label: 'All commits',
            checked: widget.commit == null,
            onTap: () => choose(null),
          ),
          for (final commit in shown)
            MenuRow(
              label: commit.text,
              detail: commit.oid!.substring(0, math.min(7, commit.oid!.length)),
              checked: commit.oid == widget.commit,
              onTap: () => choose(commit.oid),
            ),
          if (left > 0)
            MenuRow(
              label: 'Show more ($left left)',
              onTap: () => _commitsShown.value += _commitPage,
            ),
        ];
      },
    );
    return picked == null
        ? button
        : Tooltip(
            message:
                'A comment is anchored to the whole change, so switch to All '
                'commits to write one.',
            child: button,
          );
  }

  Widget _toolbar() {
    final ws = context.ws;
    final settings = widget.settings.value;
    final viewedCount = _changes
        .where((change) => _viewed[change.path] == 'viewed')
        .length;
    final environment = widget.detail?.viewedFiles == 'environment';
    final muted = TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textMuted);
    final count = Text(
      '$viewedCount / ${_changes.length} viewed',
      style: muted,
    );
    final tests = _changes.where((change) => isTestFile(change.path)).length;
    final visible = _visible;
    final allCollapsed =
        visible.isNotEmpty &&
        visible.every((change) => _collapsed.contains(change.path));
    return Padding(
      padding: const EdgeInsets.only(bottom: WsMetrics.space2),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: WsMetrics.space2,
        children: [
          Row(
            spacing: WsMetrics.space3,
            children: [
              if (widget.commits.any((commit) => commit.oid != null)) _scope(),
              const Spacer(),
              if (widget.more)
                Flexible(
                  flex: 4,
                  child: Text(
                    'Only the first part of this diff was loaded. Open it in '
                    'the browser to see the rest.',
                    style: muted,
                  ),
                ),
              if (widget.detail?.viewedFiles != null)
                environment
                    ? Tooltip(
                        message:
                            'This host keeps no shared record of which files '
                            'you have read, so these ticks are kept by this '
                            'agent host.',
                        child: count,
                      )
                    : count,
            ],
          ),
          Wrap(
            crossAxisAlignment: WrapCrossAlignment.center,
            spacing: WsMetrics.space3,
            runSpacing: WsMetrics.space2,
            children: [
              DiffToggle(
                label: _treeShown ? 'Hide file tree' : 'Show file tree',
                on: _treeShown,
                onTap: () => setState(() => _treeShown = !_treeShown),
              ),
              DiffToggle(
                label: 'Hide whitespace changes',
                on: _hideWhitespace,
                onTap: _switchWhitespace,
              ),
              DiffToggle(
                label: 'Wrap lines',
                on: _wrap,
                onTap: () => setState(() => _wrapChoice = !_wrap),
              ),
              Segments(
                options: const [
                  (DiffLayout.stacked, 'Stacked'),
                  (DiffLayout.split, 'Split'),
                ],
                selected: settings.layout,
                onSelect: (layout) =>
                    _change(settings.copyWith(layout: layout)),
              ),
              DiffToggle(
                label: allCollapsed ? 'Expand all files' : 'Collapse all files',
                on: false,
                action: true,
                onTap: () => setState(() {
                  if (allCollapsed) {
                    _collapsed.clear();
                  } else {
                    _collapsed.addAll(visible.map((change) => change.path));
                  }
                }),
              ),
              if (tests > 0)
                DiffToggle(
                  label: settings.hideTestFiles
                      ? 'Show test files'
                      : 'Hide test files',
                  on: settings.hideTestFiles,
                  onTap: () => _change(
                    settings.copyWith(hideTestFiles: !settings.hideTestFiles),
                  ),
                ),
              if (settings.hideTestFiles && tests > 0)
                InkWell(
                  onTap: () => _change(settings.copyWith(hideTestFiles: false)),
                  child: Text(
                    '· $tests test ${tests == 1 ? 'file' : 'files'} hidden',
                    style: muted,
                  ),
                ),
            ],
          ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.settings,
    builder: (context, _) => _changes.isEmpty ? _empty() : _diff(),
  );

  Widget _empty() => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      if (widget.commit != null) _toolbar(),
      Expanded(
        child: Center(
          child: Text(
            'No changed files.',
            style: TextStyle(color: context.ws.textMuted),
          ),
        ),
      ),
    ],
  );

  Widget _diff() {
    final settings = widget.settings.value;
    final stack = StackedDiff(
      files: _visible,
      generation: _generation,
      load: (change) async =>
          (lines: _lines[change.path] ?? const <DiffLine>[], note: null),
      settings: DiffSettings(layout: settings.layout, wordWrap: _wrap),
      collapsed: _collapsed,
      onToggle: (path) => setState(() {
        if (!_collapsed.remove(path)) _collapsed.add(path);
      }),
      keys: _keys,
      controller: _scroll,
      comments: _comments(),
      headerTrailing: _viewedBox,
      below: _below,
      footer: _footer(),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _toolbar(),
        Expanded(
          child: LayoutBuilder(
            builder: (context, box) => _treeShown
                ? Row(
                    children: [
                      Expanded(child: stack),
                      SizedBox(width: box.maxWidth * 0.4, child: _tree()),
                    ],
                  )
                : stack,
          ),
        ),
      ],
    );
  }
}
