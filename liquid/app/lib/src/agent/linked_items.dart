import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../format.dart';
import '../menu.dart';
import '../rust/api/git.dart';
import '../rust/api/session.dart';
import '../rust/api/source.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/repository_peek.dart';
import '../workspace/repository_rows.dart';
import 'git_list.dart';
import 'link_pull_request.dart';
import 'linked_pull_request_order.dart';
import 'page_notice.dart';
import 'pull_request_summary_row.dart';
import '../workspace/section/section_links.dart' show linkModifierHeld;
import 'session_menus.dart';

const _sources = {
  'manual': 'Linked by you',
  'created': 'Created from this thread',
  'agent': 'Linked by the agent',
  'stack': 'Found in the stack',
};

final _sort = ValueNotifier(LinkedSort.updated);

typedef _Open = ({RepositoryRow row, Future<RepositoryCheckout?> checkout});

class LinkedItemsTab extends StatefulWidget {
  const LinkedItemsTab({super.key, required this.state});

  final SessionState state;

  @override
  State<LinkedItemsTab> createState() => _LinkedItemsTabState();
}

bool _canWatch(BridgeThreadSummary thread) =>
    !thread.archived &&
    !thread.placement.settled &&
    (!thread.signals.child || thread.signals.sideChatOf != null);

class _LinkedItemsTabState extends State<LinkedItemsTab> {
  final _focus = FocusNode(debugLabel: 'Linked items', skipTraversal: true);
  _Open? _open;
  int _opening = 0;

  SessionState get _state => widget.state;
  ThreadSession get _thread => _state.thread;

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  Future<RepositoryCheckout?> _checkoutOf(BridgePullRequestKey key) async {
    final at = key.repository.split('/');
    if (key.host != 'github.com' || at.length != 2) return null;
    return _state.repositoryPages.repository(
      BridgeSourceRepository(owner: at.first, name: at.last),
      _thread.address,
    );
  }

  Future<void> _openPullRequest(BridgeLinkedPullRequest link) async {
    final url = link.pullRequest.url;
    if (linkModifierHeld) return openLink(_state, url);
    final opening = ++_opening;
    _focus.requestFocus();
    final RepositoryCheckout? checkout;
    try {
      checkout = await _checkoutOf(link.key);
    } on Object catch (error) {
      _state.notify(
        NoticeLevel.error,
        'Could not read the projects of the agent host. $error',
      );
      return;
    }
    if (!mounted || opening != _opening) return;
    if (checkout == null) return openLink(_state, url);
    _show(PullRequestRow(link.pullRequest), checkout);
  }

  void _openIssue(BridgeLinkedIssue link) {
    final root = _thread.root;
    if (linkModifierHeld || root == null) {
      unawaited(openLink(_state, link.url));
      return;
    }
    _opening++;
    _focus.requestFocus();
    _show(
      IssueRow(
        BridgeIssueSummary(
          reference: link.reference,
          projectTitle: '',
          displayKey: link.displayKey,
          title: link.title,
          url: link.url,
          state: 'open',
          stateName: '',
          updated: '',
          labels: const [],
          assignees: const [],
          comments: 0,
        ),
      ),
      (
        git: _thread.git.value.backend,
        address: _thread.address,
        environment: _thread.environment,
        root: root,
      ),
    );
  }

  void _show(RepositoryRow row, RepositoryCheckout checkout) =>
      setState(() => _open = (row: row, checkout: Future.value(checkout)));

  Future<void> _unlink(HostThread listed, BridgeLinkedPullRequest link) async {
    final HostThread(:host, :root, :thread) = listed;
    await _state.act(() async {
      await host.unlinkPullRequest(root, thread.id, link.key);
      await _state.loadStart();
    }, 'unlink the pull request');
  }

  void _link(HostThread listed) => unawaited(
    showLinkPullRequestDialog(
      context,
      _state,
      listed,
      _thread.git.value.backend,
    ),
  );

  @override
  Widget build(BuildContext context) {
    if (_open case final open?) {
      return RepositoryPeek(
        key: ValueKey(open.row.url),
        focusNode: _focus,
        state: _state,
        row: open.row,
        checkout: open.checkout,
        closeLabel: 'Back to the linked items',
        onClose: () => setState(() => _open = null),
      );
    }
    return Focus(
      focusNode: _focus,
      child: ListenableBuilder(
        listenable: Listenable.merge([_state.recent, _sort]),
        builder: (context, _) => _list(context, _thread.listed),
      ),
    );
  }

