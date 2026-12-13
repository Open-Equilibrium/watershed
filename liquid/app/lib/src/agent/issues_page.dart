import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../menu.dart';
import '../rust/api/git.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'issue_detail.dart';
import 'issue_views.dart';

const _states = [('open', 'Open'), ('closed', 'Closed'), ('all', 'All')];

const _involvements = [
  ('all', 'Everyone'),
  ('assigned', 'Assigned to me'),
  ('authored', 'Opened by me'),
  ('mentioned', 'Mentioning me'),
];

const _choiceScopes = 10;

const _sorts = [('updated', 'Recently updated'), ('created', 'Newest')];

class IssuesPage extends StatefulWidget {
  const IssuesPage({super.key, required this.state, required this.onClose});

  final SessionState state;
  final VoidCallback onClose;

  @override
  State<IssuesPage> createState() => _IssuesPageState();
}

class _IssuesPageState extends State<IssuesPage> {
  var _filters = const IssueFilters();
  Timer? _search;
  final _searchText = TextEditingController();
  late Future<BridgeIssueListing?> _listing = _read();
  BridgeIssueListing? _last;
  final _choices = ValueNotifier<BridgeIssueCandidates?>(null);
  BridgeIssueRef? _open;
  Future<BridgeIssueDetail?>? _detail;

  @override
  void initState() {
    super.initState();
    issueViews.addListener(_redraw);
  }

  @override
  void dispose() {
    issueViews.removeListener(_redraw);
    _choices.dispose();
    _search?.cancel();
    _searchText.dispose();
    super.dispose();
  }

  void _redraw() {
    if (mounted) setState(() {});
  }

  var _listReads = 0;

  Future<BridgeIssueListing?> _read() {
    final read = ++_listReads;
    return widget.state.git.value.backend
        .issues(_filters.bridgeQuery)
        .then<BridgeIssueListing?>(
          (listed) {
            if (read == _listReads) {
              _last = listed;
              _redraw();
            }
            return listed;
          },
          onError: (Object error) {
            widget.state.notify(
              NoticeLevel.error,
              'Could not list issues. $error',
            );
            return null;
          },
        );
  }

  Future<void> _readChoices() async {
    final scopes = _last?.scopes ?? const <BridgeIssueScope>[];
    if (scopes.isEmpty) return;
    final backend = widget.state.git.value.backend;
    Object? failed;
    final answers = await Future.wait([
      for (final scope in scopes.take(_choiceScopes))
        backend
            .issueCandidates(scope)
            .then<BridgeIssueCandidates?>(
              (choices) => choices,
              onError: (Object error) {
                failed = error;
                return null;
              },
            ),
    ]);
    final read = answers.whereType<BridgeIssueCandidates>().toList();
    if (read.isEmpty && failed != null) {
      widget.state.notify(
        NoticeLevel.error,
        'The labels could not be read. $failed',
      );
      return;
    }
    final labels = {
      for (final choices in read)
        for (final label in choices.labels) label.value: label,
    };
    final people = {
      for (final choices in read)
        for (final person in choices.assignees) person.value: person,
    };
    if (mounted) {
      _choices.value = BridgeIssueCandidates(
        labels: labels.values.toList(),
        assignees: people.values.toList(),
        truncated: read.any((choices) => choices.truncated),
      );
    }
  }

  var _stale = false;

  void _changed() {
    if (!mounted) return;
    if (_open == null) return _apply(_filters);
    _stale = true;
    unawaited(_refreshDetail());
  }

  void _apply(IssueFilters filters) {
    _stale = false;
    setState(() {
      _filters = filters;
      _listing = _read();
    });
  }

  void _openIssue(BridgeIssueRef reference) {
    _detailReads++;
    setState(() {
      _open = reference;
      _detail = _readDetail(reference);
    });
  }

  var _reads = 0;
  var _detailReads = 0;

  Future<BridgeIssueDetail?> _readDetail(BridgeIssueRef reference) => widget
      .state
      .git
      .value
      .backend
      .issue(reference)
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

  Future<void> _refreshDetail() async {
    final open = _open;
    if (open == null) return;
    final number = ++_detailReads;
    final read = _readDetail(open);
    if (await read == null || !mounted) return;
    if (_open != open || number != _detailReads) return;
    setState(() {
      _reads++;
      _detail = read;
    });
  }

