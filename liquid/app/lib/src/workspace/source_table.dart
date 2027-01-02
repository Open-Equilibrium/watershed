import 'package:flutter/material.dart';

import '../rust/api/source.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../controls.dart';
import '../menu.dart';
import 'lookup.dart';
import 'page_icon.dart';
import 'workspace_state.dart';

class const SourceTable({
  super.key,
  required final WorkspaceState state,
  required final BridgeSourceFile file,
  required final List<Widget> head,
  required final List<(String, String, String)> users,
  required final bool root,
  required final ValueChanged<String>? onPage,
  required final ValueChanged<String> onOpenPage,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final faint = compactStyle(ws.textFaint);
    final caption = smallStyle(ws.textFaint);
    Widget line(List<String> cells, {bool header = false}) => Container(
      height: header ? 30 : WsMetrics.rowTable,
      decoration: ruledBox(ws, header ? ws.subtle : null),
      child: Row(
        children: [
          for (final (at, cell) in cells.indexed)
            Expanded(
              child: Padding(
                padding: const .symmetric(horizontal: WsMetrics.space3),
                child: Text(
                  cell,
                  maxLines: 1,
                  overflow: .ellipsis,
                  textAlign: file.columns[at].number ? .right : .left,
                  style: header ? faint : null,
                ),
              ),
            ),
        ],
      ),
    );
    final tail = <Widget>[
      const SizedBox(height: WsMetrics.space4),
      if (root) ...[
        Row(
          spacing: WsMetrics.space3,
          children: [
            if (onPage case final pick?)
              _PagePicker(state: state, onPage: pick),
            Flexible(
              child: OneLine(
                'Liquid reads this file and never writes it.',
                caption,
              ),
            ),
          ],
        ),
        const SizedBox(height: WsMetrics.space4),
        Text('Used by', style: caption),
        const SizedBox(height: WsMetrics.space1),
        if (users.isEmpty) Text('No Pages yet', style: caption),
        for (final (page, _, title) in users)
          InkButton(
            key: ValueKey('source user $page'),
            onTap: () => onOpenPage(page),
            child: SizedBox(
              height: 32,
              child: Row(
                children: [
                  Icon(LucideIcons.barChart3, size: 14, color: ws.textFaint),
                  const SizedBox(width: WsMetrics.space2),
                  Expanded(child: Text(title)),
                  Text(
                    'Chart · ${titled(state.titleOf(page))}',
                    style: caption,
                  ),
                ],
              ),
            ),
          ),
      ],
    ];
    return SourceScroll([
      SliverList.list(
        children: [
          ...head,
          line([for (final column in file.columns) column.name], header: true),
        ],
      ),
      SliverFixedExtentList.builder(
        itemExtent: WsMetrics.rowTable,
        itemCount: file.rows.length,
        itemBuilder: (context, index) => line(file.rows[index]),
      ),
      SliverList.list(children: tail),
    ]);
  }
}

class const SourceScroll(final List<Widget> slivers, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => CustomScrollView(
    slivers: [
      SliverPadding(
        padding: const .fromLTRB(
          WsMetrics.space7,
          28,
          WsMetrics.space7,
          WsMetrics.space8,
        ),
        sliver: SliverCrossAxisConstrained(
          maxCrossAxisExtent: WsMetrics.widthReading,
          child: SliverMainAxisGroup(slivers: slivers),
        ),
      ),
    ],
  );
}

class const SliverCrossAxisConstrained({
  super.key,
  required final double maxCrossAxisExtent,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => SliverLayoutBuilder(
    builder: (context, constraints) {
      final extra = constraints.crossAxisExtent - maxCrossAxisExtent;
      return SliverPadding(
        padding: .symmetric(horizontal: extra > 0 ? extra / 2 : 0),
        sliver: child,
      );
    },
  );
}

class const _PagePicker({
  required final WorkspaceState state,
  required final ValueChanged<String> onPage,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => MenuButton<String>(
    onSelected: onPage,
    entries: (choose) => [
      for (final area in state.areas.value)
        for (final page in state.pages(area.id).value)
          MenuRow(
            key: ValueKey('use in ${page.id}'),
            leading: PageIcon(page.icon, size: WsMetrics.iconMd),
            label: titled(page.title),
            onTap: () => choose(page.id),
          ),
    ],
    trigger: (open) => SecondaryButton(
      label: 'Use in a Block…',
      icon: LucideIcons.link,
      onPressed: open,
    ),
  );
}
