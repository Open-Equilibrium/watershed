import 'dart:async';

import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import '../controls.dart';
import '../rust/api/git.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/markdown_view.dart';

class PullRequestThreadView extends StatefulWidget {
  const PullRequestThreadView({
    super.key,
    required this.state,
    required this.number,
    required this.url,
    required this.thread,
    required this.canReply,
    required this.canResolve,
    required this.onChanged,
  });

  final SessionState state;
  final int number;
  final String url;
  final BridgeReviewThread thread;
  final bool canReply;
  final bool canResolve;
  final VoidCallback onChanged;

  @override
  State<PullRequestThreadView> createState() => _PullRequestThreadViewState();
}

class _PullRequestThreadViewState extends State<PullRequestThreadView> {
  late final _draft = '${widget.url} ${widget.thread.id}';
  late final _reply = TextEditingController(
    text: widget.state.replyDrafts[_draft],
  );
  final _more = <BridgeThreadComment>[];
  String? _cursor;
  var _open = false;
  var _busy = false;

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
    super.dispose();
  }

  GitBackend get _git => widget.state.git.value.backend;

  Future<void> _run(Future<void> Function() call, String failure) async {
    if (_busy) return;
    final state = widget.state;
    setState(() => _busy = true);
    try {
      await call();
    } on Object catch (error) {
      state.notify(NoticeLevel.error, '$failure. $error');
    }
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
    final count = thread.commentCount;
    final muted = TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textMuted);
    final heading =
        '${thread.resolved ? 'Resolved' : 'Open'} · '
        '$count ${count == 1 ? 'comment' : 'comments'}';
    return Container(
      margin: const EdgeInsets.all(WsMetrics.space3),
      padding: const EdgeInsets.all(WsMetrics.space3),
      decoration: BoxDecoration(
        color: ws.surface,
        border: Border.all(color: ws.border),
        borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: WsMetrics.space2,
        children: [
          InkWell(
            onTap: () => setState(() => _open = !_open),
            child: Row(
              spacing: WsMetrics.space2,
              children: [
                Text(heading, style: muted),
                if (thread.outdated)
                  Text('Outdated', style: muted.copyWith(color: ws.warning)),
              ],
            ),
          ),
          if (_open) ...[
            for (final comment in [...thread.comments, ..._more])
              _Comment(comment: comment),
            if (_cursor != null)
              Align(
                alignment: Alignment.centerLeft,
                child: GhostButton(
                  label: 'Load more comments',
                  onPressed: () => unawaited(_loadMore()),
                ),
              ),
            if (widget.canReply)
              TextField(
                key: Key('thread reply ${thread.id}'),
                controller: _reply,
                onChanged: (text) => widget.state.replyDrafts[_draft] = text,
                minLines: 1,
                maxLines: 4,
                style: TextStyle(fontSize: WsMetrics.fsCompact, color: ws.text),
                decoration: InputDecoration.collapsed(
                  hintText: 'Reply',
                  hintStyle: TextStyle(color: ws.textMuted),
                ),
              ),
            Wrap(
              alignment: WrapAlignment.end,
              spacing: WsMetrics.space2,
              children: [
                if (widget.canResolve && thread.canResolve)
                  SecondaryButton(
                    key: Key('thread resolve ${thread.id}'),
                    label: thread.resolved ? 'Unresolve' : 'Resolve',
                    onPressed: () => unawaited(_resolve()),
                  ),
                if (widget.canReply)
                  PrimaryButton(
                    key: Key('thread send ${thread.id}'),
                    label: 'Reply',
                    onPressed: () => unawaited(_send()),
                  ),
              ],
            ),
          ],
        ],
      ),
    );
  }
}

class _Comment extends StatelessWidget {
  const _Comment({required this.comment});

  final BridgeThreadComment comment;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final time = DateTime.tryParse(comment.at)?.toLocal();
    final when = time == null
        ? comment.at
        : DateFormat('MMM d, HH:mm').format(time);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(
          '${comment.author ?? 'Someone'} · $when',
          style: TextStyle(
            fontSize: WsMetrics.fsSmall,
            fontWeight: WsMetrics.fwMedium,
            color: ws.textMuted,
          ),
        ),
        MarkdownView(text: comment.body, chat: true),
      ],
    );
  }
}
