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
import 'issue_links.dart';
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

const _providers = {
  'github': 'GitHub',
  'gitlab': 'GitLab',
  'linear': 'Linear',
  'jira': 'Jira',
};

String _provider(String tracker) => _providers[tracker] ?? tracker;

class IssuesPage extends StatefulWidget {
  const IssuesPage({super.key, required this.state, required this.onClose});

  final SessionState state;
  final VoidCallback onClose;

  @override
  State<IssuesPage> createState() => _IssuesPageState();
}

class _IssuesPageState extends State<IssuesPage> {
  var _filters = issueViews.remembered;
  late String? _active = issueViews.value
      .where((view) => view.filters == _filters)
      .firstOrNull
      ?.name;
  Timer? _search;
  late final _searchText = TextEditingController(text: _filters.query);
  late Future<BridgeIssueListing?> _listing = _read();
  BridgeIssueListing? _last;
  var _issues = const <BridgeIssueSummary>[];
  var _cursors = const <String, String>{};
  final _depth = <String, int>{};
  final _moreFailed = <String, String>{};
  final _moreProblems = <String>[];
  String? _loadingMore;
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

  BridgeIssueQuery _query(Map<String, String> cursors) {
    final query = _filters.bridgeQuery;
    return BridgeIssueQuery(
      state: query.state,
      involvement: query.involvement,
      query: query.query,
      labels: query.labels,
      assignee: query.assignee,
      sort: query.sort,
      hiddenProjects: query.hiddenProjects,
      host: query.host,
      cursors: [
        for (final MapEntry(:key, :value) in cursors.entries)
          BridgeIssueCursor(key: key, cursor: value),
      ],
    );
  }

