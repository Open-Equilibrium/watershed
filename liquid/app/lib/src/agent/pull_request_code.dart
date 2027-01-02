import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../diff/diff_files.dart';
import '../diff/diff_model.dart';
import '../diff/diff_settings.dart';
import '../diff/review_comment_views.dart';
import '../diff/review_comments.dart';
import '../diff/stacked_diff.dart';
import '../menu.dart';
import '../rust/api/events.dart';
import '../rust/api/git.dart';
import '../rust/api/session.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/backend.dart';
import '../session/review_drafts.dart';
import '../session/session_state.dart';
import '../controls.dart';
import '../owns.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'checkout_pull_request.dart';
import 'failures.dart';
import 'pull_request_thread.dart';

const pendingReviewNote = 'Pending. Sent when you submit the review';
const _unplacedNote = 'Not sent. Its line changed or is not on this diff';

var _treeShown = false;

bool _onLine(BridgeReviewThread thread, DiffLine line) =>
    thread.line != null &&
    thread.line == (thread.side == 'left' ? line.oldNumber : line.newNumber);

BridgeReviewPosition? _positionOf(DiffLine line) => switch (line.kind) {
  .added => BridgeReviewPosition(side: .added, newLine: line.newNumber),
  .removed => BridgeReviewPosition(side: .deleted, oldLine: line.oldNumber),
  .context => BridgeReviewPosition(
    side: .context,
    oldLine: line.oldNumber,
    newLine: line.newNumber,
  ),
  .hunk => null,
};

