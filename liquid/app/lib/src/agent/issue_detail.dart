import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:intl/intl.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/git.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/markdown_view.dart';
import 'issue_reactions.dart';

final _drafts = <String, ({String body, String audience})>{};
final _draftsChanged = ValueNotifier<int>(0);

const _audiences = [
  ('internal', 'Internal note'),
  ('public', 'Reply to customer'),
];

String issueEventSentence(BridgeIssueEvent event) {
  final detail = event.detail ?? '';
  return switch (event.kind) {
    'closed' => 'closed this',
    'reopened' => 'reopened this',
    'labeled' => 'added the $detail label',
    'unlabeled' => 'removed the $detail label',
    'assigned' => 'assigned $detail',
    'unassigned' => 'unassigned $detail',
    'renamed' => 'renamed this to “$detail”',
    'referenced' => 'referenced this from $detail',
    'state-changed' => 'moved this to $detail',
    _ => event.kind,
  };
}

String _when(String at) {
  final time = DateTime.tryParse(at)?.toLocal();
  return time == null ? at : DateFormat('MMM d, HH:mm').format(time);
}

class IssueDetailView extends StatefulWidget {
  const IssueDetailView({
    super.key,
    required this.state,
    required this.git,
    required this.detail,
    required this.reads,
    required this.onChanged,
  });

  final int reads;

  final SessionState state;
  final GitBackend git;
  final BridgeIssueDetail detail;
  final VoidCallback onChanged;

  @override
  State<IssueDetailView> createState() => _IssueDetailViewState();
}

class _IssueDetailViewState extends State<IssueDetailView> {
  final _comment = TextEditingController();
  final _title = TextEditingController();
  final _body = TextEditingController();
  final _older = <BridgeIssueComment>[];
  String? _cursor;
  var _editingTitle = false;
  var _editingBody = false;
  var _busy = false;
  var _loadingOlder = false;
  Future<BridgeIssueCandidates?>? _choices;

  BridgeIssueDetail get _detail => widget.detail;

  late var _labels = _detail.labels;
  late var _people = _detail.assignees;
  late final _draftKey =
      '${widget.state.composerAddress}:${_detail.summary.url}';
  late var _audience = _drafts[_draftKey]?.audience ?? 'internal';

  BridgeIssueRef get _reference => _detail.summary.reference;

  GitBackend get _git => widget.git;

  @override
  void initState() {
    super.initState();
    _cursor = _detail.commentsCursor;
    if (_detail.canLabel || _detail.canAssign) _choices = _readChoices();
    _comment
      ..text = _drafts[_draftKey]?.body ?? ''
      ..addListener(_keepDraft);
    _draftsChanged.addListener(_showDraft);
  }

  void _keepDraft() {
    if (_comment.text.isEmpty && _audience == 'internal') {
      _drafts.remove(_draftKey);
    } else {
      _drafts[_draftKey] = (body: _comment.text, audience: _audience);
    }
  }

  void _showDraft() {
    final draft = _drafts[_draftKey]?.body;
    if (draft != null && draft != _comment.text) _comment.text = draft;
  }

  void _restoreDraft(String issue, String body) {
    final typed = _drafts[issue]?.body ?? '';
    _drafts[issue] = (
      body: [body, if (typed.isNotEmpty) typed].join('\n\n'),
      audience: _drafts[issue]?.audience ?? 'internal',
    );
    _draftsChanged.value++;
  }

  Future<bool> _react(String? subject, String content, bool reacted) async {
    try {
      await _git.reactToIssue(
        _reference,
        subject: subject,
        content: content,
        reacted: reacted,
      );
      widget.onChanged();
      return true;
    } on Object catch (error) {
      widget.state.notify(
        NoticeLevel.error,
        'The reaction could not be saved. $error',
      );
      return false;
    }
  }