  Future<BridgeIssueListing?> _read({bool deep = false}) {
    final read = ++_listReads;
    final depth = deep ? {..._depth} : const <String, int>{};
    _depth.clear();
    return widget.state.git.value.backend
        .issues(_query(const {}))
        .then<BridgeIssueListing?>(
          (listed) async {
            if (read != _listReads) return listed;
            _last = listed;
            _issues = listed.issues;
            _cursors = {
              for (final page in listed.nextCursors) page.key: page.cursor,
            };
            _moreFailed.clear();
            _moreProblems.clear();
            for (final MapEntry(key: host, value: pages) in depth.entries) {
              for (var page = 0; page < pages; page++) {
                if (!await _loadMore(host, read: read)) break;
              }
            }
            _redraw();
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

  Future<bool> _loadMore(String host, {int? read}) async {
    final asked = {
      for (final MapEntry(:key, :value) in _cursors.entries)
        if (key.startsWith('$host ')) key: value,
    };
    final reading = read ?? _listReads;
    if (asked.isEmpty || (read == null && _loadingMore != null)) return false;
    if (mounted) {
      setState(() {
        _loadingMore = host;
        _moreFailed.remove(host);
      });
    }
    try {
      final page = await widget.state.git.value.backend.issues(_query(asked));
      if (reading != _listReads) return false;
      final known = {for (final issue in _issues) issue.url};
      _issues = [
        ..._issues,
        for (final issue in page.issues)
          if (known.add(issue.url)) issue,
      ];
      _cursors = {
        for (final MapEntry(:key, :value) in _cursors.entries)
          if (!asked.containsKey(key)) key: value,
        for (final next in page.nextCursors) next.key: next.cursor,
      };
      _moreProblems.addAll(page.problems);
      _depth[host] = (_depth[host] ?? 0) + 1;
      return true;
    } on Object catch (error) {
      if (reading == _listReads) _moreFailed[host] = '$error';
      return false;
    } finally {
      if (reading == _listReads && mounted) {
        setState(() => _loadingMore = null);
      }
    }
  }

  var _stale = false;

  void _changed() {
    if (!mounted) return;
    if (_open == null) return _refresh();
    _stale = true;
    unawaited(_refreshDetail());
  }

  void _refresh() {
    _stale = false;
    setState(() {
      _listing = _read(deep: true);
    });
  }

  void _apply(IssueFilters filters) {
    _stale = false;
    unawaited(issueViews.remember(filters));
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

  IssueView? get _activeView =>
      issueViews.value.where((view) => view.name == _active).firstOrNull;

  Future<void> _saveView() async {
    final name = await showDialog<String>(
      context: context,
      builder: (context) => _NameDialog(
        title: 'Save issue view',
        initial: _filters.involvement == 'assigned'
            ? 'Issues Assigned to Me'
            : '',
      ),
    );
    if (name == null) return;
    setState(() => _active = name);
    await issueViews.change([
      ...issueViews.value,
      (name: name, filters: _filters),
    ]);
  }

  Future<void> _renameView(String old) async {
    final name = await showDialog<String>(
      context: context,
      builder: (context) =>
          _NameDialog(title: 'Rename issue view', initial: old, renaming: old),
    );
    if (name == null) return;
    if (issueViews.value.every((view) => view.name != old)) {
      widget.state.notify(
        NoticeLevel.warning,
        'This saved view was removed. Save it as a new view instead.',
      );
      return;
    }
    if (mounted) setState(() => _active = name);
    await issueViews.change([
      for (final view in issueViews.value)
        view.name == old ? (name: name, filters: view.filters) : view,
    ]);
  }

  Future<void> _updateView(String name) => issueViews.change([
    for (final view in issueViews.value)
      view.name == name ? (name: name, filters: _filters) : view,
  ]);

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
                      if (_stale) _refresh();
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
                if (open != null)
                  FutureBuilder<BridgeIssueDetail?>(
                    future: _detail,
                    builder: (context, snapshot) => switch (snapshot.data) {
                      final detail? => IssueThreadLinks(
                        key: ValueKey(detail.summary.reference),
                        state: widget.state,
                        detail: detail,
                      ),
                      null => const SizedBox.shrink(),
                    },
                  ),
                LiquidIconButton(
                  icon: LucideIcons.refreshCw,
                  tooltip: open == null ? 'Refresh issues' : 'Refresh issue',
                  onPressed: open == null
                      ? _refresh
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
    final active = _activeView;
    final modified = active != null && active.filters != _filters;
    final trackers = <String, BridgeIssueTracker>{};
    for (final tracker in _last?.trackers ?? const <BridgeIssueTracker>[]) {
      final held = trackers[tracker.host];
      if (held == null || (!held.configured && tracker.configured)) {
        trackers[tracker.host] = tracker;
      }
    }
    final host = _filters.host;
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
              label: active == null
                  ? 'Views'
                  : modified
                  ? '${active.name} *'
                  : active.name,
              semanticsLabel: modified ? '${active.name}, Modified view' : null,
              onPressed: show,
            ),
            onSelected: (run) => run(),
            entries: (choose) => [
              for (final view in issueViews.value)
                MenuRow(
                  label: view.name,
                  checked: view.name == active?.name && !modified,
                  onTap: () => choose(() {
                    writeSearch(view.filters.query);
                    _active = view.name;
                    _apply(view.filters);
                  }),
                ),
              if (issueViews.value.isNotEmpty) const MenuDivider(),
              MenuRow(
                label: 'Save current view…',
                onTap: () => choose(() => unawaited(_saveView())),
              ),
              if (active != null) ...[
                if (modified)
                  MenuRow(
                    label: 'Update saved view',
                    onTap: () =>
                        choose(() => unawaited(_updateView(active.name))),
                  ),
                MenuRow(
                  label: 'Rename view…',
                  onTap: () =>
                      choose(() => unawaited(_renameView(active.name))),
                ),
                MenuRow(
                  label: 'Delete view',
                  danger: true,
                  onTap: () => choose(() {
                    setState(() => _active = null);
                    unawaited(
                      issueViews.change([
                        for (final view in issueViews.value)
                          if (view.name != active.name) view,
                      ]),
                    );
                  }),
                ),
              ],
            ],
          ),
          if (trackers.isNotEmpty || host != null)
            MenuButton<String?>(
              key: const Key('issue trackers'),
              tooltip:
                  'Filter by tracker: ${host == null ? 'All' : _trackerLabel(trackers[host], host, trackers.length)}',
              trigger: (show) => SecondaryButton(
                label: host == null
                    ? 'All'
                    : _trackerLabel(trackers[host], host, trackers.length),
                onPressed: show,
              ),
              onSelected: (picked) =>
                  _apply(_filters.copyWith(host: () => picked)),
              entries: (choose) => [
                MenuRow(
                  label: 'All',
                  checked: host == null,
                  onTap: () => choose(null),
                ),
                if (host != null && !trackers.containsKey(host))
                  MenuRow(
                    label: host,
                    checked: true,
                    onTap: () => choose(host),
                  ),
                for (final tracker in trackers.values)
                  MenuRow(
                    label: _trackerLabel(
                      tracker,
                      tracker.host,
                      trackers.length,
                    ),
                    checked: host == tracker.host,
                    disabledReason: tracker.configured
                        ? null
                        : tracker.detail ?? 'Unavailable',
                    onTap: tracker.configured
                        ? () => choose(tracker.host)
                        : null,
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
      final trackers = <String, BridgeIssueTracker?>{
        for (final tracker in listed.trackers)
          if (_filters.host == null || tracker.host == _filters.host)
            tracker.host: tracker,
      };
      for (final issue in _issues) {
        trackers.putIfAbsent(issue.reference.host, () => null);
      }
      return ListView(
        children: [
          for (final problem in [...listed.problems, ..._moreProblems])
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
          ] else if (_issues.isEmpty)
            _Notice(
              _filters.query.isEmpty
                  ? 'No issues under these filters.'
                  : 'Nothing matches that.',
            )
          else
            for (final MapEntry(key: host, value: tracker) in trackers.entries)
              ..._section(context, host, tracker, sections: trackers.length),
        ],
      );
    },
  );

  List<Widget> _section(
    BuildContext context,
    String host,
    BridgeIssueTracker? tracker, {
    required int sections,
  }) {
    final ws = context.ws;
    final more = _cursors.keys.any((key) => key.startsWith('$host '));
    final failed = _moreFailed[host];
    final muted = TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textMuted);
    return [
      if (sections > 1)
        Padding(
          padding: const EdgeInsets.fromLTRB(
            WsMetrics.space4,
            WsMetrics.space3,
            WsMetrics.space4,
            WsMetrics.space1,
          ),
          child: Text(
            [
              if (tracker != null) _provider(tracker.tracker),
              host,
              if (tracker != null) plural(tracker.projects, 'project'),
            ].join(' · '),
            style: muted.copyWith(fontWeight: WsMetrics.fwMedium),
          ),
        ),
      for (final issue in _issues)
        if (issue.reference.host == host)
          _IssueRow(issue: issue, onTap: () => _openIssue(issue.reference)),
      if (more) ...[
        if (failed != null)
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space4),
            child: Text(
              failed.isEmpty ? 'The next page failed.' : failed,
              style: muted.copyWith(color: ws.danger),
            ),
          ),
        Align(
          alignment: Alignment.centerLeft,
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
            child: GhostButton(
              label: _loadingMore == host
                  ? 'Loading…'
                  : failed != null
                  ? 'Retry'
                  : 'Load more',
              onPressed: () => unawaited(_loadMore(host)),
            ),
          ),
        ),
      ],
    ];
  }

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

