import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/git.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'permissions_menu.dart' show StartChip;

const _width = 340.0;
const _height = 360.0;

class IssueMenu extends StatefulWidget {
  const IssueMenu({
    super.key,
    required this.state,
    required this.git,
    required this.root,
  });

  final SessionState state;
  final GitState git;
  final String root;

  @override
  State<IssueMenu> createState() => _IssueMenuState();
}

class _IssueMenuState extends State<IssueMenu> {
  final _menu = OverlayPortalController();
  final _search = TextEditingController();
  Timer? _typing;
  var _reads = 0;
  var _tracked = false;
  List<BridgeIssueSummary> _assigned = const [];
  List<BridgeIssueSummary>? _open;
  var _failed = false;

  @override
  void initState() {
    super.initState();
    unawaited(_check());
  }

  @override
  void dispose() {
    _typing?.cancel();
    _search.dispose();
    super.dispose();
  }

  BridgeIssueQuery _query(String involvement, String text) => BridgeIssueQuery(
    state: 'open',
    involvement: involvement,
    query: text.isEmpty ? null : text,
    labels: const [],
    hiddenProjects: const [],
    cursors: const [],
    project: widget.root,
  );

  Future<void> _check() async {
    final read = ++_reads;
    final BridgeIssueListing listed;
    try {
      listed = await widget.git.backend.issues(_query('assigned', ''));
    } on Object {
      return;
    }
    if (!mounted || read != _reads) return;
    setState(() {
      _tracked = listed.trackers.any((tracker) => tracker.configured);
      _assigned = listed.issues;
    });
  }

  Future<void> _read({required bool assigned}) async {
    final read = ++_reads;
    final text = _search.text.trim();
    final backend = widget.git.backend;
    final List<BridgeIssueListing> listed;
    try {
      listed = await Future.wait([
        if (assigned) backend.issues(_query('assigned', text)),
        backend.issues(_query('all', text)),
      ]);
    } on Object {
      if (!mounted || read != _reads) return;
      setState(() {
        _assigned = const [];
        _open = const [];
        _failed = true;
      });
      return;
    }
    if (!mounted || read != _reads) return;
    setState(() {
      if (assigned) _assigned = listed.first.issues;
      _open = listed.last.issues;
      _failed = false;
    });
  }

  void _show() {
    final searched = _search.text.isNotEmpty;
    _search.clear();
    setState(() {
      _open = null;
      _menu.show();
    });
    unawaited(_read(assigned: searched));
  }

  void _hide() {
    _typing?.cancel();
    if (mounted && _menu.isShowing) setState(_menu.hide);
  }

  void _typed(String _) {
    _typing?.cancel();
    _typing = Timer(const Duration(milliseconds: 300), () {
      if (mounted) unawaited(_read(assigned: true));
    });
  }

  void _pick(BridgeIssueSummary issue) {
    _hide();
    unawaited(widget.state.thread.pickIssue(issue));
  }

  @override
  Widget build(BuildContext context) {
    if (!_tracked) return const SizedBox.shrink();
    final thread = widget.state.thread;
    return ValueListenableBuilder(
      valueListenable: thread.issue,
      builder: (context, picked, _) => picked == null
          ? _picker()
          : Tooltip(
              message: 'Remove ${picked.detail.summary.displayKey}',
              child: InkWell(
                borderRadius: BorderRadius.circular(WsMetrics.radius),
                onTap: thread.dropIssue,
                child: StartChip(
                  icon: LucideIcons.circleDot,
                  label: picked.detail.summary.displayKey,
                  trailing: LucideIcons.x,
                ),
              ),
            ),
    );
  }

  Widget _picker() => AnchoredMenu(
    controller: _menu,
    width: _width,
    height: _height,
    onTapOutside: (_) => _hide(),
    menu: _panel,
    child: InkWell(
      key: const Key('from issue'),
      borderRadius: BorderRadius.circular(WsMetrics.radius),
      onTap: () => _menu.isShowing ? _hide() : _show(),
      child: const StartChip(
        icon: LucideIcons.circleDot,
        label: 'From issue',
        menu: true,
      ),
    ),
  );

  Widget _panel(BuildContext context) {
    final ws = context.ws;
    final known = {for (final issue in _assigned) issue.url};
    final open = [
      for (final issue in _open ?? const <BridgeIssueSummary>[])
        if (!known.contains(issue.url)) issue,
    ];
    final shown = [..._assigned, ...open];
    final faint = TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textFaint);
    return FloatingPanel(
      key: const Key('issue picker'),
      width: _width,
      constraints: const BoxConstraints(maxHeight: _height),
      padding: const EdgeInsets.all(WsMetrics.space2),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Flexible(
            child: SingleChildScrollView(
              child: ChoiceList(
                count: shown.length,
                headings: {
                  if (open.isNotEmpty) _assigned.length: 'Open',
                  if (_assigned.isNotEmpty) 0: 'Assigned to you',
                },
                header: Padding(
                  padding: const EdgeInsets.only(bottom: WsMetrics.space2),
                  child: TextField(
                    key: const Key('issue search'),
                    controller: _search,
                    autofocus: true,
                    onChanged: _typed,
                    style: const TextStyle(fontSize: WsMetrics.fsCompact),
                    decoration: InputDecoration(
                      isDense: true,
                      hintText: 'Search issues',
                      prefixIcon: Icon(
                        LucideIcons.search,
                        size: WsMetrics.iconSm,
                        color: ws.textFaint,
                      ),
                      prefixIconConstraints: const BoxConstraints(minWidth: 28),
                      border: OutlineInputBorder(
                        borderRadius: BorderRadius.circular(WsMetrics.radius),
                      ),
                    ),
                  ),
                ),
                onChoose: (index) => _pick(shown[index]),
                itemBuilder: (context, index, _) => Row(
                  spacing: WsMetrics.space2,
                  children: [
                    Icon(
                      LucideIcons.circleDot,
                      size: WsMetrics.iconSm,
                      color: ws.textMuted,
                    ),
                    Expanded(
                      child: Text(
                        '${shown[index].displayKey} ${shown[index].title}',
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                          fontSize: WsMetrics.fsUi,
                          color: ws.text,
                        ),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
          if (_open == null)
            const LoadingRow()
          else if (shown.isEmpty)
            Padding(
              padding: const EdgeInsets.all(WsMetrics.space2),
              child: Text(
                _failed
                    ? 'Couldn’t search the host'
                    : 'No matching issues or change requests',
                style: faint,
              ),
            ),
        ],
      ),
    );
  }
}

class StartIssueChip extends StatelessWidget {
  const StartIssueChip({super.key, required this.thread});

  final ThreadSession thread;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: thread.issue,
    builder: (context, picked, _) => picked == null
        ? const SizedBox.shrink()
        : Padding(
            padding: const EdgeInsets.only(bottom: WsMetrics.space2),
            child: ChipRow(
              items: [picked],
              label: (picked) =>
                  '${picked.detail.summary.displayKey} '
                  '${picked.detail.summary.title}',
              removeTooltip: 'Remove ${picked.detail.summary.displayKey}',
              maxWidth: double.infinity,
              onRemove: (_) => thread.dropIssue(),
            ),
          ),
  );
}
