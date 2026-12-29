import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../format.dart';
import '../rust/api/thread.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../session/turn_scope.dart';
import 'menu_trigger.dart';

class const TurnHeader({
  super.key,
  required final GlobalKey<MenuButtonState<DiffScope>> menuKey,
  required final List<BridgeTurn> turns,
  required final DiffScope scope,
  required final ({int added, int removed})? allLines,
  required final bool repository,
  required final ValueChanged<DiffScope> onSelect,
  required final VoidCallback? onRevert,
  final Widget? baseRef,
  final Widget? repositories,
  required final ValueGetter<BranchCommits?> commits,
  required final ValueGetter<String?> commitsProblem,
  required final String? commitUrl,
  required final ValueChanged<String> onOpenUrl,
  required final Listenable listenable,
  required final VoidCallback onMenu,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final label = switch (scope) {
      LatestTurn() => 'Latest turn',
      OneTurn(:final number) => 'Turn $number',
      AllTurns() => 'All turns',
      BranchChanges() => 'Changes',
      UncommittedChanges() => 'Uncommitted',
      OneCommit(:final subject) => subject,
    };
    return Wrap(
      spacing: WsMetrics.space3,
      runSpacing: WsMetrics.space2,
      crossAxisAlignment: .center,
      children: [
        _menu(context, label),
        if (scope case OneCommit(:final short)) _commit(context, short),
        ?repositories,
        ?baseRef,
        if (onRevert case final revert?)
          SecondaryButton(
            label: 'Revert files to before this turn…',
            icon: LucideIcons.undo2,
            onPressed: revert,
          ),
      ],
    );
  }

  Widget _commit(BuildContext context, String short) {
    final ws = context.ws;
    final text = Text(
      short,
      style: monoStyle(context).copyWith(
        fontSize: WsMetrics.fsSmall,
        color: ws.textMuted,
        decoration: commitUrl == null ? null : .underline,
      ),
    );
    if (commitUrl case final url?) {
      return ChromeButton(
        label: 'Open commit $short',
        tooltip: url,
        onPressed: () => onOpenUrl(url),
        builder: (context, _, focused) => FocusRing(
          shown: focused,
          shape: const RoundedRectangleBorder(),
          child: text,
        ),
      );
    }
    return text;
  }

  List<MenuEntry> _commitRows(TextStyle small, ValueChanged<DiffScope> choose) {
    MenuRow note(String text) => MenuRow(label: text, disabledReason: text);
    if (commitsProblem() case final problem?) return [note(problem)];
    final listed = commits();
    if (listed == null) return [note('Loading commits...')];
    if (listed.commits.isEmpty) return [note('No commits on this branch.')];
    final now = DateTime.now();
    return [
      for (final commit in listed.commits)
        MenuRow(
          label: commit.subject,
          trailing: Text(
            [
              if (commit.committedMs case final at?) formatAgo(at, now),
              OneCommit(commit.sha, '').short,
            ].join(' · '),
            style: small,
          ),
          checked: scope == OneCommit(commit.sha, ''),
          onTap: () => choose(OneCommit(commit.sha, commit.subject)),
        ),
      if (listed.truncated)
        note('Showing latest ${plural(listed.commits.length, 'commit')}'),
    ];
  }

  Widget _menu(BuildContext context, String label) {
    final ws = context.ws;
    final ended = finished(turns);
    final small = smallStyle(ws.textFaint);
    List<MenuEntry> entries(ValueChanged<DiffScope> choose) {
      MenuRow item(DiffScope value, String name, String detail) => MenuRow(
        label: name,
        trailing: detail.isEmpty ? null : Text(detail, style: small),
        checked: value == scope,
        onTap: () => choose(value),
      );
      return [
        if (ended.isNotEmpty) ...[
          item(const LatestTurn(), 'Latest turn', ''),
          for (final turn in ended.reversed)
            item(
              OneTurn(turn.number),
              turnName(turn),
              turn.endedMs == null ? '' : formatClockMs(turn.endedMs!),
            ),
          item(
            const AllTurns(),
            'All turns',
            allLines == null ? '' : '+${allLines!.added} −${allLines!.removed}',
          ),
        ],
        if (repository) ...[
          if (ended.isNotEmpty) const MenuDivider(),
          item(const BranchChanges(), 'Changes', ''),
          item(const UncommittedChanges(), 'Uncommitted', ''),
          MenuRow.submenu(
            label: 'Commits',
            submenu: _commitRows(small, choose),
          ),
        ],
      ];
    }

    return MenuButton<DiffScope>(
      key: menuKey,
      tooltip: 'Choose the turn',
      width: 320,
      listenable: listenable,
      onOpen: onMenu,
      onSelected: onSelect,
      entries: entries,
      child: MenuTrigger(label, weight: WsMetrics.fwSemibold),
    );
  }
}
