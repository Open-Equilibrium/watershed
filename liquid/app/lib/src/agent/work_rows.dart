import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../format.dart';
import '../rust/api/events.dart';
import '../session/session_state.dart';
import '../rust/api/markdown.dart';
import '../rust/api/section.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/markdown_view.dart';
import '../workspace/section/section_paragraph.dart' show markedStyle;

const workRowHeight = 28.0;

List<InlineSpan> _inlineMarkdown(String text, TextStyle base, WsPalette ws) {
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
          style: markedStyle(base, marks, ws),
        ),
      );
      first = false;
    }
  }
  return spans;
}

class ReasoningRow extends StatefulWidget {
  const ReasoningRow({super.key, this.item, this.text});

  final ItemView? item;

  final String? text;

  @override
  State<ReasoningRow> createState() => _ReasoningRowState();
}

class _ReasoningRowState extends State<ReasoningRow> {
  var _open = false;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = compactStyle(ws.textMuted);
    Widget row(Widget label) => SizedBox(
      height: workRowHeight,
      child: Row(
        children: [
          Icon(LucideIcons.brain, size: WsMetrics.iconMd, color: ws.textMuted),
          const SizedBox(width: WsMetrics.space3),
          Expanded(child: label),
        ],
      ),
    );
    Widget summary(String text) => Text.rich(
      TextSpan(children: _inlineMarkdown(text, muted, ws)),
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
    );
    final thought = widget.item;
    if (thought == null) return row(summary(widget.text ?? ''));
    return ValueListenableBuilder(
      valueListenable: thought.text,
      builder: (context, value, _) {
        if (value.trim().isEmpty) return const SizedBox.shrink();
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            InkWell(
              borderRadius: BorderRadius.circular(WsMetrics.radius),
              onTap: () => setState(() => _open = !_open),
              child: row(
                _open ? Text('Thought', style: muted) : summary(value),
              ),
            ),
            if (_open)
              Padding(
                padding: const EdgeInsets.only(
                  left: WsMetrics.iconMd + WsMetrics.space3,
                  bottom: WsMetrics.space2,
                ),
                child: MarkdownView(text: value, chat: true),
              ),
          ],
        );
      },
    );
  }
}

class WorkGroup extends StatefulWidget {
  const WorkGroup({super.key, required this.items});

  final List<ItemView> items;

  @override
  State<WorkGroup> createState() => _WorkGroupState();
}

class _WorkGroupState extends State<WorkGroup> {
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

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final style = compactStyle(ws.textMuted);
    final tools = [
      for (final item in widget.items)
        if (item.kind != BridgeItemKind.reasoning) item,
    ];
    final thoughts = [
      for (final item in widget.items)
        if (item.kind == BridgeItemKind.reasoning) item,
    ];
    return ListenableBuilder(
      listenable: Listenable.merge([
        for (final item in widget.items) item.outcome,
        for (final thought in thoughts) thought.text,
      ]),
      builder: (context, _) {
        final running = tools
            .where((item) => item.outcome.value == null)
            .length;
        final latest = thoughts
            .map((thought) => thought.text.value)
            .where((text) => text.trim().isNotEmpty)
            .lastOrNull;
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            InkWell(
              key: const Key('tool group'),
              borderRadius: BorderRadius.circular(WsMetrics.radius),
              onTap: () => setState(() => _open = !_open),
              child: SizedBox(
                height: workRowHeight,
                child: Row(
                  children: [
                    SizedBox(
                      width: WsMetrics.iconMd,
                      child: Icon(
                        _open
                            ? LucideIcons.chevronDown
                            : LucideIcons.chevronRight,
                        size: 12,
                        color: ws.textFaint,
                      ),
                    ),
                    const SizedBox(width: WsMetrics.space3),
                    Text('${tools.length} tool calls', style: style),
                    if (running > 0) ...[
                      const SizedBox(width: WsMetrics.space3),
                      Text('$running running', style: style),
                    ],
                  ],
                ),
              ),
            ),
            if (!_open && latest != null) ReasoningRow(text: latest),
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
                    padding: EdgeInsets.zero,
                    itemCount: widget.items.length,
                    itemBuilder: (context, index) {
                      final item = widget.items[index];
                      return Padding(
                        padding: const EdgeInsets.only(top: WsMetrics.space2),
                        child: item.kind == BridgeItemKind.reasoning
                            ? ReasoningRow(item: item)
                            : ToolRow(item: item),
                      );
                    },
                  ),
                ),
              ),
          ],
        );
      },
    );
  }
}

class ToolRow extends StatefulWidget {
  const ToolRow({super.key, required this.item});

  final ItemView item;

  @override
  State<ToolRow> createState() => _ToolRowState();
}

class _ToolRowState extends State<ToolRow> {
  var _open = false;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final item = widget.item;
    final target = item.target ?? '';
    return ValueListenableBuilder(
      valueListenable: item.outcome,
      builder: (context, outcome, _) {
        final (mark, markColor) = switch (outcome) {
          (stopped: true, failed: _, durationMs: _) => (
            LucideIcons.circleSlash,
            ws.textMuted,
          ),
          (failed: true, stopped: _, durationMs: _) => (
            LucideIcons.x,
            ws.danger,
          ),
          (failed: false, stopped: _, durationMs: _) => (
            LucideIcons.check,
            ws.success,
          ),
          null => (LucideIcons.loader, ws.textFaint),
        };
        final duration = outcome?.durationMs;
        final muted = smallStyle(ws.textMuted);
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Semantics(
              button: true,
              expanded: _open,
              child: InkWell(
                borderRadius: BorderRadius.circular(WsMetrics.radius),
                onTap: () => setState(() => _open = !_open),
                child: SizedBox(
                  height: workRowHeight,
                  child: Row(
                    children: [
                      SizedBox(
                        width: WsMetrics.iconMd,
                        child: Icon(mark, size: 14, color: markColor),
                      ),
                      const SizedBox(width: WsMetrics.space3),
                      Expanded(
                        child: Text.rich(
                          TextSpan(
                            children: [
                              TextSpan(
                                text: outcome?.stopped == true
                                    ? 'Stopped'
                                    : item.tool ?? '',
                                style: compactStyle(ws.textMuted),
                              ),
                              const WidgetSpan(
                                child: SizedBox(width: WsMetrics.space3),
                              ),
                              TextSpan(text: target, style: monoStyle(context)),
                            ],
                          ),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                        ),
                      ),
                      if (duration != null)
                        Text(formatDuration(duration), style: muted),
                    ],
                  ),
                ),
              ),
            ),
            if (_open)
              Padding(
                padding: const EdgeInsets.only(
                  left: WsMetrics.iconMd + WsMetrics.space3,
                  top: WsMetrics.space1,
                  bottom: WsMetrics.space3,
                ),
                child: ValueListenableBuilder(
                  valueListenable: item.text,
                  builder: (context, output, _) => Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    spacing: WsMetrics.space2,
                    children: [
                      if (target.isNotEmpty)
                        Text(
                          item.kind == BridgeItemKind.commandExecution
                              ? '\$ $target'
                              : target,
                          style: monoStyle(context),
                        ),
                      if (output.trim().isNotEmpty)
                        Text(
                          output.trimRight(),
                          style: monoStyle(context, color: ws.textMuted),
                        )
                      else if (outcome != null)
                        Text(
                          'No output.',
                          style: muted.copyWith(fontStyle: FontStyle.italic),
                        ),
                    ],
                  ),
                ),
              ),
          ],
        );
      },
    );
  }
}