  @override
  void didUpdateWidget(IssueDetailView old) {
    super.didUpdateWidget(old);
    final changed = !identical(old.detail, widget.detail);
    if (_writes == 0 && (old.reads != widget.reads || changed)) {
      _labels = _detail.labels;
      _people = _detail.assignees;
    }
    if (!changed) return;
    if (_older.isEmpty) {
      _cursor = _detail.commentsCursor;
      return;
    }
    final fresh = {for (final comment in _detail.comments) comment.id};
    final kept = {
      for (final comment in [..._older, ...old.detail.comments])
        if (!fresh.contains(comment.id)) comment.id: comment,
    };
    _older
      ..clear()
      ..addAll(kept.values);
  }

  @override
  void dispose() {
    _draftsChanged.removeListener(_showDraft);
    _comment.dispose();
    _title.dispose();
    _body.dispose();
    super.dispose();
  }

  Future<void> _queue = Future.value();
  var _writes = 0;

  Future<void> _run(Future<void> Function() call, String failure) {
    _writes++;
    return _queue = _queue.then((_) async {
      if (mounted) setState(() => _busy = true);
      try {
        await call();
      } on Object catch (error) {
        widget.state.notify(NoticeLevel.error, '$failure. $error');
      }
      if (--_writes == 0) widget.onChanged();
      if (mounted) setState(() => _busy = false);
    });
  }

  Future<void> _loadOlder() async {
    final cursor = _cursor;
    if (cursor == null || _loadingOlder) return;
    setState(() => _loadingOlder = true);
    try {
      final page = await _git.issueComments(_reference, cursor);
      if (mounted) {
        setState(() {
          _older.addAll(page.comments);
          _cursor = page.more;
        });
      }
    } on Object catch (error) {
      widget.state.notify(
        NoticeLevel.error,
        'Older comments could not be read. $error',
      );
    }
    if (mounted) setState(() => _loadingOlder = false);
  }

  Future<void> _send() async {
    final body = _comment.text;
    if (body.trim().isEmpty) return;
    final audience = _detail.commentAudiences ? _audience : null;
    final issue = _draftKey;
    _comment.clear();
    await _run(() async {
      try {
        await _git.commentOnIssue(_reference, body, audience: audience);
        if (_drafts[issue]?.body.isEmpty ?? false) _drafts.remove(issue);
        if (mounted && _comment.text.isEmpty) {
          setState(() => _audience = 'internal');
        }
      } on Object catch (error) {
        _restoreDraft(issue, body);
        if (!mounted) throw Exception('$error Your comment was: $body');
        rethrow;
      }
    }, 'The comment could not be posted');
  }

  Future<void> _update(BridgeIssueEdit edit, {bool Function()? reopen}) =>
      _run(() async {
        try {
          await _git.updateIssue(_reference, edit);
        } on Object catch (error) {
          final text = edit.title ?? edit.body;
          if (text == null) rethrow;
          if (!mounted || !reopen!()) {
            throw Exception('$error Your text was: $text');
          }
          setState(() {});
          rethrow;
        }
      }, 'The issue could not be updated');

