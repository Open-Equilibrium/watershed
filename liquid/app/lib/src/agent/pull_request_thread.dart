import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../pasted_keys/key_pastes.dart';
import '../rust/api/git.dart';
import '../session/backend.dart';
import '../session/review_drafts.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/markdown_view.dart';
import 'checkout_pull_request.dart';
import 'failures.dart';
import 'git_list.dart';
import 'pull_request_actions.dart';
import 'pull_request_prompts.dart';
import 'pull_request_review.dart';
import 'reactions.dart';

const commentMaxLength = 65536;

class const PullRequestThreadView({
  super.key,
  required final SessionState state,
  required final GitBackend git,
  final StartPlace? project,
  required final int number,
  required final PullRequestPlace place,
  required final BridgeReviewThread thread,
  required final BridgePullRequestDetail? detail,
  required final VoidCallback onChanged,
}) extends StatefulWidget {
  @override
  State<PullRequestThreadView> createState() => _PullRequestThreadViewState();
}

class _PullRequestThreadViewState() extends State<PullRequestThreadView> {
  late final _draft = (widget.place, widget.thread.id);
  late final _reply = TextEditingController(
    text: widget.state.replyDrafts[_draft],
  );
  final _more = <BridgeThreadComment>[];
  final _edited = <String, String>{};
  final _edit = TextEditingController();
  String? _editing;
  String? _cursor;
  var _open = false;
  var _busy = false;
  var _preparing = false;

  @override
  void initState() {
    super.initState();
    _cursor = widget.thread.more;
    _open = !widget.thread.resolved;
  }

  @override
  void didUpdateWidget(PullRequestThreadView old) {
    super.didUpdateWidget(old);
    if (old.thread != widget.thread) {
      _more.clear();
      _cursor = widget.thread.more;
    }
  }

  @override
  void dispose() {
    _reply.dispose();
    _edit.dispose();
    super.dispose();
  }

  List<BridgeThreadComment> get _comments => [
    for (final comment in [...widget.thread.comments, ..._more])
      if (_edited[comment.id] case final body?)
        BridgeThreadComment(
          id: comment.id,
          author: comment.author,
          body: body,
          at: comment.at,
          canEdit: comment.canEdit,
        )
      else
        comment,
  ];

  Terminology get _terms => pullRequestTerms(widget.state, widget.place.url);

  Future<void> _fix(BridgePullRequestDetail detail) async {
    if (_preparing) return;
    final terms = _terms;
    final comments = _comments;
    setState(() => _preparing = true);
    await fillOrCheckOut(
      widget.state,
      widget.git,
      widget.place.url,
      (inThisThread) => fixThread(
        detail,
        terms,
        widget.thread,
        comments,
        inThisThread: inThisThread,
      ),
      project: widget.project,
    );
    if (mounted) setState(() => _preparing = false);
  }

  void _addToChat(BridgePullRequestDetail detail) {
    fillComposer(widget.state, (
      prompt: '',
      comments: [
        pullRequestContext(detail, _terms),
        threadFinding(widget.thread, detail.number, _comments, clipped: false),
      ],
    ));
    widget.state.notify(.info, 'Added to the composer');
  }

  void _startEdit(BridgeThreadComment comment) => setState(() {
    _editing = comment.id;
    _edit.text = comment.body;
  });

  Future<void> _save(String id) async {
    final body = _edit.text.trim();
    if (body.isEmpty) return;
    await _run(() async {
      await _git.updatePullRequestComment(widget.number, id, body);
      if (!mounted) return;
      setState(() {
        _edited[id] = body;
        _editing = null;
      });
      widget.onChanged();
    }, 'The comment could not be saved');
  }

  GitBackend get _git => widget.git;

  Future<void> _run(Future<void> Function() call, String failure) async {
    if (_busy) return;
    final state = widget.state;
    setState(() => _busy = true);
    await state.reported(failure, () async {
      await call();
    });
    if (mounted) setState(() => _busy = false);
  }

  Future<void> _loadMore() async {
    final cursor = _cursor;
    if (cursor == null) return;
    await _run(() async {
      final page = await _git.pullRequestThreadComments(
        widget.number,
        widget.thread.id,
        cursor,
      );
      if (!mounted) return;
      setState(() {
        _more.addAll(page.comments);
        _cursor = page.more;
      });
    }, 'Could not load more comments');
  }

