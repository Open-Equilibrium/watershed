import 'dart:math' as math;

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
  required final ValueChanged<String> onPage,
  required final ValueChanged<String> onOpenPage,
}) extends StatefulWidget {
  @override
  State<SourceTable> createState() => _SourceTableState();
}

class _SourceTableState() extends State<SourceTable> {
  static const _minColumn = 128.0;

  final _across = ScrollController();

  @override
  void dispose() {
    _across.dispose();
    super.dispose();
  }

  Widget _held(Widget child, double width) => ListenableBuilder(
    listenable: _across,
    builder: (context, child) => Align(
      alignment: .centerLeft,
      child: Transform.translate(
        offset: Offset(_across.hasClients ? _across.offset : 0, 0),
        child: SizedBox(width: width, child: child),
      ),
    ),
    child: child,
  );

  @override
  Widget build(BuildContext context) {
    final SourceTable(
      :state,
      :file,
      :head,
      :users,
      :root,
      :onPage,
      :onOpenPage,
    ) = widget;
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
            _PagePicker(state: state, onPage: onPage),
            Flexible(
              child: Text(
                'Liquid reads this file and never writes it.',
                maxLines: 1,
                overflow: .ellipsis,
                style: caption,
              ),
            ),
          ],
        ),
        const SizedBox(height: WsMetrics.space4),
        Text('Used by', style: caption),
        const SizedBox(height: WsMetrics.space1),
        if (users.isEmpty) Text('No Pages yet', style: caption),
        for (final (page, _, title) in users)
          InkWell(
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
    return LayoutBuilder(
      builder: (context, box) {
        const sides = 2 * WsMetrics.space7;
        final reading = math.min(box.maxWidth - sides, WsMetrics.widthReading);
        final table = math.max(reading, file.columns.length * _minColumn);
        return Scrollbar(
          controller: _across,
          child: SingleChildScrollView(
            controller: _across,
            scrollDirection: .horizontal,
            child: SizedBox(
              width: math.max(box.maxWidth, table + sides),
              child: CustomScrollView(
                slivers: [
                  SliverPadding(
                    padding: const .fromLTRB(
                      WsMetrics.space7,
                      28,
                      WsMetrics.space7,
                      WsMetrics.space8,
                    ),
                    sliver: SliverCrossAxisConstrained(
                      maxCrossAxisExtent: table,
                      child: SliverList.list(
                        children: [
                          for (final part in head) _held(part, reading),
                          line([
                            for (final column in file.columns) column.name,
                          ], header: true),
                          for (final row in file.rows) line(row),
                          for (final part in tail) _held(part, reading),
                        ],
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
        );
      },
    );
  }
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
