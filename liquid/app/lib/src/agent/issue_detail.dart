import 'dart:async';

import 'package:flutter/material.dart';

import '../choice_rows.dart';
import '../controls.dart';
import '../listening.dart';
import '../menu.dart';
import '../rust/api/git.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/markdown_view.dart';
import 'detail_text.dart';
import 'failures.dart';
import 'git_list.dart';
import 'reactions.dart';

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

class const IssueDetailView({
  super.key,
  required final SessionState state,
  required final GitBackend git,
  required final String? environment,
  required final BridgeIssueDetail detail,
  required final int reads,
  required final VoidCallback onChanged,
}) extends StatefulWidget {
  @override
  State<IssueDetailView> createState() => _IssueDetailViewState();
}

class _IssueDetailViewState() extends State<IssueDetailView> with Listening {
  final _comment = TextEditingController();
  final _title = DetailEdit();
  final _body = DetailEdit();
  final _older = <BridgeIssueComment>[];
  String? _cursor;
  var _busy = false;
  var _loadingOlder = false;
  Future<BridgeIssueCandidates?>? _choices;

  BridgeIssueDetail get _detail => widget.detail;

  late var _labels = _detail.labels;
  late var _people = _detail.assignees;
  late final _draftKey = '${widget.environment}:${_detail.summary.url}';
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
    listen(_draftsChanged, _showDraft);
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