  Future<void> _send() async {
    final body = _reply.text.trim();
    if (body.isEmpty) return;
    final drafts = widget.state.replyDrafts;
    await _run(() async {
      await _git.replyToPullRequestThread(
        widget.number,
        widget.thread.id,
        body,
      );
      if (drafts[_draft]?.trim() == body) drafts.remove(_draft);
      if (!mounted) return;
      if (_reply.text.trim() == body) _reply.clear();
      widget.onChanged();
    }, 'Could not reply');
  }

  Future<bool> _react(
    BridgeThreadComment comment,
    String content,
    bool reacted,
  ) => reactToPullRequest(
    widget.state,
    _git,
    widget.number,
    comment.id,
    content,
    reacted,
    () async {
      if (mounted) widget.onChanged();
    },
  );

  Future<void> _resolve() => _run(() async {
    await _git.resolvePullRequestThread(
      widget.number,
      widget.thread.id,
      resolved: !widget.thread.resolved,
    );
    if (mounted) widget.onChanged();
  }, widget.thread.resolved ? 'Could not unresolve' : 'Could not resolve');

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final thread = widget.thread;
    final detail = widget.detail;
    final canReply = detail?.reply ?? false;
    final canResolve = detail?.resolve ?? false;
    final canEdit = detail?.editComment ?? false;
    final comments = _comments;
    final remarks = threadText(comments).isNotEmpty;
    final count = thread.commentCount;
    final muted = smallStyle(ws.textMuted);
    final heading =
        '${thread.resolved ? 'Resolved' : 'Open'} · '
        '$count ${count == 1 ? 'comment' : 'comments'}';
    return Container(
      margin: const .all(WsMetrics.space3),
      padding: const .all(WsMetrics.space3),
      decoration: roundedBox(ws.surface, border: ws.border),
      child: Column(
        crossAxisAlignment: .stretch,
        spacing: WsMetrics.space2,
        children: [
          Wrap(
            alignment: .spaceBetween,
            crossAxisAlignment: .center,
            spacing: WsMetrics.space2,
            runSpacing: WsMetrics.space1,
            children: [
              InkWell(
                onTap: () => setState(() => _open = !_open),
                child: Row(
                  mainAxisSize: .min,
                  spacing: WsMetrics.space2,
                  children: [
                    Text(heading, style: muted),
                    if (thread.outdated)
                      Text(
                        'Outdated',
                        style: muted.copyWith(color: ws.warning),
                      ),
                  ],
                ),
              ),
              if (detail != null && remarks)
                Wrap(
                  spacing: WsMetrics.space2,
                  children: [
                    if (!thread.resolved)
                      ValueListenableBuilder(
                        valueListenable: widget.state.open,
                        builder: (context, _, _) => GhostButton(
                          icon: LucideIcons.wrench,
                          label: _preparing
                              ? 'Preparing...'
                              : (fixesIn(
                                      widget.state.thread,
                                      widget.state,
                                      widget.project,
                                    )
                                    ? 'Fix'
                                    : 'Fix in a thread'),
                          onPressed: () => unawaited(_fix(detail)),
                        ),
                      ),
                    GhostButton(
                      icon: LucideIcons.messageSquarePlus,
                      label: 'Add to chat',
                      onPressed: () => _addToChat(detail),
                    ),
                  ],
                ),
            ],
          ),
          if (_open) ...[
            for (final comment in comments)
              if (_editing == comment.id)
                _CommentEditor(
                  id: comment.id,
                  controller: _edit,
                  onSave: () => unawaited(_save(comment.id)),
                  onCancel: () => setState(() => _editing = null),
                )
              else
                _Comment(
                  comment: comment,
                  onEdit: canEdit && comment.canEdit
                      ? () => _startEdit(comment)
                      : null,
                  onReact: (detail?.may.react ?? false)
                      ? (content, reacted) => _react(comment, content, reacted)
                      : null,
                ),
            if (_cursor != null)
              Align(
                alignment: .centerLeft,
                child: GhostButton(
                  label: 'Load more comments',
                  onPressed: () => unawaited(_loadMore()),
                ),
              ),
            if (canReply)
              CallbackShortcuts(
                bindings: {
                  const SingleActivator(.enter, meta: true): () =>
                      unawaited(_send()),
                  const SingleActivator(.enter, control: true): () =>
                      unawaited(_send()),
                },
                child: WithoutKeys(
                  builder: (keys) => TextField(
                    key: Key('thread reply ${thread.id}'),
                    controller: _reply,
                    inputFormatters: [keys],
                    contextMenuBuilder: keys.menu,
                    onChanged: (text) =>
                        widget.state.replyDrafts[_draft] = text,
                    minLines: 1,
                    maxLines: 4,
                    style: compactStyle(ws.text),
                    decoration: .collapsed(
                      hintText: 'Reply',
                      hintStyle: TextStyle(color: ws.textMuted),
                    ),
                  ),
                ),
              ),
            Wrap(
              alignment: .end,
              spacing: WsMetrics.space2,
              children: [
                if (canResolve && thread.canResolve)
                  SecondaryButton(
                    key: Key('thread resolve ${thread.id}'),
                    label: thread.resolved ? 'Unresolve' : 'Resolve',
                    onPressed: () => unawaited(_resolve()),
                  ),
                if (canReply)
                  ValueListenableBuilder(
                    valueListenable: _reply,
                    builder: (context, typed, _) => PrimaryButton(
                      key: Key('thread send ${thread.id}'),
                      label: 'Reply',
                      onPressed: typed.text.trim().isEmpty
                          ? null
                          : () => unawaited(_send()),
                      disabledReason: 'Write something first',
                    ),
                  ),
              ],
            ),
          ],
        ],
      ),
    );
  }
}