String _trackerLabel(BridgeIssueTracker? tracker, String host, int count) {
  if (tracker == null) return host;
  final provider = _provider(tracker.tracker);
  return count > 1 && provider == host ? host : '$provider ($host)';
}

class _NameDialog extends StatefulWidget {
  const _NameDialog({
    required this.title,
    required this.initial,
    this.renaming,
  });

  final String title;
  final String initial;
  final String? renaming;

  @override
  State<_NameDialog> createState() => _NameDialogState();
}

class _NameDialogState extends State<_NameDialog> {
  late final _name = TextEditingController(text: widget.initial);
  String? _problem;

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  void _save() {
    final problem = issueViewNameProblem(
      _name.text,
      issueViews.value,
      renaming: widget.renaming,
    );
    if (problem != null) return setState(() => _problem = problem);
    Navigator.of(context).pop(_name.text.trim());
  }

  @override
  Widget build(BuildContext context) => ActionDialog(
    title: widget.title,
    actions: [
      GhostButton(
        label: 'Cancel',
        onPressed: () => Navigator.of(context).pop(),
      ),
      PrimaryButton(label: 'Save', onPressed: _save),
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
        onSubmitted: (_) => _save(),
        decoration: InputDecoration(
          labelText: 'View name',
          hintText: 'Issues Assigned to Me',
          errorText: _problem,
        ),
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
