import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/git.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../search_menu.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'permissions_menu.dart' show StartChip;

class const IssueMenu({
  super.key,
  required final SessionState state,
  required final GitState git,
  required final String root,
}) extends StatefulWidget {
  @override
  State<IssueMenu> createState() => _IssueMenuState();
}

class _IssueMenuState() extends State<IssueMenu> {
  var _tracked = false;
  List<IssueSummary> _assigned = const [];

  @override
  void initState() {
    super.initState();
    unawaited(_check());
  }

  Future<BridgeIssueListing> _read(
    String involvement,
    String text, [
    List<BridgeIssueCursor> cursors = const [],
  ]) => widget.git.backend.issues(
    BridgeIssueQuery(
      state: 'open',
      involvement: involvement,
      query: text.isEmpty ? null : text,
      labels: const [],
      hiddenProjects: const [],
      cursors: cursors,
      project: widget.root,
    ),
  );

  Future<void> _check() async {
    final BridgeIssueListing listed;
    try {
      listed = await _read('assigned', '');
    } on Object {
      return;
    }
    if (!mounted) return;
    setState(() {
      _tracked = listed.trackers.any((tracker) => tracker.configured);
      _assigned = listed.issues;
    });
  }

  Found _find(String typed, ValueChanged<IssueSummary> pick) {
    final text = typed.trim();
    List<MenuEntry> group(String heading, List<IssueSummary> issues) => [
      if (issues.isNotEmpty) MenuHeading(heading),
      for (final issue in issues)
        MenuRow(
          leading: SmallIcon(LucideIcons.circleDot, context.ws.textMuted),
          label: '${issue.displayKey} ${issue.title}',
          onTap: () => pick(issue),
        ),
    ];
    Future<Found> read(
      List<IssueSummary>? mine,
      List<IssueSummary> before,
      List<BridgeIssueCursor> cursors,
    ) async {
      final (assigned, listed) = await (
        mine == null
            ? _read('assigned', text).then((read) => read.issues)
            : Future.value(mine),
        _read('all', text, cursors),
      ).wait;
      final known = {for (final issue in assigned) issue.url};
      final all = [
        ...before,
        for (final issue in listed.issues)
          if (!known.contains(issue.url)) issue,
      ];
      final next = listed.nextCursors;
      return Found([
        ...group('Assigned to you', assigned),
        ...group('Open', all),
      ], more: next.isEmpty ? null : () => read(assigned, all, next));
    }

    return text.isEmpty
        ? Found(
            group('Assigned to you', _assigned),
            then: () => read(_assigned, const [], const []),
          )
        : .later(() => read(null, const [], const []));
  }

  @override
  Widget build(BuildContext context) {
    if (!_tracked) return const SizedBox.shrink();
    final thread = widget.state.thread;
    return ValueListenableBuilder(
      valueListenable: thread.issue,
      builder: (context, picked, _) => picked == null
          ? _picker(thread)
          : Tooltip(
              message: 'Remove ${picked.detail.summary.displayKey}',
              child: InkButton(
                borderRadius: .circular(WsMetrics.radius),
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

  Widget _picker(ThreadSession thread) => MenuButton<void>(
    width: 340,
    trigger: (open) => InkButton(
      key: const Key('from issue'),
      borderRadius: .circular(WsMetrics.radius),
      onTap: open,
      child: const StartChip(
        icon: LucideIcons.circleDot,
        label: 'From issue',
        menu: true,
      ),
    ),
    panel: (
      height: 360,
      build: (hide) => SearchMenu(
        key: const Key('issue picker'),
        searchKey: const Key('issue search'),
        hint: 'Search issues',
        none: 'No matching issues or change requests',
        failed: (_) => 'Couldn’t search the host',
        wait: const Duration(milliseconds: 300),
        onClose: hide,
        find: (typed) => _find(typed, (issue) {
          hide();
          unawaited(thread.pickIssue(issue));
        }),
      ),
    ),
  );
}

class const StartIssueChip({super.key, required final ThreadSession thread})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: thread.issue,
    builder: (context, picked, _) => picked == null
        ? const SizedBox.shrink()
        : Padding(
            padding: const .only(bottom: WsMetrics.space2),
            child: ChipRow(
              items: [picked],
              label: (picked) =>
                  '${picked.detail.summary.displayKey} '
                  '${picked.detail.summary.title}',
              removeTooltip: 'Remove ${picked.detail.summary.displayKey}',
              maxWidth: .infinity,
              onRemove: (_) => thread.dropIssue(),
            ),
          ),
  );
}