class const _Comment({
  required final BridgeThreadComment comment,
  required final VoidCallback? onEdit,
  required final Future<bool> Function(String content, bool reacted)? onReact,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final when = activityTime(comment.at);
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Text(
          '${comment.author ?? 'Someone'} · $when',
          style: smallStyle(ws.textMuted, WsMetrics.fwMedium),
        ),
        Row(
          crossAxisAlignment: .start,
          children: [
            Expanded(child: MarkdownView(text: comment.body, chat: true)),
            if (onEdit case final edit?)
              LiquidIconButton(
                icon: LucideIcons.pencil,
                tooltip: 'Edit comment',
                onPressed: edit,
              ),
          ],
        ),
        ReactionBar(
          key: ValueKey(comment.id),
          reactions: comment.reactions ?? const [],
          canReact: onReact != null,
          onReact: onReact ?? (_, _) async => false,
        ),
      ],
    );
  }
}

class const _CommentEditor({
  required final String id,
  required final TextEditingController controller,
  required final VoidCallback onSave,
  required final VoidCallback onCancel,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(.enter, meta: true): onSave,
        const SingleActivator(.enter, control: true): onSave,
        const SingleActivator(.escape): onCancel,
      },
      child: Column(
        crossAxisAlignment: .stretch,
        spacing: WsMetrics.space2,
        children: [
          WithoutKeys(
            builder: (keys) => TextField(
              key: Key('edit $id'),
              contextMenuBuilder: keys.menu,
              controller: controller,
              autofocus: true,
              minLines: 1,
              maxLines: 8,
              inputFormatters: [
                keys,
                LengthLimitingTextInputFormatter(commentMaxLength),
              ],
              style: compactStyle(ws.text),
              decoration: .collapsed(
                hintText: 'Edit comment',
                hintStyle: TextStyle(color: ws.textMuted),
              ),
            ),
          ),
          Wrap(
            alignment: .end,
            spacing: WsMetrics.space2,
            children: [
              GhostButton(label: 'Cancel', onPressed: onCancel),
              ValueListenableBuilder(
                valueListenable: controller,
                builder: (context, typed, _) => PrimaryButton(
                  label: 'Save',
                  onPressed: typed.text.trim().isEmpty ? null : onSave,
                  disabledReason: 'Write something first',
                ),
              ),
            ],
          ),
        ],
      ),
    );
  }
}