  Future<void> _saveView() async {
    final name = await showDialog<String>(
      context: context,
      builder: (context) => const _NameDialog(),
    );
    if (name == null || name.trim().isEmpty) return;
    await issueViews.change([
      for (final view in issueViews.value)
        if (view.name != name.trim()) view,
      (name: name.trim(), filters: _filters),
    ]);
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
                    onPressed: () {
                      setState(() => _open = null);
                      if (_stale) _apply(_filters);
                    },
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
                  icon: LucideIcons.refreshCw,
                  tooltip: open == null ? 'Refresh issues' : 'Refresh issue',
                  onPressed: open == null
                      ? () => _apply(_filters)
                      : () => unawaited(_refreshDetail()),
                ),
                LiquidIconButton(
                  icon: LucideIcons.x,
                  tooltip: 'Close',
                  onPressed: widget.onClose,
                ),
              ],
            ),
          ),
          if (open == null) _controls(context),
          Expanded(child: open == null ? _list(context) : _detailView()),
        ],
      ),
    );
  }

  Widget _controls(BuildContext context) {
    final ws = context.ws;
    final projects = _last?.projects ?? const <BridgeIssueProject>[];
    final hidden = _filters.hidden;
    final count = _filters.count;
    final matching = [
      for (final view in issueViews.value)
        if (view.filters == _filters) view.name,
    ];
    return Padding(
      padding: const EdgeInsets.all(WsMetrics.space4),
      child: Wrap(
        spacing: WsMetrics.space2,
        runSpacing: WsMetrics.space2,
        crossAxisAlignment: WrapCrossAlignment.center,
        children: [
          SizedBox(
            width: 220,
            child: TextField(
              key: const Key('issues search'),
              controller: _searchText,
              onChanged: (text) {
                _search?.cancel();
                _search = Timer(const Duration(milliseconds: 300), () {
                  if (mounted) _apply(_filters.copyWith(query: text.trim()));
                });
              },
              style: TextStyle(fontSize: WsMetrics.fsProse, color: ws.text),
              decoration: InputDecoration.collapsed(
                hintText: 'Search issues',
                hintStyle: TextStyle(color: ws.textFaint),
              ),
            ),
          ),
          Builder(
            builder: (context) => MenuButton<IssueFilters>(
              key: const Key('issue filters'),
              listenable: _choices,
              onOpen: () => unawaited(_readChoices()),
              tooltip: 'Filters',
              trigger: (show) => SecondaryButton(
                label: count == 0 ? 'Filters' : 'Filters ($count)',
                icon: LucideIcons.listFilter,
                onPressed: show,
              ),
              width: 240,
              onSelected: _apply,
              entries: (choose) => [
                MenuRow.submenu(
                  label: 'State',
                  submenu: [
                    for (final (value, label) in _states)
                      MenuRow(
                        label: label,
                        checked: _filters.state == value,
                        onTap: () => choose(_filters.copyWith(state: value)),
                      ),
                  ],
                ),
                MenuRow.submenu(
                  label: 'Involvement',
                  submenu: [
                    for (final (value, label) in _involvements)
                      MenuRow(
                        label: label,
                        checked: _filters.involvement == value,
                        onTap: () =>
                            choose(_filters.copyWith(involvement: value)),
                      ),
                  ],
                ),
                MenuRow.submenu(
                  label: 'Labels',
                  submenu: [
                    for (final (label, shown) in {
                      for (final held in _filters.labels)
                        held: _filters.shownLabel(held),
                      for (final choice
                          in _choices.value?.labels ??
                              const <BridgeIssueChoice>[])
                        choice.value: choice.shown,
                    }.entries.map((entry) => (entry.key, entry.value)))
                      MenuRow(
                        label: shown,
                        checked: _filters.labels.contains(label),
                        onTap: () => choose(
                          _filters.copyWith(
                            labels: _filters.labels.contains(label)
                                ? [
                                    for (final held in _filters.labels)
                                      if (held != label) held,
                                  ]
                                : [..._filters.labels, label],
                            shown: {label: shown},
                          ),
                        ),
                      ),
                  ],
                ),
                MenuRow.submenu(
                  label: 'Assignee',
                  submenu: [
                    MenuRow(
                      label: 'Anyone',
                      checked: _filters.assignee == null,
                      onTap: () =>
                          choose(_filters.copyWith(assignee: () => null)),
                    ),
                    for (final person
                        in _choices.value?.assignees ??
                            const <BridgeIssueChoice>[])
                      MenuRow(
                        label: person.shown,
                        checked: _filters.assignee == person.value,
                        onTap: () => choose(
                          _filters.copyWith(assignee: () => person.value),
                        ),
                      ),
                  ],
                ),
              ],
            ),
          ),
          MenuButton<String>(
            key: const Key('issue sort'),
            tooltip: 'Sort',
            trigger: (show) => SecondaryButton(
              label: _sorts.firstWhere((s) => s.$1 == _filters.sort).$2,
              onPressed: show,
            ),
            onSelected: (sort) => _apply(_filters.copyWith(sort: sort)),
            entries: (choose) => [
              for (final (value, label) in _sorts)
                MenuRow(
                  label: label,
                  checked: _filters.sort == value,
                  onTap: () => choose(value),
                ),
            ],
          ),
          MenuButton<List<String>>(
            key: const Key('issue projects'),
            tooltip: 'Projects',
            trigger: (show) => SecondaryButton(
              label: hidden.isEmpty
                  ? 'All projects'
                  : '${hidden.length} hidden',
              onPressed: show,
            ),
            onSelected: (next) => _apply(_filters.copyWith(hidden: next)),
            entries: (choose) => [
              MenuRow(label: 'Show all', onTap: () => choose(const [])),
              const MenuDivider(),
              for (final project in projects)
                MenuRow(
                  label: project.title,
                  checked: !hidden.contains(project.id),
                  onTap: () => choose(
                    hidden.contains(project.id)
                        ? [
                            for (final id in hidden)
                              if (id != project.id) id,
                          ]
                        : [...hidden, project.id],
                  ),
                ),
            ],
          ),
          MenuButton<VoidCallback>(
            key: const Key('issue views'),
            tooltip: 'Saved issue views',
            trigger: (show) => SecondaryButton(
              label: matching.isEmpty ? 'Views' : matching.first,
              onPressed: show,
            ),
            onSelected: (run) => run(),
            entries: (choose) => [
              for (final view in issueViews.value)
                MenuRow(
                  label: view.name,
                  checked: view.filters == _filters,
                  onTap: () => choose(() {
                    writeSearch(view.filters.query);
                    _apply(view.filters);
                  }),
                ),
              if (issueViews.value.isNotEmpty) const MenuDivider(),
              MenuRow(
                label: 'Save current view…',
                onTap: () => choose(() => unawaited(_saveView())),
              ),
              if (matching.isNotEmpty)
                MenuRow(
                  label: 'Delete view',
                  danger: true,
                  onTap: () => choose(
                    () => unawaited(
                      issueViews.change([
                        for (final view in issueViews.value)
                          if (view.name != matching.first) view,
                      ]),
                    ),
                  ),
                ),
            ],
          ),
        ],
      ),
    );
  }

  void writeSearch(String query) {
    _search?.cancel();
    _searchText.text = query;
  }

  Widget _list(BuildContext context) => FutureBuilder<BridgeIssueListing?>(
    future: _listing,
    builder: (context, snapshot) {
      if (snapshot.connectionState != ConnectionState.done) {
        return const _Notice('Loading…');
      }
      final listed = snapshot.data;
      if (listed == null) return const _Notice('Could not list issues.');
      final allHidden =
          listed.projects.isNotEmpty &&
          listed.projects.every((p) => _filters.hidden.contains(p.id));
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
          if (allHidden) ...[
            const _Notice('Every project is hidden'),
            Center(
              child: SecondaryButton(
                label: 'Show all projects',
                onPressed: () => _apply(_filters.copyWith(hidden: const [])),
              ),
            ),
          ] else if (listed.issues.isEmpty)
            _Notice(
              _filters.query.isEmpty
                  ? 'No issues under these filters.'
                  : 'Nothing matches that.',
            )
          else
            for (final issue in listed.issues)
              _IssueRow(issue: issue, onTap: () => _openIssue(issue.reference)),
        ],
      );
    },
  );

  Widget _detailView() => FutureBuilder<BridgeIssueDetail?>(
    future: _detail,
    builder: (context, snapshot) {
      if (snapshot.data case final detail?) {
        return IssueDetailView(
          key: ValueKey(detail.summary.reference),
          state: widget.state,
          detail: detail,
          reads: _reads,
          onChanged: _changed,
        );
      }
      if (snapshot.connectionState != ConnectionState.done) {
        return const _Notice('Loading…');
      }
      return const _Notice('Could not read this issue.');
    },
  );
}

class _NameDialog extends StatefulWidget {
  const _NameDialog();

  @override
  State<_NameDialog> createState() => _NameDialogState();
}

class _NameDialogState extends State<_NameDialog> {
  final _name = TextEditingController();

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ActionDialog(
    title: 'Save issue view',
    actions: [
      PrimaryButton(
        label: 'Save',
        onPressed: () => Navigator.of(context).pop(_name.text),
      ),
    ],
    children: [
      Text(
        'Save your search, filters, and sort order on this device.',
        style: TextStyle(color: context.ws.textMuted),
      ),
      TextField(
        key: const Key('issue view name'),
        controller: _name,
        autofocus: true,
        decoration: const InputDecoration(labelText: 'View name'),
      ),
    ],
  );
}

String _meta(BridgeIssueSummary issue) {
  final updated = DateTime.tryParse(issue.updated);
  return [
    issue.displayKey,
    issue.projectTitle,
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