BridgeLineComment? lineCommentOf(
  BridgeReviewComment shown,
  List<DiffLine> lines, {
  required bool range,
}) {
  final picked = lines
      .sublist(shown.startIndex, shown.endIndex + 1)
      .where((line) => line.kind != .hunk)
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

PendingLineComment? _placedOn(PendingLineComment entry, DiffLines lines) {
  final (:path, :shown, :sent) = entry;
  final more = shown.endIndex - shown.startIndex;
  PendingLineComment? from(int start) {
    if (more < 0 || start < 0 || start + more >= lines.length) return null;
    final found = reviewCommentOf(
      section: (id: shown.sectionId, title: shown.sectionTitle),
      filePath: shown.filePath,
      lines: lines,
      start: start,
      end: start + more,
      text: shown.text,
    );
    if (found.diff != shown.diff) return null;
    final placed = lineCommentOf(found, lines, range: sent.start != null);
    return placed == null ? null : (path: path, shown: found, sent: placed);
  }

  final position = sent.position;
  final at = position.newLine == null
      ? lines.before.indexOf(position.oldLine ?? -1)
      : lines.after.indexOf(position.newLine!);
  if (at >= 0 && _positionOf(lines[at]) == position) {
    if (from(at - more) case final same?) return same;
  }
  final moved = [
    for (var start = 0; start < lines.length; start++) ?from(start),
  ];
  return moved.length == 1 ? moved.single : null;
}

PendingLineComment? placedIn(
  PendingLineComment entry,
  List<BridgePullRequestFile> files,
) {
  for (final file in files) {
    if (file.file.path != entry.sent.key) continue;
    return _placedOn(entry, DiffLines(file.lines)) ??
        _placedOn(entry, DiffLines(file.withoutSpaces));
  }
  return null;
}

const _commitPage = 10;

class const PullRequestCode({
  super.key,
  required final SessionState state,
  required final GitBackend git,
  final StartPlace? project,
  required final int number,
  required final PullRequestPlace place,
  required final BridgePullRequestDetail? detail,
  required final List<BridgePullRequestFile> files,
  final bool more = false,
  required final List<BridgeReviewThread> threads,
  required final List<BridgeFileViewed>? viewed,
  required final DateTime readAt,
  required final VoidCallback onThreadsChanged,
  required final DiffSettingsController settings,
  final List<TimelineEvent> commits = const [],
  final String? commit,
  final String? reveal,
  final ValueChanged<String?>? onCommit,
}) extends StatefulWidget {
  @override
  State<PullRequestCode> createState() => _PullRequestCodeState();
}

class _PullRequestCodeState()
    extends State<PullRequestCode>
    with Owns, DiffFiles {
  final _shownResolved = <String>{};
  final _viewed = <String, String>{};
  @override
  late List<BridgeFileChange> changes;
  late Map<String, DiffLines> _lines;
  String? _lastTicked;
  final _ticked = <String, DateTime?>{};
  late final _commitsShown = own(ValueNotifier(_commitPage));
  bool? _whitespaceChoice;
  bool? _wrapChoice;
  late bool _readHidden = _hideWhitespace;

  bool get _hideWhitespace =>
      _whitespaceChoice ?? widget.settings.value.hideWhitespace;
  bool get _wrap => _wrapChoice ?? widget.settings.value.wordWrap;

  List<PendingLineComment> get _pending =>
      _drafts.value[widget.place] ?? const [];

  DiffLines _linesOf(String key) => _lines[key] ?? .empty;

  var _places =
      const <
        ({PendingLineComment entry, BridgeReviewComment? shown, bool sent})
      >[];

  void _place() => _places = [
    for (final entry in _pending)
      (
        entry: entry,
        shown: _placedOn(entry, _linesOf(entry.sent.key))?.shown,
        sent: widget.commit != null || placedIn(entry, widget.files) != null,
      ),
  ];

  void _discard(PendingLineComment removed) =>
      widget.state.reviewDrafts.set(widget.place, [
        for (final entry in _pending)
          if (!identical(entry, removed)) entry,
      ]);

  @override
  void initState() {
    super.initState();
    listen(_drafts, () => setState(_place));
    listen(widget.settings, _settingsChanged);
    if (widget.settings.value.filesCollapsed) {
      collapsed.addAll(widget.files.map((file) => file.file.path));
    }
    _read();
    _seed();
  }

  void _settingsChanged() {
    if (_hideWhitespace != _readHidden) setState(_read);
  }

  void _seed() {
    final read = widget.viewed;
    if (read == null) return;
    _ticked.removeWhere((_, at) => at != null && at.isBefore(widget.readAt));
    _viewed.removeWhere((key, value) {
      if (_ticked.containsKey(key)) return false;
      if (value == 'viewed') collapsed.remove(key);
      return true;
    });
    for (final file in read) {
      if (_ticked.containsKey(file.key)) continue;
      _viewed[file.key] = file.state;
      if (file.state == 'viewed') collapsed.add(file.key);
    }
  }

  @override
  void didUpdateWidget(PullRequestCode old) {
    super.didUpdateWidget(old);
    if (!identical(old.files, widget.files)) _read();
    if (!identical(old.viewed, widget.viewed)) _seed();
    if (widget.reveal case final path? when path != old.reveal) {
      selectedFile = path;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) showFile(path);
      });
    }
  }

  late final _drafts = widget.state.reviewDrafts;

  @override
  DiffSettingsController get diffSettings => widget.settings;

  void _read() {
    generation++;
    _readHidden = _hideWhitespace;
    changes = [for (final file in widget.files) file.file];
    _lines = {
      for (final file in widget.files)
        file.file.path: DiffLines(
          _hideWhitespace ? file.withoutSpaces : file.lines,
        ),
    };
    _place();
  }

  bool get _shift => HardwareKeyboard.instance.logicalKeysPressed.any(
    (key) =>
        key == LogicalKeyboardKey.shiftLeft ||
        key == LogicalKeyboardKey.shiftRight,
  );

  Future<void> _tick(String key) async {
    final target = _viewed[key] != 'viewed';
    final last = _lastTicked;
    final paths = changes.map((change) => change.path).toList();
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
    final folded = {for (final path in changed) path: collapsed.contains(path)};
    setState(() {
      _lastTicked = key;
      for (final path in changed) {
        _ticked[path] = null;
        if (target) {
          _viewed[path] = 'viewed';
          collapsed.add(path);
        } else {
          _viewed.remove(path);
          collapsed.remove(path);
        }
      }
    });
    try {
      await widget.git.setPullRequestViewed(widget.number, [
        for (final path in changed)
          BridgeViewedChange(key: path, viewed: target),
      ]);
      for (final path in changed) {
        _ticked[path] = .now();
      }
    } on Object catch (error) {
      widget.state.failed('Your ticks could not be saved', error);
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
            collapsed.add(path);
          } else {
            collapsed.remove(path);
          }
        }
      });
    }
  }

  @override
  bool sameHunk(String path, int from, int to) => !_lines[path]!
      .sublist(math.min(from, to), math.max(from, to) + 1)
      .any((line) => line.kind == .hunk);

  DiffComments? _comments() {
    final detail = widget.detail;
    if (detail == null || !detail.inlineComment || widget.commit != null) {
      return null;
    }
    final placed = [
      for (final (:entry, :shown, sent: _) in _places)
        if (shown != null) (entry: entry, shown: shown),
    ];
    return commentsOn(
      state: widget.state,
      owner: widget.place,
      comments: [for (final (entry: _, :shown) in placed) shown],
      section: pullRequestSection(widget.number),
      submitLabel: 'Add to review',
      note: pendingReviewNote,
      alreadyPlaced: true,
      onSubmit: (shown) {
        final sent = lineCommentOf(
          shown,
          _linesOf(shown.filePath),
          range: detail.rangeComment,
        );
        if (sent == null) return;
        widget.state.reviewDrafts.set(widget.place, [
          ..._pending,
          (path: _shownPath(shown.filePath), shown: shown, sent: sent),
        ]);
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
      style: smallStyle(changed ? ws.warning : ws.textMuted),
    );
    return Padding(
      padding: const .only(left: WsMetrics.space3),
      child: MergeSemantics(
        child: InkWell(
          key: Key('viewed ${change.path}'),
          onTap: () => unawaited(_tick(change.path)),
          child: Row(
            mainAxisSize: .min,
            spacing: WsMetrics.space1,
            children: [
              Checkbox(
                value: state == 'viewed',
                visualDensity: .compact,
                materialTapTargetSize: .shrinkWrap,
                onChanged: (_) => unawaited(_tick(change.path)),
              ),
              if (changed)
                Tooltip(
                  message: 'This file has been pushed to since you marked it viewed.',
                  child: label,
                )
              else
                label,
            ],
          ),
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
        place: widget.place,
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
      alignment: .centerRight,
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

  bool _onDiff(BridgeReviewThread thread) {
    final lines = _linesOf(thread.key);
    return (thread.side == 'left' ? lines.before : lines.after).contains(
      thread.line,
    );
  }

  List<BridgeReviewThread> get _offDiff => [
    for (final thread in widget.threads)
      if (widget.commit != null || !_onDiff(thread)) thread,
  ];

  String _shownPath(String key) =>
      changes.firstWhere((change) => change.path == key).shown;

  Widget? _footer() {
    final threads = _offDiff;
    final pending = [
      for (final place in _places)
        if (place.shown == null) place,
    ];
    if (threads.isEmpty && pending.isEmpty) return null;
    final ws = context.ws;
    Widget heading(String text) => Padding(
      padding: const .symmetric(horizontal: WsMetrics.space3),
      child: Text(text, style: compactStyle(ws.text, WsMetrics.fwMedium)),
    );
    Widget place(String path, int? line) => Padding(
      padding: const .fromLTRB(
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
      padding: const .only(top: WsMetrics.space4),
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          if (pending.isNotEmpty)
            heading('Pending comments not on the current diff'),
          for (final (:entry, shown: _, :sent) in pending) ...[
            place(
              entry.path,
              entry.sent.position.newLine ?? entry.sent.position.oldLine,
            ),
            Padding(
              padding: const .all(WsMetrics.space3),
              child: ReviewCommentBlock(
                comment: entry.shown,
                note: sent ? pendingReviewNote : _unplacedNote,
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

  void _switchWhitespace() => setState(() {
    _whitespaceChoice = !_hideWhitespace;
    _read();
  });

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
    final viewedCount = changes
        .where((change) => _viewed[change.path] == 'viewed')
        .length;
    final environment = widget.detail?.viewedFiles == 'environment';
    final muted = smallStyle(ws.textMuted);
    final count = Text('$viewedCount / ${changes.length} viewed', style: muted);
    return Padding(
      padding: const .only(bottom: WsMetrics.space2),
      child: Column(
        crossAxisAlignment: .stretch,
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
            crossAxisAlignment: .center,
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
              layoutChoice(),
              collapseToggle(stackedFiles),
              ?testsToggle(shown: 'Show test files'),
              if (settings.hideTestFiles && testCount > 0)
                InkButton(
                  onTap: () =>
                      changeDiff(settings.copyWith(hideTestFiles: false)),
                  child: Text(
                    '· $testCount test ${testCount == 1 ? 'file' : 'files'} hidden',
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
    builder: (context, _) => changes.isEmpty ? _empty() : _diff(),
  );

  Widget _empty() => Column(
    crossAxisAlignment: .stretch,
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
      files: stackedFiles,
      generation: generation,
      load: (change) async =>
          (lines: _linesOf(change.path), note: null, open: null),
      settings: DiffSettings(layout: settings.layout, wordWrap: _wrap),
      collapsed: collapsed,
      onToggle: toggleFile,
      keys: fileKeys,
      controller: diffScroll,
      comments: _comments(),
      headerTrailing: _viewedBox,
      below: _below,
      footer: _footer(),
    );
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        _toolbar(),
        Expanded(
          child: withFileKeys(
            child: withTree(show: _treeShown, files: changes, stack: stack),
          ),
        ),
      ],
    );
  }
}
