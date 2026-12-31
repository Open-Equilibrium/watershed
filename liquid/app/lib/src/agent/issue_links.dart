import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../menu.dart';
import '../search_menu.dart';
import '../session/thread_search.dart' show holdsWords, searchWords;
import '../rust/api/git.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../waits.dart';
import 'failures.dart';

class const IssueThreadLinks({
  super.key,
  required final SessionState state,
  required final GitBackend git,
  required final String? address,
  required final String? environment,
  required final BridgeIssueDetail detail,
}) extends StatefulWidget {
  @override
  State<IssueThreadLinks> createState() => _IssueThreadLinksState();
}

class _IssueThreadLinksState() extends State<IssueThreadLinks> with Waits {
  late final _host = _state.hostOf(widget.address, widget.environment);
  late Future<List<IssueThread>?> _threads = _read();

  SessionState get _state => widget.state;
  IssueSummary get _issue => widget.detail.summary;

  Future<List<IssueThread>?> _read() => widget.git
      .issueThreads(_issue.reference)
      .then<List<IssueThread>?>(
        (threads) => threads,
        onError: (Object _) => null,
      );

  Future<void> _change(
    HostBackend host,
    String root,
    String thread, {
    required bool link,
  }) async {
    await waitFor(
      () => _state.reported(
        'Could not ${link ? 'link' : 'unlink'} the issue. The server refused it',
        () async {
          if (link) {
            await host.linkIssue(
              root,
              thread,
              _issue.reference,
              url: _issue.url,
              displayKey: _issue.displayKey,
              title: widget.detail.rawTitle,
            );
          } else {
            await host.unlinkIssue(root, thread, _issue.reference);
          }
        },
      ),
    );
    if (!mounted) return;
    setState(() {
      _threads = _read();
    });
  }

  Future<void> _choose(List<IssueThread> linked) async {
    final picked = await showDialog<HostThread>(
      context: context,
      builder: (context) => _ThreadChooser(
        state: _state,
        host: _host,
        address: widget.address,
        linked: {for (final thread in linked) thread.id},
      ),
    );
    if (picked == null) return;
    await _change(picked.host, picked.root, picked.thread.id, link: true);
  }

  void _open(String id) {
    if (_state.listedThread(id, _host) case final listed?) {
      unawaited(_state.openListed(listed));
    } else if (widget.environment case final environment?) {
      unawaited(_state.openSource(id, environment: environment));
    }
  }

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: _state.current,
    builder: (context, thread, _) => FutureBuilder(
      future: _threads,
      builder: (context, threads) => _links(thread, threads),
    ),
  );

  Widget _links(
    ThreadSession thread,
    AsyncSnapshot<List<IssueThread>?> snapshot,
  ) {
    {
      final done = snapshot.connectionState == .done;
      final threads = snapshot.data;
      final current = thread.key.thread;
      final linked = threads?.any((t) => t.id == current) ?? false;
      final label = threads == null
          ? 'Linked threads'
          : 'Linked from ${plural(threads.length, 'thread')}';
      return Row(
        mainAxisSize: .min,
        children: [
          if ((threads?.isNotEmpty ?? false) || (done && threads == null))
            MenuButton<String>(
              key: const Key('issue linked threads'),
              tooltip: label,
              trigger: (open) => GhostButton(
                icon: LucideIcons.messagesSquare,
                label: threads == null ? '?' : '${threads.length}',
                onPressed: () => open?.call(),
              ),
              onSelected: _open,
              entries: (choose) => [
                if (threads == null)
                  MenuWidget(
                    const Padding(
                      padding: .all(WsMetrics.space3),
                      child: Text('The linked threads could not be read.'),
                    ),
                  )
                else
                  for (final thread in threads)
                    MenuRow(
                      label: thread.title.isEmpty
                          ? 'Untitled thread'
                          : thread.title,
                      detail: thread.archived ? 'Archived' : null,
                      onTap: () => choose(thread.id),
                    ),
              ],
            ),
          if ((thread.host, thread.root) case (final host?, final root?)
              when !thread.draft && identical(host, _host))
            LiquidIconButton(
              icon: linked ? LucideIcons.unlink2 : LucideIcons.link,
              tooltip: linked
                  ? 'Unlink from this thread'
                  : 'Link to this thread',
              semanticsLabel: linked ? 'Unlink from thread' : 'Link to thread',
              on: linked,
              disabledReason: waiting
                  ? 'Saving the link…'
                  : 'Reading the linked threads…',
              onPressed: waiting || !done
                  ? null
                  : () =>
                        unawaited(_change(host, root, current, link: !linked)),
            )
          else
            LiquidIconButton(
              icon: LucideIcons.link,
              tooltip: 'Link to thread',
              disabledReason: waiting
                  ? 'Saving the link…'
                  : 'Reading the linked threads…',
              onPressed: waiting || !done
                  ? null
                  : () => unawaited(_choose(threads ?? const [])),
            ),
        ],
      );
    }
  }
}

class const _ThreadChooser({
  required final SessionState state,
  required final HostBackend? host,
  required final String? address,
  required final Set<String> linked,
}) extends StatelessWidget {
  static String _project(HostThread listed) =>
      listed.root
          .split(RegExp(r'[/\\]'))
          .where((p) => p.isNotEmpty)
          .lastOrNull ??
      listed.root;

  @override
  Widget build(BuildContext context) {
    final active = [
      for (final listed in state.recent.value)
        if (!listed.thread.archived) listed,
    ];
    final here = [
      for (final listed in active)
        if (identical(listed.host, host)) listed,
    ];
    final place = state.hostNameOf(address);
    return ActionDialog(
      title: 'Link issue to a thread',
      actions: const [],
      dismiss: 'Cancel',
      children: [
        ConstrainedBox(
          constraints: const BoxConstraints(maxHeight: 360),
          child: SearchMenu(
            searchKey: const Key('issue thread search'),
            hint: 'Search threads or projects...',
            empty: 'No active threads on $place yet',
            find: (typed) {
              final words = searchWords(typed);
              return Found(
                [
                  for (final listed in here)
                    if (holdsWords(
                      '${listed.thread.title} ${_project(listed)}',
                      words,
                    ))
                      _row(context, listed),
                ],
                note: active.length > here.length
                    ? 'Threads on other environments can’t be linked here.'
                    : null,
              );
            },
          ),
        ),
      ],
    );
  }

  MenuRow _row(BuildContext context, HostThread listed) {
    final free = !linked.contains(listed.thread.id);
    return MenuRow(
      label: listed.thread.title.isEmpty
          ? 'Untitled thread'
          : listed.thread.title,
      trailing: Text(
        free ? _project(listed) : 'Linked',
        style: smallStyle(context.ws.textMuted),
      ),
      onTap: free ? () => Navigator.of(context).pop(listed) : null,
    );
  }
}
