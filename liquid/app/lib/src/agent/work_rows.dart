import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../format.dart';
import '../rust/api/timeline.dart';
import '../session/session_state.dart';
import '../rust/api/markdown.dart';
import '../rust/api/section.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/markdown_view.dart';
import '../workspace/section/section_paragraph.dart' show markedStyle;
import 'command_output.dart';
import 'work_wording.dart';

const workRowHeight = 28.0;

List<InlineSpan> _inlineMarkdown(
  BuildContext context,
  String text,
  TextStyle base,
) {
  final spans = <InlineSpan>[];
  for (final block in ChatMarkdown.read(text)) {
    final runs = block.kind == BridgePastedKind.paragraph
        ? [
            for (final run in block.paragraph.runs)
              (run.text, {for (final mark in run.marks) mark.kind: mark}),
          ]
        : [(block.text, const <BridgeMarkKind, BridgeMark>{})];
    var first = true;
    for (final (text, marks) in runs) {
      final flat = text.replaceAll(RegExp(r'\s+'), ' ');
      if (flat.trim().isEmpty) continue;
      spans.add(
        TextSpan(
          text: first && spans.isNotEmpty ? ' ${flat.trimLeft()}' : flat,
          style: markedStyle(base, marks, context.ws, context.look),
        ),
      );
      first = false;
    }
  }
  return spans;
}

class const ReasoningRow({super.key, required final ItemView item})
    extends StatefulWidget {
  @override
  State<ReasoningRow> createState() => _ReasoningRowState();
}

class _ReasoningRowState() extends State<ReasoningRow> {
  var _open = false;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = compactStyle(ws.textMuted);
    return ListenableBuilder(
      listenable: .merge([widget.item.text, widget.item.outcome]),
      builder: (context, _) {
        final value = widget.item.text.value;
        if (value.trim().isEmpty) return const SizedBox.shrink();
        return Column(
          crossAxisAlignment: .stretch,
          children: [
            WorkLine(
              icon: LucideIcons.brain,
              open: _open,
              onTap: () => setState(() => _open = !_open),
              label: _open
                  ? Text(
                      widget.item.state == .running ? 'Thinking' : 'Thought',
                      style: muted,
                    )
                  : Text.rich(
                      TextSpan(
                        children: _inlineMarkdown(context, value, muted),
                      ),
                      maxLines: 1,
                      overflow: .ellipsis,
                    ),
            ),
            if (_open) _Details(child: MarkdownView(text: value, chat: true)),
          ],
        );
      },
    );
  }
}

class const WorkLine({
  super.key,
  required final IconData icon,
  required final Widget label,
  final Color? color,
  final List<Widget> trailing = const [],
  final String? semantics,
  final bool open = false,
  final VoidCallback? onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final row = ConstrainedBox(
      constraints: const BoxConstraints(minHeight: workRowHeight),
      child: Row(
        spacing: WsMetrics.space3,
        children: [
          Icon(
            icon,
            size: WsMetrics.iconMd,
            color: color ?? context.ws.textMuted,
          ),
          Expanded(
            child: semantics == null
                ? label
                : Semantics(
                    label: semantics,
                    child: ExcludeSemantics(child: label),
                  ),
          ),
          ...trailing,
        ],
      ),
    );
    if (onTap == null) return row;
    return Semantics(
      button: true,
      expanded: open,
      child: InkWell(
        borderRadius: .circular(WsMetrics.radius),
        onTap: onTap,
        child: row,
      ),
    );
  }
}

class const _Details({required final Widget child}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Padding(
    padding: const .only(
      left: WsMetrics.iconMd + WsMetrics.space3,
      top: WsMetrics.space1,
      bottom: WsMetrics.space3,
    ),
    child: child,
  );
}

String _spoken(String label, bool failed) =>
    failed ? '$label, tool call failed' : label;