  Future<BridgeIssueCandidates?> _readChoices() {
    final reference = _reference;
    return _git
        .issueCandidates(
          BridgeIssueScope(
            projectId: reference.projectId,
            tracker: reference.tracker,
            host: reference.host,
            scope: reference.scope,
          ),
        )
        .then<BridgeIssueCandidates?>(
          (choices) => choices,
          onError: (Object error) {
            widget.state.notify(
              NoticeLevel.error,
              'The tracker\'s labels and people could not be read. $error',
            );
            return null;
          },
        );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final summary = _detail.summary;
    final muted = TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textMuted);
    final heading = TextStyle(
      fontSize: WsMetrics.fsCompact,
      fontWeight: WsMetrics.fwMedium,
      color: ws.text,
    );
    final activity = [
      for (final comment in {
        for (final comment in [..._older, ..._detail.comments])
          comment.id: comment,
      }.values)
        (at: comment.at, comment: comment, event: null),
      for (final event in _detail.events)
        (at: event.at, comment: null, event: event),
    ]..sort((a, b) => a.at.compareTo(b.at));
    return ListView(
      padding: const EdgeInsets.all(WsMetrics.space4),
      children: [
        if (_editingTitle)
          Row(
            spacing: WsMetrics.space2,
            children: [
              Expanded(
                child: TextField(
                  key: const Key('issue title'),
                  controller: _title,
                  autofocus: true,
                ),
              ),
              GhostButton(
                label: 'Cancel',
                onPressed: () => setState(() => _editingTitle = false),
              ),
              PrimaryButton(
                label: 'Save',
                onPressed: () {
                  final title = _title.text.trim();
                  setState(() => _editingTitle = false);
                  if (title.isNotEmpty && title != _detail.rawTitle) {
                    unawaited(
                      _update(
                        BridgeIssueEdit(title: title),
                        reopen: () {
                          if (_editingTitle) return false;
                          _title.text = title;
                          return _editingTitle = true;
                        },
                      ),
                    );
                  }
                },
              ),
            ],
          )
        else
          Row(
            children: [
              Expanded(child: Text(summary.title, style: heading)),
              if (_detail.canEdit)
                LiquidIconButton(
                  icon: LucideIcons.pencil,
                  tooltip: 'Edit title',
                  onPressed: () => setState(() {
                    _title.text = _detail.rawTitle;
                    _editingTitle = true;
                  }),
                ),
            ],
          ),
        const SizedBox(height: WsMetrics.space2),
        Wrap(
          spacing: WsMetrics.space2,
          runSpacing: WsMetrics.space2,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            Text(
              '${summary.displayKey} · ${summary.projectTitle}',
              style: muted,
            ),
            if (_detail.canSetState)
              MenuButton<String>(
                key: const Key('issue state'),
                tooltip: 'Issue state, ${summary.stateName}',
                trigger: (open) =>
                    SecondaryButton(label: summary.stateName, onPressed: open),
                onSelected: (state) => unawaited(
                  _run(
                    () => _git.setIssueState(_reference, state),
                    'The state could not be changed',
                  ),
                ),
                entries: (choose) => [
                  for (final state in _detail.states)
                    if (state.shown != summary.stateName)
                      MenuRow(
                        label: state.shown,
                        onTap: () => choose(state.value),
                      ),
                ],
              )
            else
              Text(summary.stateName, style: muted),
            _picker(
              key: const Key('issue labels'),
              label: _labels.isEmpty
                  ? 'No labels'
                  : [for (final label in _labels) label.shown].join(', '),
              tooltip: 'Change labels',
              enabled: _detail.canLabel,
              disabledReason:
                  'Changing labels needs triage access on this tracker.',
              options: (choices) => choices.labels,
              held: _labels,
              onPick: (labels) {
                setState(() => _labels = labels);
                unawaited(
                  _update(
                    BridgeIssueEdit(
                      labels: [for (final label in labels) label.value],
                    ),
                  ),
                );
              },
              empty: 'This tracker has no labels.',
              failed: 'The labels could not be read',
            ),
            _picker(
              key: const Key('issue assignees'),
              label: _people.isEmpty
                  ? 'No one assigned'
                  : [for (final person in _people) person.shown].join(', '),
              tooltip: 'Change assignees',
              enabled: _detail.canAssign,
              disabledReason: 'You cannot assign people here.',
              options: (choices) => choices.assignees,
              held: _people,
              onPick: (people) {
                setState(() => _people = people);
                unawaited(
                  _update(
                    BridgeIssueEdit(
                      assignees: [for (final person in people) person.value],
                    ),
                  ),
                );
              },
              empty: 'Nobody can be assigned here.',
              failed: 'The people could not be read',
            ),
          ],
        ),
        const SizedBox(height: WsMetrics.space4),
        if (_editingBody) ...[
          TextField(
            key: const Key('issue body'),
            controller: _body,
            minLines: 3,
            maxLines: 12,
          ),
          Row(
            mainAxisAlignment: MainAxisAlignment.end,
            spacing: WsMetrics.space2,
            children: [
              GhostButton(
                label: 'Cancel',
                onPressed: () => setState(() => _editingBody = false),
              ),
              PrimaryButton(
                label: 'Save',
                onPressed: () {
                  final body = _body.text;
                  setState(() => _editingBody = false);
                  unawaited(
                    _update(
                      BridgeIssueEdit(body: body),
                      reopen: () {
                        if (_editingBody) return false;
                        _body.text = body;
                        return _editingBody = true;
                      },
                    ),
                  );
                },
              ),
            ],
          ),
        ] else ...[
          if (_detail.body.trim().isEmpty)
            Text(
              'No description provided.',
              style: muted.copyWith(fontStyle: FontStyle.italic),
            )
          else
            MarkdownView(text: _detail.body, chat: true),
          if (_detail.reactions case final reactions?)
            IssueReactionBar(
              reactions: reactions,
              canReact: _detail.canReact,
              onReact: (content, reacted) => _react(null, content, reacted),
            ),
          if (_detail.canEdit)
            Align(
              alignment: Alignment.centerLeft,
              child: GhostButton(
                label: 'Edit description',
                onPressed: () => setState(() {
                  _body.text = _detail.rawBody;
                  _editingBody = true;
                }),
              ),
            ),
        ],
        if (_detail.linked.isNotEmpty) ...[
          const SizedBox(height: WsMetrics.space4),
          Text('Linked pull requests', style: heading),
          for (final pull in _detail.linked)
            Padding(
              padding: const EdgeInsets.only(top: WsMetrics.space1),
              child: Row(
                spacing: WsMetrics.space2,
                children: [
                  Icon(
                    LucideIcons.gitPullRequest,
                    size: 14,
                    color: ws.textMuted,
                  ),
                  Expanded(
                    child: Text(
                      '#${pull.number} ${pull.title}',
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(color: ws.text),
                    ),
                  ),
                  if (pull.closes) Text('Closes this issue', style: muted),
                ],
              ),
            ),
        ],
        const SizedBox(height: WsMetrics.space4),
        Text(
          activity.isEmpty ? 'Activity' : 'Activity (${activity.length})',
          style: heading,
        ),
        if (_cursor != null)
          Align(
            alignment: Alignment.centerLeft,
            child: GhostButton(
              label: _loadingOlder ? 'Loading…' : 'Load older comments',
              onPressed: () => unawaited(_loadOlder()),
            ),
          ),
        if (_detail.commentsUnavailable)
          Text('Comments could not be loaded.', style: muted)
        else if (activity.isEmpty)
          Text('Nothing has happened here yet.', style: muted),
        for (final item in activity)
          if (item.comment case final comment?)
            Padding(
              padding: const EdgeInsets.only(top: WsMetrics.space3),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Row(
                    spacing: WsMetrics.space2,
                    children: [
                      Text(
                        '${comment.author ?? 'Someone'} · ${_when(comment.at)}',
                        style: muted.copyWith(fontWeight: WsMetrics.fwMedium),
                      ),
                      if (comment.internal)
                        Text(
                          'Internal note',
                          style: muted.copyWith(color: ws.warning),
                        ),
                    ],
                  ),
                  MarkdownView(text: comment.body, chat: true),
                  IssueReactionBar(
                    key: ValueKey(comment.id),
                    reactions: comment.reactions,
                    canReact: _detail.canReact,
                    onReact: (content, reacted) =>
                        _react(comment.id, content, reacted),
                  ),
                ],
              ),
            )
          else if (item.event case final event?)
            Padding(
              padding: const EdgeInsets.only(top: WsMetrics.space2),
              child: Text(
                '${event.actor ?? 'Someone'} ${issueEventSentence(event)} · '
                '${_when(event.at)}',
                style: muted,
              ),
            ),
        const SizedBox(height: WsMetrics.space4),
        if (_detail.canComment)
          CallbackShortcuts(
            bindings: {
              const SingleActivator(LogicalKeyboardKey.enter, meta: true): () =>
                  unawaited(_send()),
              const SingleActivator(
                LogicalKeyboardKey.enter,
                control: true,
              ): () =>
                  unawaited(_send()),
            },
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              spacing: WsMetrics.space2,
              children: [
                Semantics(
                  label: 'Add a comment',
                  child: TextField(
                    key: const Key('issue comment'),
                    controller: _comment,
                    minLines: 2,
                    maxLines: 8,
                    decoration: InputDecoration(
                      hintText: 'Leave a comment',
                      filled:
                          _detail.commentAudiences && _audience == 'internal',
                      fillColor: ws.warning.withValues(alpha: 0.08),
                    ),
                  ),
                ),
                Row(
                  mainAxisAlignment: MainAxisAlignment.end,
                  spacing: WsMetrics.space2,
                  children: [
                    if (_detail.commentAudiences)
                      MenuButton<String>(
                        key: const Key('issue comment audience'),
                        tooltip: 'Comment audience',
                        trigger: (open) => GhostButton(
                          label: _audiences
                              .firstWhere((a) => a.$1 == _audience)
                              .$2,
                          onPressed: () => open?.call(),
                        ),
                        onSelected: (audience) {
                          setState(() => _audience = audience);
                          _keepDraft();
                        },
                        entries: (choose) => [
                          for (final (value, label) in _audiences)
                            MenuRow(
                              label: label,
                              checked: _audience == value,
                              onTap: () => choose(value),
                            ),
                        ],
                      ),
                    PrimaryButton(
                      label: _busy ? 'Posting comment' : 'Comment',
                      onPressed: () => unawaited(_send()),
                    ),
                  ],
                ),
              ],
            ),
          )
        else
          Text('You cannot comment here.', style: muted),
      ],
    );
  }

  Widget _picker({
    required Key key,
    required String label,
    required String tooltip,
    required bool enabled,
    required String disabledReason,
    required List<BridgeIssueChoice> Function(BridgeIssueCandidates choices)
    options,
    required List<BridgeIssueChoice> held,
    required ValueChanged<List<BridgeIssueChoice>> onPick,
    required String empty,
    required String failed,
  }) {
    if (!enabled) {
      return Tooltip(
        message: disabledReason,
        child: Text(
          label,
          style: TextStyle(
            fontSize: WsMetrics.fsSmall,
            color: context.ws.textMuted,
          ),
        ),
      );
    }
    return FutureBuilder<BridgeIssueCandidates?>(
      future: _choices,
      builder: (context, snapshot) => MenuButton<BridgeIssueChoice>(
        key: key,
        tooltip: tooltip,
        onClose: () {
          if (snapshot.connectionState == ConnectionState.done &&
              snapshot.data == null) {
            setState(() {
              _choices = _readChoices();
            });
          }
        },
        trigger: (open) => SecondaryButton(label: label, onPressed: open),
        onSelected: (picked) => onPick(
          held.any((item) => item.value == picked.value)
              ? [
                  for (final item in held)
                    if (item.value != picked.value) item,
                ]
              : [...held, picked],
        ),
        entries: (choose) {
          final choices = snapshot.data;
          if (choices == null &&
              snapshot.connectionState == ConnectionState.done) {
            return [
              MenuWidget(
                Padding(
                  padding: const EdgeInsets.all(WsMetrics.space3),
                  child: Text(failed),
                ),
              ),
            ];
          }
          if (choices == null) {
            return [
              MenuWidget(
                const Padding(
                  padding: EdgeInsets.all(WsMetrics.space3),
                  child: Text('Loading…'),
                ),
              ),
            ];
          }
          final all = {
            for (final item in [...held, ...options(choices)]) item.value: item,
          }.values.toList();
          if (all.isEmpty) {
            return [
              MenuWidget(
                Padding(
                  padding: const EdgeInsets.all(WsMetrics.space3),
                  child: Text(empty),
                ),
              ),
            ];
          }
          return [
            for (final option in all)
              MenuRow(
                label: option.shown,
                checked: held.any((item) => item.value == option.value),
                onTap: () => choose(option),
              ),
          ];
        },
      ),
    );
  }
}
