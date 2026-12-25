import 'dart:async';

import 'package:flutter/material.dart';

import '../agent_hosts/agent_hosts.dart';
import '../controls.dart';
import '../diff/diff_lines.dart';
import '../diff/diff_model.dart';
import '../format.dart';
import '../highlight.dart';
import '../rust/api/capabilities.dart';
import '../rust/api/diff_lines.dart';
import '../session/agents_state.dart' show HostAgent;
import '../text.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'area_header.dart';
import 'area_meta.dart';
import 'area_page.dart';
import 'area_state.dart';
import 'sync.dart';
import 'value_slots.dart';

class const HostLine({
  super.key,
  required final CapabilitiesSync sync,
  final VoidCallback? review,
  final VoidCallback? openAgentHosts,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: sync,
    builder: (context, _) {
      final ws = context.ws;
      final asked = [
        for (final question in sync.questions)
          if (!question.offline) question,
      ];
      return _Lines([
        for (final failure in sync.failures)
          AreaBar(
            key: ValueKey('failed on ${failure.address}'),
            leading: SmallIcon(LucideIcons.circleX, ws.danger),
            fill: ws.dangerSubtle,
            color: ws.danger,
            line: [
              (failure.name, true),
              (
                ' could not take the changes of ${formatClock(failure.at)}. '
                    'Nothing changed there.',
                false,
              ),
              if (failure.message.isNotEmpty) ('\n${failure.message}', false),
            ],
            action: Wrap(
              children: [
                SecondaryButton(
                  label: 'Retry',
                  color: ws.danger,
                  onPressed: () => unawaited(sync.retry(failure.address)),
                ),
                if (openAgentHosts case final open?)
                  SecondaryButton(
                    label: 'Agent hosts',
                    color: ws.danger,
                    onPressed: open,
                  ),
              ],
            ),
          ),
        if (review != null && asked.isNotEmpty)
          AreaBar(
            key: const Key('changed outside'),
            leading: SmallIcon(LucideIcons.arrowLeftRight, ws.warning),
            fill: ws.warningSubtle,
            color: ws.warning,
            line: [(changedOutside(asked), false)],
            action: SecondaryButton(
              label: 'Review',
              color: ws.warning,
              onPressed: review,
            ),
          ),
      ]);
    },
  );
}

class const _Lines(final List<Widget> lines) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => lines.isEmpty
      ? const SizedBox.shrink()
      : Semantics(
          liveRegion: true,
          child: Padding(
            padding: const .symmetric(horizontal: 40),
            child: Column(crossAxisAlignment: .stretch, children: lines),
          ),
        );
}

class const HostQuestionPage({
  super.key,
  required final CapabilitiesState caps,
  required final CapabilitiesSync sync,
  final VoidCallback? openAgentHosts,
  final List<HostAgent> agents = const [],
}) extends StatefulWidget {
  @override
  State<HostQuestionPage> createState() => _HostQuestionPageState();
}

class _HostQuestionPageState() extends State<HostQuestionPage> {
  String? _refusal;
  String? _busy;

  Future<void> _answer(
    HostQuestion question,
    Future<void> Function(HostQuestion question) answer,
  ) async {
    setState(() {
      _refusal = null;
      _busy = question.address ?? '';
    });
    String? refusal;
    try {
      await answer(question);
    } on Object catch (error) {
      refusal = messageOf(error);
    }
    if (!mounted) return;
    setState(() {
      _refusal = refusal;
      _busy = null;
    });
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.sync,
    builder: (context, _) {
      final ws = context.ws;
      final questions = widget.sync.questions;
      final title = questions.length == 1
          ? 'Changed on ${questions.single.name}'
          : 'Changed on ${questions.length} agent hosts';
      return AreaPage(
        header: AreaHeader(
          caps: widget.caps,
          crumbs: ['Capabilities', title],
          line: Column(
            children: [
              HostLine(
                sync: widget.sync,
                openAgentHosts: widget.openAgentHosts,
              ),
              _Lines([
                if (_refusal case final refusal?)
                  AreaBar(
                    key: const Key('answer refused'),
                    leading: SmallIcon(LucideIcons.arrowLeftRight, ws.warning),
                    fill: ws.warningSubtle,
                    color: ws.warning,
                    line: [(refusal, false)],
                  ),
              ]),
            ],
          ),
        ),
        title: title,
        children: [
          _text(
            questions.length == 1
                ? 'These were changed outside Liquid. Import them into the '
                      'Workspace, or replace them with the Workspace’s versions.'
                : 'These were changed outside Liquid. Decide for one host '
                      'after the other. After an import, the next host is '
                      'compared with the Workspace’s new version.',
            ws.text,
          ),
          for (final question in questions)
            _HostSection(
              key: ValueKey(question.address),
              question: question,
              also: (block) => [
                for (final other in questions)
                  if (other.address != question.address &&
                      other.found.any((report) => blockOf(report) == block))
                    other.name,
              ],
              edited: (block) => _edited(block, question),
              onImport: _busy == null
                  ? () => unawaited(_answer(question, widget.sync.import))
                  : null,
              onReplace: _busy == null
                  ? () => unawaited(_answer(question, widget.sync.replace))
                  : null,
            ),
        ],
      );
    },
  );

