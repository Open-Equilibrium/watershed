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

class IssueThreadLinks extends StatefulWidget {
  const IssueThreadLinks({
    super.key,
    required this.state,
    required this.git,
    required this.detail,
  });

  final SessionState state;
  final GitBackend git;
  final BridgeIssueDetail detail;

  @override
  State<IssueThreadLinks> createState() => _IssueThreadLinksState();
}

class _IssueThreadLinksState extends State<IssueThreadLinks> {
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

  Future<void> _change({
    required String? address,
    required String root,
    required String thread,
    required bool link,
  }) async {
    setState(() => _busy = true);
    try {
      final host =
          _state.hostOf(address) ??
          (throw StateError('Liquid is not connected to that agent host.'));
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
    } on Object catch (error) {
      _state.notify(
        NoticeLevel.error,
        '${link ? 'Could not link the issue' : 'Could not unlink the issue'}. '
        'The server refused it. $error',
      );
    }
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
        linked: {for (final thread in linked) thread.id},
      ),
    );
    if (picked == null) return;
    await _change(
      address: picked.address,
      root: picked.root,
      thread: picked.thread.id,
      link: true,
    );
  }

  void _open(String id) {
    final address = _state.composerAddress;
    final listed = _state.recent.value
        .where((l) => l.thread.id == id && l.address == address)
        .firstOrNull;
    unawaited(
      listed == null
          ? _state.thread.openRelated(id)
          : _state.openThread(id, address: address, root: listed.root),
    );
  }

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: _state.open,
    builder: (context, _, _) =>
        FutureBuilder(future: _threads, builder: _links),
  );

  Widget _links(
    BuildContext context,
    AsyncSnapshot<List<BridgeIssueThread>?> snapshot,
  ) {
    {
      final done = snapshot.connectionState == ConnectionState.done;
      final threads = snapshot.data;
      final current = _state.thread.session == null
          ? null
          : _state.open.value.thread;
      final root = _state.thread.root;
      final linked =
          current != null && (threads?.any((t) => t.id == current) ?? false);
      final label = threads == null
          ? 'Linked threads'
          : 'Linked from ${plural(threads.length, 'thread')}';
      return Row(
        mainAxisSize: MainAxisSize.min,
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
                      padding: EdgeInsets.all(WsMetrics.space3),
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
          if (current != null && root != null)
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
                  : () => unawaited(
                      _change(
                        address: _state.thread.address,
                        root: root,
                        thread: current,
                        link: !linked,
                      ),
                    ),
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

class _ThreadChooser extends StatefulWidget {
  const _ThreadChooser({required this.state, required this.linked});

  final SessionState state;
  final Set<String> linked;

  @override
  State<_ThreadChooser> createState() => _ThreadChooserState();
}

class _ThreadChooserState extends State<_ThreadChooser> {
  var _query = '';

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
    final address = state.composerAddress;
    final active = [
      for (final listed in state.recent.value)
        if (!listed.thread.archived) listed,
    ];
    final here = [
      for (final listed in active)
        if (listed.address == address) listed,
    ];
    final query = _query.trim().toLowerCase();
    final shown = [
      for (final listed in here)
        if (query.isEmpty ||
            listed.thread.title.toLowerCase().contains(query) ||
            _project(listed).toLowerCase().contains(query))
          listed,
    ];
    final place = state.hostNameOf(address);
    final empty = query.isNotEmpty
        ? 'No matching active threads on $place. Threads on other '
              'environments can\'t be linked here.'
        : active.length > here.length
        ? 'No active threads on $place. Threads on other environments '
              'can\'t be linked here.'
        : 'No active threads found.';
    return ActionDialog(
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
            autofocus: true,
            onChanged: (text) => setState(() => _query = text),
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
            child: ListView(
              shrinkWrap: true,
              children: [
                for (final listed in shown)
                  _ThreadRow(
                    listed: listed,
                    project: _project(listed),
                    linked: widget.linked.contains(listed.thread.id),
                  ),
              ],
            ),
          ),
      ],
    );
  }
}

class _ThreadRow extends StatelessWidget {
  const _ThreadRow({
    required this.listed,
    required this.project,
    required this.linked,
  });

  final HostThread listed;
  final String project;
  final bool linked;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final title = listed.thread.title.isEmpty
        ? 'Untitled thread'
        : listed.thread.title;
    return InkWell(
      onTap: linked ? null : () => Navigator.of(context).pop(listed),
      hoverColor: ws.hover,
      child: Opacity(
        opacity: linked ? 0.5 : 1,
        child: Padding(
          padding: const EdgeInsets.symmetric(
            horizontal: WsMetrics.space2,
            vertical: WsMetrics.space2,
          ),
          child: Row(
            spacing: WsMetrics.space2,
            children: [
              Expanded(
                child: Text(
                  title,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(color: ws.text),
                ),
              ),
              Text(
                linked ? 'Linked' : project,
                style: TextStyle(
                  fontSize: WsMetrics.fsSmall,
                  color: ws.textMuted,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
