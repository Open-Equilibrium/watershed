import 'package:flutter/material.dart';

import '../confirm.dart';
import '../controls.dart';
import '../diff/file_comparison.dart';
import '../format.dart';
import '../rust/api/capabilities.dart';
import '../rust/api/config_proposals.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agent_ask.dart';

class const ConfigAsk(
  final SessionState session,
  final HostBackend host,
  final String name,
  final BridgeConfigProposal proposal, {
  super.key,
  required final VoidCallback refresh,
}) extends StatefulWidget {
  @override
  State<ConfigAsk> createState() => _ConfigAskState();
}

class _ConfigAskState() extends State<ConfigAsk> {
  String? done;

  @override
  Widget build(BuildContext context) {
    final ConfigAsk(:session, :host, :name, :proposal, :refresh) = widget;
    final skills = proposal.skills;
    final one = skills.length == 1 ? skills.single : null;
    final action = one == null ? 'Change' : _action(one);
    final what = one == null ? '${skills.length} Skills' : '“${one.name}”';
    final singleScript =
        one?.after?.length == 2 &&
        one!.after!.keys.any((path) => path.startsWith('scripts/'));
    final script = singleScript ? 'the script' : 'scripts';
    final confirm = skills.any(
      (s) =>
          s.before != null ||
          (s.after?.length ?? 0) > 1 ||
          (s.after?['SKILL.md']?.startsWith('#!') ?? false),
    );
    Future<String?> decide(bool allow) async {
      if (allow &&
          confirm &&
          !await confirmAction(
            context,
            title: '$action $what on $name?',
            action: 'Allow',
            cancelFirst: true,
            text:
                'This changes ${one == null ? 'these Skills' : 'the Skill'} in every set that includes ${one == null ? 'them' : 'it'}. An agent can run $script with your access to files and the network.',
          )) {
        return null;
      }
      if (!mounted) return null;
      try {
        await host.decideConfiguration(proposal, allow);
      } on Object {
        if (mounted) refresh();
        rethrow;
      }
      if (mounted) {
        setState(
          () => done = allow
              ? 'Allowed · Revision ${proposal.revision + 1} on $name'
              : 'Declined · Nothing changed on $name.',
        );
      }
      return null;
    }

    return AgentAskCard(
      AskHead(
        state: session,
        id: 'configuration ${proposal.number}',
        icon: LucideIcons.filePen,
        title: 'Proposed change',
        asker: '$name · Configuration proposal ${proposal.number}',
      ),
      AgentAsk(
        host: name,
        readFirst: true,
        lasting: true,
        box: [
          for (final skill in skills)
            _SkillReview(host, skill, proposal.revision),
        ],
        then:
            'Allow ${action.toLowerCase()}s ${one == null ? 'these Skills' : 'this Skill'} on $name for Claude Code and Codex. It won’t run $script. An agent can run ${singleScript ? 'it' : 'them'} later with your access.',
        note: done != null
            ? (.quiet, done!)
            : proposal.otherChanges
            ? (
                .warning,
                'Also contains other changes. Review the entire proposal with meta config pending.',
              )
            : null,
        refusal: done == null
            ? AskAnswer('Decline', (_) => decide(false))
            : null,
        main: done == null && !proposal.otherChanges
            ? AskAnswer(confirm ? 'Allow…' : 'Allow', (_) => decide(true))
            : null,
      ),
    );
  }
}

String _action(BridgeProposedSkill skill) => skill.after == null
    ? 'Remove'
    : skill.before == null
    ? 'Add'
    : 'Replace';

class const _SkillReview(
  final HostBackend host,
  final BridgeProposedSkill skill,
  final int revision,
) extends StatefulWidget {
  @override
  State<_SkillReview> createState() => _SkillReviewState();
}

class _SkillReviewState() extends State<_SkillReview> {
  late final skill = widget.skill;
  late final before = skill.before ?? const <String, String>{};
  late final after = skill.after ?? const <String, String>{};
  late final paths = {...before.keys, ...after.keys}.toList()..sort();
  late final changed = paths.where((p) => before[p] != after[p]).toList();
  late bool full = before.isEmpty;
  final toggled = <String>{};
  final checks = <String, Future<BridgeCheck>>{};