  String? _edited(CapabilityBlock block, HostQuestion question) {
    final id = widget.sync.itemOf(block);
    final edited = id == null ? null : widget.caps.find(id)?.edited;
    if (edited == null) return null;
    final who = editorName(widget.caps, edited.actor, widget.agents);
    final at = DateTime.fromMillisecondsSinceEpoch(edited.at);
    final away = switch (question.away) {
      (:final from, :final to) when at.isAfter(from) && at.isBefore(to) =>
        ', while ${question.name} was away',
      _ => '',
    };
    return ': $who edited it on ${formatDate(at)}$away. '
        'Import replaces that edit. It stays in History.';
  }
}

Widget _text(String text, Color color, {TextSpan? lead}) => Padding(
  padding: const .only(top: WsMetrics.space2),
  child: Text.rich(
    TextSpan(
      children: [
        ?lead,
        TextSpan(text: text),
      ],
    ),
    style: compactStyle(color),
  ),
);

String _get(List<String> names, bool one) =>
    '${listed(names)} ${names.length == 1 ? 'gets' : 'get'} '
    '${one ? 'it' : 'them'} too. ';

class const _HostSection({
  super.key,
  required final HostQuestion question,
  required final List<String> Function(CapabilityBlock block) also,
  required final String? Function(CapabilityBlock block) edited,
  required final VoidCallback? onImport,
  required final VoidCallback? onReplace,
}) extends StatelessWidget {
  Set<String> _keysIn(Object? server) => switch (server) {
    final String text => serverKeys(text),
    _ => const {},
  };

  List<String> _values(CapabilityBlock block) => [
    for (final held in question.values)
      if (block.kind == .mcpServer && held.server == block.name)
        ...{
          ...held.env,
          ...held.headers,
        }.difference(_keysIn(question.ours[block])),
  ];

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final HostQuestion(:name, :found, :others, :revision) = question;
    final one = found.length == 1;
    final count = plural(found.length, 'change');
    TextSpan lead(String text) => TextSpan(
      text: text,
      style: TextStyle(color: ws.text, fontWeight: WsMetrics.fwSemibold),
    );
    final lost = [for (final report in found) ..._values(blockOf(report))];
    return Padding(
      padding: const .only(top: WsMetrics.space2),
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          AreaBar(
            leading: SmallIcon(
              question.address == null
                  ? LucideIcons.laptop
                  : LucideIcons.server,
              ws.textMuted,
            ),
            line: [
              (name, true),
              (
                [
                  '',
                  count,
                  if (question.away case (:final from, :final to))
                    'away from ${formatDate(from)} to ${formatDate(to)}',
                ].join(' · '),
                false,
              ),
            ],
            action: question.offline
                ? null
                : Wrap(
                    spacing: WsMetrics.space1,
                    children: [
                      PrimaryButton(
                        label: 'Import $count',
                        semanticsLabel: 'Import $count from $name',
                        onPressed: onImport,
                      ),
                      SecondaryButton(
                        label: 'Replace on $name',
                        color: ws.danger,
                        onPressed: onReplace,
                      ),
                    ],
                  ),
          ),
          if (question.offline)
            _text(wentOffline(name), ws.textMuted)
          else ...[
            _text(
              ' makes ${one ? 'this' : 'these'} the Workspace’s '
              '${one ? 'version' : 'versions'}. '
              '${others.isEmpty ? '' : _get(others, one)}You can undo it.',
              ws.textMuted,
              lead: lead('Import'),
            ),
            _text(
              ' gives $name the Workspace’s '
              '${one ? 'version' : 'versions'}. Its own '
              '${one ? 'stays' : 'stay'} in its log as revision $revision.',
              ws.textMuted,
              lead: lead('Replace'),
            ),
            if (lost.isNotEmpty)
              _text(
                'Replace also deletes the ${lost.length == 1 ? 'value' : 'values'} '
                'of ${listed(lost)} on $name. Liquid has no copy of '
                '${lost.length == 1 ? 'it' : 'them'}.',
                ws.danger,
              ),
          ],
          for (final report in found)
            _ChangedItem(
              key: ValueKey(blockOf(report)),
              question: question,
              report: report,
              also: also(blockOf(report)),
              edited: edited(blockOf(report)),
            ),
        ],
      ),
    );
  }
}