  Future<bool> _react(String? subject, String content, bool reacted) =>
      widget.state.reported('The reaction could not be saved', () async {
        await _git.reactToIssue(
          _reference,
          subject: subject,
          content: content,
          reacted: reacted,
        );
        widget.onChanged();
      });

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
    _comment.dispose();
    _title.dispose();
    _body.dispose();
    super.dispose();
  }

  Future<void> _queue = Future.value();
  var _writes = 0;

  Future<void> _queued(Future<void> Function() call) {
    _writes++;
    final written = _queue.then((_) async {
      if (mounted) setState(() => _busy = true);
      try {
        await call();
      } finally {
        if (--_writes == 0) widget.onChanged();
        if (mounted) setState(() => _busy = false);
      }
    });
    _queue = written.onError((_, _) {});
    return written;
  }

  Future<void> _run(Future<void> Function() call, String failure) =>
      widget.state.reported(failure, () => _queued(call));

  Future<void> _loadOlder() async {
    final cursor = _cursor;
    if (cursor == null || _loadingOlder) return;
    setState(() => _loadingOlder = true);
    await widget.state.reported('Older comments could not be read', () async {
      final page = await _git.issueComments(_reference, cursor);
      if (mounted) {
        setState(() {
          _older.addAll(page.comments);
          _cursor = page.more;
        });
      }
    });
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

  static const _notUpdated = 'The issue could not be updated';

  Future<void> _update(BridgeIssueEdit edit) =>
      _queued(() => _git.updateIssue(_reference, edit));

  Future<BridgeIssueCandidates?> _readChoices() {
    final reference = _reference;
    return widget.state.tryRead(
      _git.issueCandidates(
        BridgeIssueScope(
          projectId: reference.projectId,
          tracker: reference.tracker,
          host: reference.host,
          scope: reference.scope,
        ),
      ),
      "The tracker's labels and people could not be read",
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final summary = _detail.summary;
    final muted = smallStyle(ws.textMuted);
    final heading = compactStyle(ws.text, WsMetrics.fwMedium);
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
      padding: const .all(WsMetrics.space4),
      children: [
        DetailText(
          state: widget.state,
          edit: _title,
          text: _detail.rawTitle,
          canEdit: _detail.canEdit,
          fieldLabel: 'Issue title',
          failure: _notUpdated,
          write: (title) => _update(BridgeIssueEdit(title: title)),
          onSaved: () async {},
          shown: SizedBox(
            width: .infinity,
            child: Text(summary.title, style: heading),
          ),
        ),
        const SizedBox(height: WsMetrics.space2),
        Wrap(
          spacing: WsMetrics.space2,
          runSpacing: WsMetrics.space2,
          crossAxisAlignment: .center,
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
              emptyLabel: 'No labels',
              tooltip: 'Change labels',
              enabled: _detail.canLabel,
              disabledReason:
                  'Changing labels needs triage access on this tracker.',
              options: (choices) => choices.labels,
              held: _labels,
              onPick: (labels) => _labels = labels,
              edit: (values) => BridgeIssueEdit(labels: values),
              empty: 'This tracker has no labels.',
              failed: 'The labels could not be read',
            ),
            _picker(
              key: const Key('issue assignees'),
              emptyLabel: 'No one assigned',
              tooltip: 'Change assignees',
              enabled: _detail.canAssign,
              disabledReason: 'You cannot assign people here.',
              options: (choices) => choices.assignees,
              held: _people,
              onPick: (people) => _people = people,
              edit: (values) => BridgeIssueEdit(assignees: values),
              empty: 'Nobody can be assigned here.',
              failed: 'The people could not be read',
            ),
          ],
        ),
        const SizedBox(height: WsMetrics.space4),
        DetailText(
          state: widget.state,
          edit: _body,
          text: _detail.rawBody,
          canEdit: _detail.canEdit,
          multiline: true,
          fieldLabel: 'Issue description',
          failure: _notUpdated,
          write: (body) => _update(BridgeIssueEdit(body: body)),
          onSaved: () async {},
          shown: Column(
            crossAxisAlignment: .stretch,
            children: [
              if (_detail.body.trim().isEmpty)
                Text(
                  'No description provided.',
                  style: muted.copyWith(fontStyle: .italic),
                )
              else
                MarkdownView(text: _detail.body, chat: true),
              if (_detail.reactions case final reactions?)
                ReactionBar(
                  reactions: reactions,
                  canReact: _detail.canReact,
                  onReact: (content, reacted) => _react(null, content, reacted),
                ),
            ],
          ),
        ),
        if (_detail.linked.isNotEmpty) ...[
          const SizedBox(height: WsMetrics.space4),
          Text('Linked pull requests', style: heading),
          for (final pull in _detail.linked)
            Padding(
              padding: const .only(top: WsMetrics.space1),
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
                      overflow: .ellipsis,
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
            alignment: .centerLeft,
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
              padding: const .only(top: WsMetrics.space3),
              child: Column(
                crossAxisAlignment: .stretch,
                children: [
                  Row(
                    spacing: WsMetrics.space2,
                    children: [
                      Text(
                        '${comment.author ?? 'Someone'} · ${activityTime(context, comment.at)}',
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
                  ReactionBar(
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
              padding: const .only(top: WsMetrics.space2),
              child: Text(
                '${event.actor ?? 'Someone'} ${issueEventSentence(event)} · '
                '${activityTime(context, event.at)}',
                style: muted,
              ),
            ),
        const SizedBox(height: WsMetrics.space4),
        if (_detail.canComment)
          CallbackShortcuts(
            bindings: {
              const SingleActivator(.enter, meta: true): () =>
                  unawaited(_send()),
              const SingleActivator(.enter, control: true): () =>
                  unawaited(_send()),
            },
            child: Column(
              crossAxisAlignment: .stretch,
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
                  mainAxisAlignment: .end,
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
                        entries: (choose) =>
                            choiceRows(_audiences, _audience, choose),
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
    required String emptyLabel,
    required BridgeIssueEdit Function(List<String>) edit,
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
    final label = held.isEmpty
        ? emptyLabel
        : held.map((item) => item.shown).join(', ');
    if (!enabled) {
      return Tooltip(
        message: disabledReason,
        child: Text(label, style: smallStyle(context.ws.textMuted)),
      );
    }
    return FutureBuilder<BridgeIssueCandidates?>(
      future: _choices,
      builder: (context, snapshot) => MenuButton<BridgeIssueChoice>(
        key: key,
        tooltip: tooltip,
        onClose: () {
          if (snapshot.connectionState == .done && snapshot.data == null) {
            setState(() {
              _choices = _readChoices();
            });
          }
        },
        trigger: (open) => SecondaryButton(label: label, onPressed: open),
        onSelected: (picked) {
          final next = held
              .where((item) => item.value != picked.value)
              .toList();
          if (next.length == held.length) next.add(picked);
          setState(() => onPick(next));
          final values = [for (final item in next) item.value];
          unawaited(
            widget.state.reported(_notUpdated, () => _update(edit(values))),
          );
        },
        entries: (choose) {
          List<MenuEntry> notice(String text) => [
            MenuWidget(
              Padding(padding: const .all(WsMetrics.space3), child: Text(text)),
            ),
          ];
          final choices = snapshot.data;
          if (choices == null) {
            return notice(
              snapshot.connectionState == .done ? failed : 'Loading…',
            );
          }
          final all = {
            for (final item in [...held, ...options(choices)]) item.value: item,
          }.values.toList();
          if (all.isEmpty) return notice(empty);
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