  String _status(String path) => !after.containsKey(path)
      ? 'Removed'
      : !before.containsKey(path)
      ? 'Added'
      : before[path] == after[path]
      ? 'Unchanged'
      : 'Changed';

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Column(
      crossAxisAlignment: .stretch,
      spacing: WsMetrics.space3,
      children: [
        Text(
          '${_action(skill)} the Skill “${skill.name}”',
          style: uiStyle(ws.text, WsMetrics.fwSemibold),
        ),
        if (skill.repository == null)
          Text('Source not supplied', style: compactStyle(ws.textMuted))
        else ...[
          Text(
            'The agent supplied these details. Meta-Harness hasn’t verified them.',
            style: compactStyle(ws.textMuted),
          ),
          SelectionArea(
            child: LayoutBuilder(
              builder: (context, room) => Column(
                crossAxisAlignment: .stretch,
                children: [
                  for (final (label, value) in [
                    ('Repository', skill.repository!),
                    ('Commit', skill.commit!),
                    if (skill.license case final license?) ('License', license),
                  ])
                    Flex(
                      direction: room.maxWidth < 400 ? .vertical : .horizontal,
                      crossAxisAlignment: .start,
                      children: [
                        SizedBox(
                          width: 80,
                          child: Text(label, style: compactStyle(ws.textMuted)),
                        ),
                        if (room.maxWidth < 400)
                          Text(value)
                        else
                          Expanded(child: Text(value)),
                      ],
                    ),
                  if (skill.license == null) const Text('License unknown'),
                ],
              ),
            ),
          ),
        ],
        Wrap(
          alignment: .spaceBetween,
          crossAxisAlignment: .center,
          spacing: WsMetrics.space3,
          children: [
            Segments<bool>(
              recessed: true,
              options: const [(false, 'Changes'), (true, 'Full text')],
              selected: full,
              onSelect: (value) => setState(() {
                full = value;
                toggled.clear();
              }),
            ),
            Text(
              full
                  ? counted(after.length, 'proposed file')
                  : 'Revision ${widget.revision} → proposed · ${changed.length} of ${paths.length} files changed',
              style: compactStyle(ws.textMuted),
            ),
          ],
        ),
        for (final path in paths)
          if (_warning(path, after[path] ?? '') case final warning?)
            Text(warning, style: compactStyle(ws.warning)),
        for (final path in paths) _file(context, path),
      ],
    );
  }

  String? _warning(String path, String text) {
    final markers = invisibleMarker
        .allMatches(text)
        .where((m) => m[0] != '<U+003C>');
    if (markers.isEmpty) return null;
    final first = markers.first;
    final line = '\n'.allMatches(text.substring(0, first.start)).length + 1;
    final total = markers.length;
    final count = total == 1
        ? 'One invisible character'
        : counted(total, 'invisible character');
    final meaning = first[0] == '<U+200B>' ? ' means zero-width space' : '';
    return '$count in $path, ${total == 1 ? '' : 'first on '}line $line. ${first[0]}$meaning.';
  }

  Widget _file(BuildContext context, String path) {
    final ws = context.ws;
    final status = _status(path);
    final initial = (full ? paths : changed).take(2);
    final open = initial.contains(path) != toggled.contains(path);
    final text = after[path] ?? before[path]!;
    final count =
        '\n'.allMatches(text).length +
        (text.isEmpty || text.endsWith('\n') ? 0 : 1);
    final summary = [
      if (!full || status == 'Removed') status,
      counted(count, 'line'),
    ].join(' · ');
    return Container(
      decoration: roundedBox(ws.recess, border: ws.border),
      clipBehavior: .antiAlias,
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          InkButton(
            label: '$path, $summary',
            expanded: open,
            onTap: () => setState(() {
              if (!toggled.remove(path)) toggled.add(path);
            }),
            child: Padding(
              padding: const .symmetric(
                horizontal: WsMetrics.space3,
                vertical: WsMetrics.space1,
              ),
              child: Row(
                spacing: WsMetrics.space3,
                children: [
                  Icon(
                    open ? LucideIcons.chevronDown : LucideIcons.chevronRight,
                    size: WsMetrics.iconSm,
                  ),
                  Expanded(
                    child: Wrap(
                      alignment: .spaceBetween,
                      spacing: WsMetrics.space3,
                      children: [
                        Text(path),
                        Text(summary, style: smallStyle(ws.textMuted)),
                      ],
                    ),
                  ),
                ],
              ),
            ),
          ),
          if (open) ...[
            Divider(height: 1, color: ws.border),
            FileComparison(
              name: path,
              before: before[path] ?? '',
              after: full ? text : after[path] ?? '',
              left: 'Current',
              right: 'Proposed',
              fullText: full,
            ),
            if (after.containsKey(path) && !path.endsWith('.md'))
              _syntax(path, text),
          ],
        ],
      ),
    );
  }

  Widget _syntax(String path, String text) {
    final check = checks[path];
    if (check == null) {
      return Align(
        alignment: .centerLeft,
        child: GhostButton(
          label: 'Not checked · Check syntax',
          onPressed: () => setState(
            () => checks[path] = widget.host.checkProposedFile(path, text),
          ),
        ),
      );
    }
    return FutureBuilder(
      future: check,
      builder: (context, result) {
        final report = result.data;
        final label = result.connectionState != ConnectionState.done
            ? 'Checking syntax…'
            : report == null || !report.checked
            ? 'Not checked'
            : report.diagnostics.isEmpty
            ? 'Syntax checked'
            : 'Syntax error on line ${report.diagnostics.first.line}';
        return Text(label, style: smallStyle(context.ws.textMuted));
      },
    );
  }
}
