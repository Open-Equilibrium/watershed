import 'dart:async';

import 'package:flutter/material.dart';

import '../comment_field.dart';
import '../controls.dart';
import '../rust/api/git.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/backend.dart';
import '../session/review_drafts.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'checkout_pull_request.dart';
import 'failures.dart';
import 'pull_request_actions.dart';
import 'pull_request_prompts.dart';
import 'pull_request_review.dart';
import 'remote_comment.dart';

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
  final _more = <ThreadComment>[];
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
    _edit.dispose();
    super.dispose();
  }

  List<ThreadComment> get _comments => [
    for (final comment in [...widget.thread.comments, ..._more])
      if (_edited[comment.id] case final body?)
        ThreadComment(
          reactions: comment.reactions,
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

  void _startEdit(ThreadComment comment) => setState(() {
    _editing = comment.id;
    _edit.text = comment.body;
  });

  Future<bool> _save(String id, String body) => _run(() async {
    await _git.updatePullRequestComment(widget.number, id, body);
    if (!mounted) return;
    setState(() {
      _edited[id] = body;
      _editing = null;
    });
    widget.onChanged();
  }, 'The comment could not be saved');

  GitBackend get _git => widget.git;

  Future<bool> _run(Future<void> Function() call, String failure) async {
    if (_busy) return false;
    final state = widget.state;
    setState(() => _busy = true);
    final done = await state.reported(failure, call);
    if (mounted) setState(() => _busy = false);
    return done;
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

  Future<bool> _send(String body) => _run(() async {
    await _git.replyToPullRequestThread(widget.number, widget.thread.id, body);
    if (mounted) widget.onChanged();
  }, 'Could not reply');

  Future<bool> _react(ThreadComment comment, String content, bool reacted) =>
      reactToPullRequest(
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
    final canEdit = detail?.editComment ?? false;
    final resolve = (detail?.resolve ?? false) && thread.canResolve
        ? SecondaryButton(
            key: Key('thread resolve ${thread.id}'),
            label: thread.resolved ? 'Unresolve' : 'Resolve',
            onPressed: () => unawaited(_resolve()),
          )
        : null;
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
              InkButton(
                expanded: _open,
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
                CommentField(
                  key: ValueKey((#edit, comment.id)),
                  fieldKey: Key('edit ${comment.id}'),
                  text: _edit,
                  hint: 'Edit comment',
                  send: 'Save',
                  onSend: (body) => _save(comment.id, body),
                  onCancel: () => setState(() => _editing = null),
                  autofocus: true,
                  maxLines: 8,
                  maxLength: commentMaxLength,
                )
              else
                RemoteComment(
                  id: comment.id,
                  author: comment.author,
                  at: comment.at,
                  body: comment.body,
                  reactions: comment.reactions,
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
              CommentField(
                key: const ValueKey(#reply),
                fieldKey: Key('thread reply ${thread.id}'),
                draft: (widget.state.replyDrafts, _draft),
                hint: 'Reply',
                send: 'Reply',
                onSend: _send,
                extras: [?resolve],
              )
            else if (resolve != null)
              Align(alignment: .centerRight, child: resolve),
          ],
        ],
      ),
    );
  }
}
