import 'dart:async';

import 'package:flutter/material.dart';

import '../choice_rows.dart';
import '../comment_field.dart';
import '../controls.dart';
import '../owns.dart';
import '../menu.dart';
import '../rust/api/git.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/markdown_view.dart';
import 'failures.dart';
import 'git_list.dart';
import 'reactions.dart';
import '../waits.dart';
import 'remote_comment.dart';
import 'remote_text.dart';

class _IssueDraft() {
  var audience = 'internal';
  final text = <String, String>{};
  var separate = false;
}

final _drafts = <String, _IssueDraft>{};
final _draftsChanged = ValueNotifier<int>(0);

const _notUpdated = 'The issue could not be updated';

const _audiences = [
  ('internal', 'Internal note'),
  ('public', 'Reply to customer'),
];

String _audienceLabel(String value) =>
    _audiences.firstWhere((a) => a.$1 == value).$2;

String issueEventSentence(IssueEvent event) {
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

class _IssueDetailViewState() extends State<IssueDetailView> with Waits, Owns {
  late final _comment = own(TextEditingController());
  late final _title = own(RemoteEdit());
  late final _body = own(RemoteEdit());
  final _older = <IssueComment>[];
  String? _cursor;
  var _busy = false;
  Future<BridgeIssueCandidates?>? _choices;

  BridgeIssueDetail get _detail => widget.detail;

  late var _labels = _detail.labels;
  late var _people = _detail.assignees;
  late final _draftKey = '${widget.environment}:${_detail.summary.url}';
  late var _audience = _drafts[_draftKey]?.audience ?? 'internal';

  IssueRef get _reference => _detail.summary.reference;

  GitBackend get _git => widget.git;

  @override
  void initState() {
    super.initState();
    _cursor = _detail.commentsCursor;
    if (_detail.canLabel || _detail.canAssign) _choices = _readChoices();
    _comment
      ..text = _drafts[_draftKey]?.text[_audience] ?? ''
      ..addListener(_keepDraft);
    listen(_draftsChanged, _showDraft);
  }

  void _keepDraft() {
    final draft = _drafts[_draftKey] ??= _IssueDraft();
    draft.audience = _audience;
    if (_comment.text.isEmpty) {
      draft.text.remove(_audience);
      if (draft.text.isEmpty && _audience == 'internal') {
        _drafts.remove(_draftKey);
      }
    } else {
      draft.text[_audience] = _comment.text;
    }
  }

  void _select(String audience) {
    final draft = _drafts[_draftKey];
    if (draft != null && !draft.separate) draft.text.remove(_audience);
    setState(() => _audience = audience);
    if (draft != null && draft.separate) {
      _comment.text = draft.text[audience] ?? '';
    }
    _keepDraft();
  }

  void _showDraft() {
    final text = _drafts[_draftKey]?.text[_audience];
    if (text != null && text != _comment.text) _comment.text = text;
  }

  void _restoreDraft(String issue, String audience, String body) {
    final draft = _drafts[issue] ??= _IssueDraft();
    draft.separate = true;
    final typed = draft.text[audience];
    draft.text[audience] = [body, ?typed].join('\n\n');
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

  Future<void> _queue = Future.value();
  var _writes = 0;

  Future<void> _run(Future<void> Function() call, String failure) =>
      widget.state.reported(failure, () => _queued(call));

  Future<void> _queued(Future<void> Function() call) {
    _writes++;
    final done = _queue.then((_) async {
      if (mounted) setState(() => _busy = true);
      try {
        await call();
      } finally {
        if (--_writes == 0) widget.onChanged();
        if (mounted) setState(() => _busy = false);
      }
    });
    _queue = done.onError((Object _, _) {});
    return done;
  }

  Future<void> _update(IssueEdit edit) =>
      _queued(() => _git.updateIssue(_reference, edit));

  Future<void> _loadOlder() async {
    final cursor = _cursor;
    if (cursor == null) return;
    await waitFor(
      () => widget.state.reported('Older comments could not be read', () async {
        final page = await _git.issueComments(_reference, cursor);
        if (mounted) {
          setState(() {
            _older.addAll(page.comments);
            _cursor = page.more;
          });
        }
      }),
    );
  }

  bool _send(String _) {
    unawaited(_post(_comment.text));
    return true;
  }

  Future<void> _post(String body) async {
    final sentTo = _audience;
    final audience = _detail.commentAudiences ? sentTo : null;
    final issue = _draftKey;
    _comment.clear();
    await _run(
      () async {
        try {
          await _git.commentOnIssue(_reference, body, audience: audience);
          if (_drafts[issue]?.text.isEmpty ?? false) _drafts.remove(issue);
          if (mounted && _audience == sentTo && _comment.text.isEmpty) {
            setState(() => _audience = 'internal');
            _drafts[issue]?.audience = 'internal';
            _draftsChanged.value++;
          }
        } on Object {
          _restoreDraft(issue, sentTo, body);
          rethrow;
        }
      },
      audience == null
          ? 'The comment could not be posted'
          : 'The comment could not be posted. Your draft is under “${_audienceLabel(sentTo)}”',
    );
  }

  Future<BridgeIssueCandidates?> _readChoices() {
    final reference = _reference;
    return widget.state.tryRead(
      _git.issueCandidates(
        IssueScope(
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
        RemoteText(
          state: widget.state,
          edit: _title,
          text: _detail.rawTitle,
          canEdit: _detail.canEdit,
          fieldLabel: 'Issue title',
          failure: _notUpdated,
          write: (title) => _update(IssueEdit(title: title)),
          shown: Text(summary.title, style: heading),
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
              edit: (values) => IssueEdit(labels: values),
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
              edit: (values) => IssueEdit(assignees: values),
              empty: 'Nobody can be assigned here.',
              failed: 'The people could not be read',
            ),
          ],
        ),
        const SizedBox(height: WsMetrics.space4),
        RemoteText(
          state: widget.state,
          edit: _body,
          text: _detail.rawBody,
          canEdit: _detail.canEdit,
          multiline: true,
          fieldLabel: 'Issue description',
          failure: _notUpdated,
          write: (body) => _update(IssueEdit(body: body)),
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
                  onReact: _detail.canReact
                      ? (content, reacted) => _react(null, content, reacted)
                      : null,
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
                    child: OneLine(
                      '#${pull.number} ${pull.title}',
                      TextStyle(color: ws.text),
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
              label: waiting ? 'Loading…' : 'Load older comments',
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
              child: RemoteComment(
                id: comment.id,
                author: comment.author,
                at: comment.at,
                body: comment.body,
                internal: comment.internal,
                reactions: comment.reactions,
                onReact: _detail.canReact
                    ? (content, reacted) => _react(comment.id, content, reacted)
                    : null,
              ),
            )
          else if (item.event case final event?)
            Padding(
              padding: const .only(top: WsMetrics.space2),
              child: Text(
                '${event.actor ?? 'Someone'} ${issueEventSentence(event)} · '
                '${activityTime(event.at)}',
                style: muted,
              ),
            ),
        const SizedBox(height: WsMetrics.space4),
        if (_detail.canComment)
          CommentField(
            key: ValueKey(_audience),
            fieldKey: const Key('issue comment'),
            text: _comment,
            hint: 'Leave a comment',
            label: 'Add a comment',
            send: _busy ? 'Posting comment' : 'Comment',
            onSend: _send,
            minLines: 2,
            maxLines: 8,
            style: Theme.of(context).textTheme.bodyLarge,
            decoration: InputDecoration(
              filled: _detail.commentAudiences && _audience == 'internal',
              fillColor: ws.warning.withValues(alpha: 0.08),
            ),
            extras: [
              if (_detail.commentAudiences)
                MenuButton<String>(
                  key: const Key('issue comment audience'),
                  tooltip: 'Comment audience',
                  trigger: (open) => GhostButton(
                    label: _audienceLabel(_audience),
                    onPressed: () => open?.call(),
                  ),
                  onSelected: _select,
                  entries: (choose) =>
                      choiceRows(_audiences, _audience, choose),
                ),
            ],
          )
        else
          Text('You cannot comment here.', style: muted),
      ],
    );
  }

  Widget _picker({
    required Key key,
    required String emptyLabel,
    required IssueEdit Function(List<String>) edit,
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
          unawaited(
            widget.state.reported(
              _notUpdated,
              () => _update(edit([for (final item in next) item.value])),
            ),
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
