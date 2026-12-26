import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../menu.dart';
import '../rust/api/git.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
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

class _IssueThreadLinksState() extends State<IssueThreadLinks> {
  late final _host = _state.hostOf(widget.address, widget.environment);
  late Future<List<BridgeIssueThread>?> _threads = _read();
  var _busy = false;

  SessionState get _state => widget.state;
  BridgeIssueSummary get _issue => widget.detail.summary;

  Future<List<BridgeIssueThread>?> _read() => widget.git
      .issueThreads(_issue.reference)
      .then<List<BridgeIssueThread>?>(
        (threads) => threads,
        onError: (Object _) => null,
      );

  Future<void> _change(
    HostBackend host,
    String root,
    String thread, {
    required bool link,
  }) async {
    setState(() => _busy = true);
    await _state.reported(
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
    );
    if (!mounted) return;
    setState(() {
      _busy = false;
      _threads = _read();
    });
  }

  Future<void> _choose(List<BridgeIssueThread> linked) async {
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
    AsyncSnapshot<List<BridgeIssueThread>?> snapshot,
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
              disabledReason: _busy
                  ? 'Saving the link…'
                  : 'Reading the linked threads…',
              onPressed: _busy || !done
                  ? null
                  : () =>
                        unawaited(_change(host, root, current, link: !linked)),
            )
          else
            LiquidIconButton(
              icon: LucideIcons.link,
              tooltip: 'Link to thread',
              disabledReason: _busy
                  ? 'Saving the link…'
                  : 'Reading the linked threads…',
              onPressed: _busy || !done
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
}) extends StatefulWidget {
  @override
  State<_ThreadChooser> createState() => _ThreadChooserState();
}

class _ThreadChooserState() extends State<_ThreadChooser> {
  final _query = TextEditingController();
  var _chosen = 0;

  @override
  void dispose() {
    _query.dispose();
    super.dispose();
  }

  static String _project(HostThread listed) =>
      listed.root
          .split(RegExp(r'[/\\]'))
          .where((p) => p.isNotEmpty)
          .lastOrNull ??
      listed.root;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final state = widget.state;
    final active = [
      for (final listed in state.recent.value)
        if (!listed.thread.archived) listed,
    ];
    final here = [
      for (final listed in active)
        if (identical(listed.host, widget.host)) listed,
    ];
    final query = _query.text.trim().toLowerCase();
    final shown = [
      for (final listed in here)
        if (query.isEmpty ||
            listed.thread.title.toLowerCase().contains(query) ||
            _project(listed).toLowerCase().contains(query))
          listed,
    ];
    final free = <HostThread>[];
    final linked = <int, List<Widget>>{};
    for (final listed in shown) {
      if (widget.linked.contains(listed.thread.id)) {
        (linked[free.length] ??= []).add(
          Opacity(
            opacity: 0.5,
            child: Container(
              height: WsMetrics.rowMenu,
              padding: const .symmetric(horizontal: menuInset),
              child: _ThreadRow(listed, 'Linked'),
            ),
          ),
        );
      } else {
        free.add(listed);
      }
    }
    final picker = Picker(
      field: _query,
      count: free.length,
      chosen: _chosen,
      onChoose: (index) => setState(() => _chosen = index),
      onTake: (index) => Navigator.of(context).pop(free[index]),
      before: {
        for (final MapEntry(:key, :value) in linked.entries)
          key: MenuWidget(Column(children: value)),
      },
    );
    final place = state.hostNameOf(widget.address);
    final empty = query.isNotEmpty
        ? 'No matching active threads on $place. Threads on other '
              'environments can\'t be linked here.'
        : active.length > here.length
        ? 'No active threads on $place. Threads on other environments '
              'can\'t be linked here.'
        : 'No active threads found.';
    return Focus(
      onKeyEvent: (_, event) => picker.key(event),
      child: ActionDialog(
        title: 'Link issue to a thread',
        actions: [
          GhostButton(
            label: 'Cancel',
            onPressed: () => Navigator.of(context).pop(),
          ),
        ],
        children: [
          Semantics(
            label: 'Choose a thread',
            child: TextField(
              key: const Key('issue thread search'),
              controller: _query,
              autofocus: true,
              onChanged: (_) => setState(() => _chosen = 0),
              decoration: const InputDecoration(
                hintText: 'Search threads or projects...',
              ),
            ),
          ),
          if (shown.isEmpty)
            Text(empty, style: TextStyle(color: ws.textMuted))
          else
            ConstrainedBox(
              constraints: const BoxConstraints(maxHeight: 320),
              child: picker.menu(
                (index, take) => .custom(
                  onTap: take,
                  child: _ThreadRow(free[index], _project(free[index])),
                ),
              ),
            ),
        ],
      ),
    );
  }
}

class const _ThreadRow(final HostThread listed, final String place)
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Row(
      spacing: WsMetrics.space2,
      children: [
        Expanded(
          child: Text(
            listed.thread.title.isEmpty
                ? 'Untitled thread'
                : listed.thread.title,
            maxLines: 1,
            overflow: .ellipsis,
            style: TextStyle(color: ws.text),
          ),
        ),
        Text(place, style: smallStyle(ws.textMuted)),
      ],
    );
  }
}