class const _ChangedItem({
  super.key,
  required final HostQuestion question,
  required final BridgeBlockReport report,
  required final List<String> also,
  required final String? edited,
}) extends StatefulWidget {
  @override
  State<_ChangedItem> createState() => _ChangedItemState();
}

class _ChangedItemState() extends State<_ChangedItem> {
  var _open = true;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final HostQuestion(:name, :others, :newer, ours: all) = widget.question;
    final block = blockOf(widget.report);
    final ours = all[block];
    final theirs = hostVersion(widget.report);
    final files = changedFiles(block, ours, theirs);
    final onlyThere = ours == null;
    final state = theirs == null
        ? 'deleted there'
        : onlyThere
        ? 'only on $name'
        : ours is Map<String, String> && theirs is Map<String, String>
        ? '${files.length} of ${{...ours.keys, ...theirs.keys}.length} files changed'
        : 'changed';
    final says = [
      if (newer.contains(block))
        onlyThere
            ? 'The Workspace deleted it. Import brings it back, Replace '
                  'deletes it on $name.'
            : 'The Workspace’s version is newer${widget.edited ?? '.'}'
      else if (onlyThere)
        'Import adds it to the Workspace'
            '${block.kind == .instruction ? '' : ', in no capability set'}. '
            'Replace deletes it on $name.',
      if (theirs == null)
        'Import deletes it in the Workspace'
            '${others.isEmpty ? '' : ' and on ${listed(others)}'}. '
            'Replace puts it back on $name.',
    ];
    return Container(
      decoration: BoxDecoration(
        border: Border(bottom: BorderSide(color: ws.border)),
      ),
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          Semantics(
            button: true,
            expanded: _open,
            child: InkWell(
              borderRadius: .circular(WsMetrics.radius),
              onTap: () => setState(() => _open = !_open),
              child: ConstrainedBox(
                constraints: const BoxConstraints(minHeight: 36),
                child: Row(
                  spacing: WsMetrics.space2,
                  children: [
                    SmallIcon(
                      _open
                          ? LucideIcons.chevronDown
                          : LucideIcons.chevronRight,
                      ws.textMuted,
                    ),
                    Expanded(
                      flex: 2,
                      child: Text(
                        block.name,
                        style: compactStyle(ws.text)
                            .copyWith(fontWeight: WsMetrics.fwMedium),
                      ),
                    ),
                    Expanded(
                      flex: 3,
                      child: Text(
                        [
                          switch (block.kind) {
                            .instruction => 'Instruction',
                            .skill => 'Skill',
                            .mcpServer => 'MCP server',
                          },
                          widget.also.isEmpty
                              ? state
                              : 'also changed on ${listed(widget.also)}',
                        ].join(' · '),
                        textAlign: .end,
                        style: smallStyle(ws.textMuted),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
          if (_open)
            Padding(
              padding: const .only(bottom: WsMetrics.space3),
              child: Column(
                crossAxisAlignment: .stretch,
                children: [
                  for (final text in says) _text(text, ws.textMuted),
                  if (theirs != null)
                    for (final file in files)
                      _FileDiff(file: file, host: name),
                  if (block.kind == .mcpServer && theirs != null)
                    _text(
                      'Values stay on $name. Liquid sees only that one is '
                      'set, so a changed value does not show here.',
                      ws.textMuted,
                    ),
                ],
              ),
            ),
        ],
      ),
    );
  }
}

class const _FileDiff({
  required final ChangedFile file,
  required final String host,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final legend = smallStyle(ws.textMuted);
    final lines = DiffLines(
      differingLines(before: file.ours, after: file.theirs),
    );
    return Semantics(
      container: true,
      label: 'Differences, Workspace then $host',
      child: Container(
        margin: const .only(top: WsMetrics.space2),
        clipBehavior: .antiAlias,
        decoration: roundedBox(ws.recess, border: ws.border),
        child: Column(
          crossAxisAlignment: .stretch,
          children: [
            Padding(
              padding: const .symmetric(
                horizontal: WsMetrics.space3,
                vertical: WsMetrics.space1,
              ),
              child: Wrap(
                spacing: WsMetrics.space4,
                children: [
                  Text(file.name, style: legend.copyWith(color: ws.text)),
                  Text('− Workspace', style: legend),
                  Text('+ $host', style: legend),
                ],
              ),
            ),
            for (final (index, line) in lines.indexed)
              if (index > 0 || line.kind != .hunk)
                UnifiedLineRow(
                  line: line.kind == .hunk ? const DiffLine(.hunk, '⋯') : line,
                  language: languageOf(file.name),
                  wrap: true,
                ),
          ],
        ),
      ),
    );
  }
}