class const WorkGroup({
  super.key,
  required final List<ItemView> items,
  required final OpenOutput output,
  final String? root,
  final bool live = false,
  final bool waiting = false,
}) extends StatefulWidget {
  @override
  State<WorkGroup> createState() => _WorkGroupState();
}

class _WorkGroupState() extends State<WorkGroup> {
  static const _areaHeight = 288.0;

  var _open = false;

  final _area = ScrollController();

  @override
  void didUpdateWidget(WorkGroup old) {
    super.didUpdateWidget(old);
    if (widget.items.length <= old.items.length || !_area.hasClients) return;
    final position = _area.position;
    if (position.maxScrollExtent - position.pixels > 1) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (_area.hasClients) _area.jumpTo(_area.position.maxScrollExtent);
    });
  }

  @override
  void dispose() {
    _area.dispose();
    super.dispose();
  }

  void _toggle() => setState(() => _open = !_open);

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: .merge([
      for (final item in widget.items) ...[
        item.outcome,
        item.facts,
        if (item.kind == .reasoning) item.text,
      ],
    ]),
    builder: (context, _) {
      final shown = [
        for (final item in widget.items)
          if (item.kind != .reasoning || item.text.value.trim().isNotEmpty)
            item,
      ];
      if (!widget.live) {
        return switch (shown) {
          [] => const SizedBox.shrink(),
          [final sole] => _row(sole, sole: true),
          _ => _opening(shown, [_header(shown)]),
        };
      }
      if (shown.isEmpty) return const ThinkingRow();
      final running = shown.reversed
          .where((item) => item.state == .running)
          .firstOrNull;
      final latest = running ?? shown.last;
      if (latest.state == .failed) {
        return _opening(shown, [ThinkingRow(open: _open, onTap: _toggle)]);
      }
      final active =
          running != null || (latest.state == .completed && !widget.waiting);
      return _opening(
        shown,
        _live(shown, latest, active),
        after: active || widget.waiting ? null : const ThinkingRow(),
      );
    },
  );

  Widget _row(ItemView item, {bool sole = false}) => item.kind == .reasoning
      ? ReasoningRow(key: ValueKey(item.id), item: item)
      : ToolRow(
          key: ValueKey(item.id),
          item: item,
          output: widget.output,
          root: widget.root,
          sole: sole,
        );

  Widget _header(List<ItemView> shown) {
    final label = summaryOf(shown);
    final last = shown.reversed
        .where((item) => item.kind != .reasoning)
        .firstOrNull;
    final failed = last != null && stepFailed(last);
    return WorkLine(
      key: const Key('tool group'),
      icon: summaryIcon(shown),
      semantics: _spoken(label, failed),
      open: _open,
      onTap: _toggle,
      label: _text(label),
    );
  }

  List<Widget> _live(List<ItemView> shown, ItemView latest, bool active) {
    final thought = shown.reversed
        .where((item) => item.kind == .reasoning)
        .firstOrNull;
    final said = _open || thought == null
        ? ''
        : liveThought(thought.text.value);
    final thinking = latest.kind == .reasoning;
    final label = thinking && said.isNotEmpty
        ? (active ? 'Thinking' : 'Thought')
        : stepLabel(latest, root: widget.root, live: true, active: active);
    return [
      if (said.isNotEmpty)
        WorkLine(
          icon: LucideIcons.brain,
          open: _open,
          onTap: _toggle,
          label: _text(said, lines: 4),
        ),
      WorkLine(
        key: const Key('tool group'),
        icon: stepIcon(latest),
        semantics: _spoken(label, stepFailed(latest)),
        open: _open,
        onTap: _toggle,
        label: _text(label),
        trailing: [
          if (latest.state == .running)
            Icon(LucideIcons.loader, size: 14, color: context.ws.textFaint),
        ],
      ),
    ];
  }

  Widget _text(String text, {int lines = 1}) => Text(
    text,
    maxLines: lines,
    overflow: .ellipsis,
    style: compactStyle(context.ws.textMuted),
  );

  Widget _opening(List<ItemView> shown, List<Widget> closed, {Widget? after}) =>
      Column(
        crossAxisAlignment: .stretch,
        children: [
          ...closed,
          if (_open)
            Semantics(
              label: 'Tool calls',
              container: true,
              child: ConstrainedBox(
                constraints: BoxConstraints(
                  maxHeight: math.min(
                    _areaHeight,
                    MediaQuery.sizeOf(context).height / 2,
                  ),
                ),
                child: ListView.builder(
                  controller: _area,
                  shrinkWrap: true,
                  padding: const .only(left: WsMetrics.space4),
                  itemCount: shown.length,
                  itemBuilder: (context, index) => _row(shown[index]),
                ),
              ),
            ),
          ?after,
        ],
      );
}

