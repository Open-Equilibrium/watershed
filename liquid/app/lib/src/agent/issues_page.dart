import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/git.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class IssuesPage extends StatefulWidget {
  const IssuesPage({super.key, required this.state, required this.onClose});

  final SessionState state;
  final VoidCallback onClose;

  @override
  State<IssuesPage> createState() => _IssuesPageState();
}

class _IssuesPageState extends State<IssuesPage> {
  String _state = 'open';
  String _involvement = 'all';
  String _query = '';
  Timer? _search;
  late Future<BridgeIssueListing?> _listing = _read();
  BridgeIssueRef? _open;
  Future<BridgeIssueDetail?>? _detail;

  @override
  void dispose() {
    _search?.cancel();
    super.dispose();
  }

  Future<BridgeIssueListing?> _read() => widget.state.git.value.backend
      .issues(
        BridgeIssueQuery(
          state: _state,
          involvement: _involvement,
          query: _query.isEmpty ? null : _query,
        ),
      )
      .then<BridgeIssueListing?>(
        (listed) => listed,
        onError: (Object error) {
          widget.state.notify(
            NoticeLevel.error,
            'Could not list issues. $error',
          );
          return null;
        },
      );

  void _reload() {
    setState(() {
      _listing = _read();
    });
  }

  void _openIssue(BridgeIssueSummary summary) {
    setState(() {
      _open = summary.reference;
      _detail = widget.state.git.value.backend
          .issue(summary.reference)
          .then<BridgeIssueDetail?>(
            (detail) => detail,
            onError: (Object error) {
              widget.state.notify(
                NoticeLevel.error,
                'Could not read this issue. $error',
              );
              return null;
            },
          );
    });
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final open = _open;
    return ColoredBox(
      color: ws.canvas,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Container(
            height: 38,
            padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space4),
            decoration: BoxDecoration(
              border: Border(bottom: BorderSide(color: ws.border)),
            ),
            child: Row(
              spacing: WsMetrics.space2,
              children: [
                if (open != null)
                  LiquidIconButton(
                    icon: LucideIcons.arrowLeft,
                    tooltip: 'Back to the list',
                    onPressed: () => setState(() => _open = null),
                  ),
                Text(
                  'Issues',
                  style: TextStyle(
                    fontWeight: WsMetrics.fwMedium,
                    color: ws.text,
                  ),
                ),
                const Spacer(),
                LiquidIconButton(
                  icon: LucideIcons.x,
                  tooltip: 'Close',
                  onPressed: widget.onClose,
                ),
              ],
            ),
          ),
          if (open == null)
            Padding(
              padding: const EdgeInsets.all(WsMetrics.space4),
              child: Wrap(
                spacing: WsMetrics.space2,
                runSpacing: WsMetrics.space2,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  Segments<String>(
                    options: const [
                      ('open', 'Open'),
                      ('closed', 'Closed'),
                      ('all', 'All'),
                    ],
                    selected: _state,
                    onSelect: (value) {
                      _state = value;
                      _reload();
                    },
                  ),
                  Segments<String>(
                    options: const [
                      ('all', 'All'),
                      ('assigned', 'Assigned'),
                      ('authored', 'Authored'),
                      ('mentioned', 'Mentioned'),
                    ],
                    selected: _involvement,
                    onSelect: (value) {
                      _involvement = value;
                      _reload();
                    },
                  ),
                  SizedBox(
                    width: 220,
                    child: TextField(
                      key: const Key('issues search'),
                      onChanged: (text) {
                        _search?.cancel();
                        _search = Timer(const Duration(milliseconds: 300), () {
                          if (!mounted) return;
                          _query = text.trim();
                          _reload();
                        });
                      },
                      style: TextStyle(
                        fontSize: WsMetrics.fsProse,
                        color: ws.text,
                      ),
                      decoration: InputDecoration.collapsed(
                        hintText: 'Search issues…',
                        hintStyle: TextStyle(color: ws.textFaint),
                      ),
                    ),
                  ),
                ],
              ),
            ),
          Expanded(child: open == null ? _list(context) : _detailView(context)),
        ],
      ),
    );
  }

  Widget _list(BuildContext context) => FutureBuilder<BridgeIssueListing?>(
    future: _listing,
    builder: (context, snapshot) {
      if (snapshot.connectionState != ConnectionState.done) {
        return const _Notice('Loading…');
      }
      final listed = snapshot.data;
      if (listed == null) return const _Notice('Could not list issues.');
      final unfiltered =
          _query.isEmpty && _state == 'open' && _involvement == 'all';
      return ListView(
        children: [
          for (final problem in listed.problems)
            Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: WsMetrics.space4,
                vertical: WsMetrics.space2,
              ),
              child: Text(
                problem,
                style: TextStyle(
                  fontSize: WsMetrics.fsSmall,
                  color: context.ws.textMuted,
                ),
              ),
            ),
          if (listed.issues.isEmpty)
            _Notice(unfiltered ? 'No issues yet.' : 'No results')
          else
            for (final issue in listed.issues)
              _IssueRow(issue: issue, onTap: () => _openIssue(issue)),
        ],
      );
    },
  );

  Widget _detailView(BuildContext context) => FutureBuilder<BridgeIssueDetail?>(
    future: _detail,
    builder: (context, snapshot) {
      if (snapshot.connectionState != ConnectionState.done) {
        return const _Notice('Loading…');
      }
      final detail = snapshot.data;
      if (detail == null) return const _Notice('Could not read this issue.');
      final ws = context.ws;
      final summary = detail.summary;
      return ListView(
        padding: const EdgeInsets.all(WsMetrics.space4),
        children: [
          Text(
            summary.title,
            style: TextStyle(
              fontSize: WsMetrics.fsCompact,
              fontWeight: WsMetrics.fwMedium,
              color: ws.text,
            ),
          ),
          const SizedBox(height: WsMetrics.space1),
          Text(
            _meta(summary),
            style: TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textMuted),
          ),
          const SizedBox(height: WsMetrics.space4),
          SelectableText(
            detail.body.isEmpty ? '_No description provided._' : detail.body,
            style: TextStyle(fontSize: WsMetrics.fsProse, color: ws.text),
          ),
        ],
      );
    },
  );
}

String _meta(BridgeIssueSummary issue) {
  final updated = DateTime.tryParse(issue.updated);
  return [
    issue.displayKey,
    issue.stateName,
    ?issue.author,
    if (issue.labels.isNotEmpty) issue.labels.join(', '),
    if (issue.assignees.isNotEmpty) 'assigned to ${issue.assignees.join(', ')}',
    plural(issue.comments, 'comment'),
    if (updated != null)
      formatAgo(updated.millisecondsSinceEpoch, DateTime.now()),
  ].join(' · ');
}

class _IssueRow extends StatelessWidget {
  const _IssueRow({required this.issue, required this.onTap});

  final BridgeIssueSummary issue;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return InkWell(
      onTap: onTap,
      hoverColor: ws.hover,
      child: Padding(
        padding: const EdgeInsets.symmetric(
          horizontal: WsMetrics.space4,
          vertical: WsMetrics.space2,
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              issue.title,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: WsMetrics.fsCompact,
                fontWeight: WsMetrics.fwMedium,
                color: ws.text,
              ),
            ),
            Text(
              _meta(issue),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: WsMetrics.fsSmall,
                color: ws.textMuted,
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _Notice extends StatelessWidget {
  const _Notice(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Center(
    child: Padding(
      padding: const EdgeInsets.all(WsMetrics.space4),
      child: Text(text, style: TextStyle(color: context.ws.textMuted)),
    ),
  );
}