  Widget _list(BuildContext context, HostThread? listed) {
    final issues = listed?.thread.issues ?? const <BridgeLinkedIssue>[];
    final links = listed?.thread.links ?? const <BridgeLinkedPullRequest>[];
    final add = SecondaryButton(
      icon: LucideIcons.plus,
      label: 'Link pull request',
      disabledReason: 'Send a message first, so that the thread exists.',
      onPressed: listed == null ? null : () => _link(listed),
    );
    if (issues.isEmpty && links.isEmpty) {
      return Column(
        mainAxisAlignment: MainAxisAlignment.center,
        children: [
          const TitledNotice(
            icon: LucideIcons.link,
            title: 'No linked pull requests',
            detail:
                'Pull requests the agent opens from this thread land here. '
                'Link one yourself from a URL or a number.',
          ),
          add,
        ],
      );
    }
    final chains = linkedChains(links);
    final lines = sortLinkedChains(chains, _sort.value);
    final repositories = {for (final link in links) repositoryKey(link.key)};
    final open = links.where((link) => link.pullRequest.state == 'open').length;
    final headings = [
      if (issues.isNotEmpty) const _Heading('Issues'),
      for (final issue in issues) _issueRow(issue),
      if (links.isNotEmpty)
        _Heading(
          issues.isNotEmpty
              ? 'Pull requests'
              : repositories.length == 1
              ? links.first.key.repository
              : 'Pull requests',
          trailing: chains.length > 1 ? const _SortMenu() : null,
        ),
    ];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Expanded(
          child: ListView.builder(
            itemCount: headings.length + lines.length,
            itemBuilder: (context, index) => index < headings.length
                ? headings[index]
                : _pullRequestRow(
                    listed!,
                    lines[index - headings.length],
                    several: repositories.length > 1,
                  ),
          ),
        ),
        _footer(context, links.length, open, add),
      ],
    );
  }

  Widget _footer(BuildContext context, int linked, int open, Widget add) {
    final ws = context.ws;
    return Container(
      padding: const EdgeInsets.symmetric(
        horizontal: WsMetrics.space4,
        vertical: WsMetrics.space1,
      ),
      decoration: BoxDecoration(
        border: Border(top: BorderSide(color: ws.border)),
      ),
      child: Row(
        children: [
          Expanded(
            child: Text(
              linked == 0 ? '' : '$linked linked · $open open',
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: smallStyle(ws.textMuted),
            ),
          ),
          add,
        ],
      ),
    );
  }

  Widget _issueRow(BridgeLinkedIssue issue) => GitSummaryRow(
    key: ValueKey(issue.reference),
    onTap: () => _openIssue(issue),
    icon: Icon(
      LucideIcons.circleDot,
      size: WsMetrics.iconMd,
      color: context.ws.textMuted,
    ),
    title: issue.title,
    metadata: [
      issue.displayKey,
      issue.reference.scope,
      ?_sources[issue.source],
    ],
    updated: '',
  );

  Widget _pullRequestRow(
    HostThread listed,
    LinkedLine line, {
    required bool several,
  }) {
    final link = line.link;
    final key = link.key;
    final source = _sources[link.source];
    return Padding(
      key: ValueKey((repositoryKey(key), key.number)),
      padding: EdgeInsets.only(left: line.depth.clamp(0, 3) * WsMetrics.space5),
      child: RowMenu(
        actions: [
          RowAction('Open', () => unawaited(_openPullRequest(link))),
          RowAction(
            'Open in browser',
            () => unawaited(openInBrowser(_state, link.pullRequest.url)),
          ),
          RowAction(
            'Copy link',
            () => unawaited(
              Clipboard.setData(ClipboardData(text: link.pullRequest.url)),
            ),
          ),
          null,
          if (link.pullRequest.state == 'open' &&
              (link.watching || _canWatch(listed.thread)))
            RowAction(
              link.watching ? 'Stop watching' : 'Watch for changes',
              () => unawaited(
                _state.watchPullRequest(listed, link, watching: !link.watching),
              ),
            ),
          RowAction(
            link.source == 'stack'
                ? 'Dismiss from thread'
                : 'Unlink from thread',
            () => unawaited(_unlink(listed, link)),
          ),
        ],
        builder: (context, menu, _) => Row(
          children: [
            Expanded(
              child: Tooltip(
                message: [
                  '${key.host}/${key.repository}',
                  ?source,
                  if (line.stack > 1)
                    '${plural(line.stack, 'pull request')} chained by '
                        'base branch',
                ].join('\n'),
                child: link.read
                    ? PullRequestSummaryRow(
                        summary: link.pullRequest,
                        lines: link.pullRequest.lines,
                        repository: several ? key.repository : null,
                        onTap: () => unawaited(_openPullRequest(link)),
                      )
                    : GitSummaryRow(
                        onTap: () => unawaited(_openPullRequest(link)),
                        icon: Icon(
                          LucideIcons.gitPullRequest,
                          size: WsMetrics.iconMd,
                          color: context.ws.textMuted,
                        ),
                        title: '${key.repository} #${key.number}',
                        metadata: const ['Waiting for its state'],
                        updated: '',
                      ),
              ),
            ),
            if (link.watching && link.pullRequest.state == 'open')
              Tooltip(
                message:
                    'Watching: the agent wakes when checks finish, someone '
                    'comments, or the branch conflicts',
                child: Icon(
                  LucideIcons.eye,
                  size: WsMetrics.iconSm,
                  color: context.ws.textMuted,
                  semanticLabel: 'Watching',
                ),
              ),
            menu,
          ],
        ),
      ),
    );
  }
}

class _Heading extends StatelessWidget {
  const _Heading(this.text, {this.trailing});

  final String text;
  final Widget? trailing;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(
      WsMetrics.space4,
      WsMetrics.space2,
      WsMetrics.space2,
      WsMetrics.space1,
    ),
    child: Row(
      children: [
        Expanded(
          child: Text(
            text,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: smallStyle(context.ws.textMuted, WsMetrics.fwMedium),
          ),
        ),
        ?trailing,
      ],
    ),
  );
}

class _SortMenu extends StatelessWidget {
  const _SortMenu();

  @override
  Widget build(BuildContext context) => MenuButton<LinkedSort>(
    icon: LucideIcons.arrowDownUp,
    tooltip: 'Sort pull requests',
    end: true,
    onSelected: (sort) => _sort.value = sort,
    entries: (choose) => [
      for (final sort in LinkedSort.values)
        MenuRow(
          label: sort.label,
          checked: sort == _sort.value,
          onTap: () => choose(sort),
        ),
    ],
  );
}