class const ThinkingRow({
  super.key,
  final String label = 'Thinking',
  final bool open = false,
  final VoidCallback? onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => WorkLine(
    icon: LucideIcons.brain,
    open: open,
    onTap: onTap,
    label: Text(label, style: compactStyle(context.ws.textMuted)),
  );
}

class const ToolRow({
  super.key,
  required final ItemView item,
  required final OpenOutput output,
  final String? root,
  final bool sole = false,
}) extends StatefulWidget {
  @override
  State<ToolRow> createState() => _ToolRowState();
}

class _ToolRowState() extends State<ToolRow> {
  var _open = false;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final item = widget.item;
    final muted = smallStyle(ws.textMuted);
    return ListenableBuilder(
      listenable: .merge([item.outcome, item.facts]),
      builder: (context, _) {
        final label = widget.sole
            ? soleStepLabel(item, root: widget.root)
            : stepLabel(item, root: widget.root);
        final word = stateWord(item.state);
        final failed = stepFailed(item);
        final duration = item.outcome.value?.durationMs;
        final plainCommand =
            item.kind == .commandExecution &&
            item.facts.value.used?.label == null;
        return Column(
          crossAxisAlignment: .stretch,
          children: [
            WorkLine(
              icon: stepIcon(item),
              color: failed ? ws.danger : null,
              semantics: _spoken(label, failed),
              open: _open,
              onTap: () => setState(() => _open = !_open),
              label: Text(
                label,
                maxLines: 1,
                overflow: .ellipsis,
                style: plainCommand
                    ? monoStyle(context, color: ws.textMuted)
                    : compactStyle(ws.textMuted),
              ),
              trailing: [
                if (word.isNotEmpty && !label.startsWith(word))
                  Text(word, style: muted),
                if (duration != null)
                  Text(formatDuration(duration), style: muted),
                if (item.state == .running)
                  Icon(LucideIcons.loader, size: 14, color: ws.textFaint),
              ],
            ),
            if (_open) _Details(child: _opened(context)),
          ],
        );
      },
    );
  }

  Widget _opened(BuildContext context) {
    final item = widget.item;
    final BridgeToolUse? used = item.facts.value.used;
    final target = item.facts.value.target ?? '';
    final files = [
      for (final file in used?.files ?? const <String>[])
        relativePath(file, widget.root),
    ];
    final about = item.kind == .commandExecution
        ? '\$ $target'
        : files.isEmpty
        ? target
        : files.join('\n');
    return ValueListenableBuilder(
      valueListenable: item.text,
      builder: (context, output, _) => Column(
        crossAxisAlignment: .start,
        spacing: WsMetrics.space2,
        children: [
          if (target.isNotEmpty || files.isNotEmpty)
            Text(about, style: monoStyle(context)),
          if (output.trim().isNotEmpty)
            StoredCommandOutput(
              output,
              resizable: item.kind == .commandExecution,
            )
          else if (item.kind == .commandExecution)
            LiveCommandOutput(() => widget.output(item.id))
          else if (item.outcome.value != null)
            const OutputNote('No output.'),
        ],
      ),
    );
  }
}
