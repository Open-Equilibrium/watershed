import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'session_card_settings.dart';

class const CardRow({
  super.key,
  required final List<Widget> children,
  final VoidCallback? onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Material(
      type: .transparency,
      child: InkButton(
        borderRadius: .circular(WsMetrics.radius),
        hoverColor: ws.hover,
        highlightColor: Colors.transparent,
        splashColor: Colors.transparent,
        onTap: onTap,
        child: Container(
          height: 32,
          padding: const .symmetric(horizontal: 10),
          child: DefaultTextStyle.merge(
            style: compactStyle(ws.text, WsMetrics.fwMedium),
            child: Row(spacing: 10, children: children),
          ),
        ),
      ),
    );
  }
}

class const CardSection({
  super.key,
  final bool divided = false,
  required final List<Widget> children,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(
      border: divided
          ? Border(top: BorderSide(color: context.ws.border))
          : null,
    ),
    child: Padding(
      padding: const .fromLTRB(
        WsMetrics.space3,
        WsMetrics.space3,
        WsMetrics.space3,
        10,
      ),
      child: Column(crossAxisAlignment: .stretch, children: children),
    ),
  );
}

class const CardHeading({
  super.key,
  required final String title,
  final Widget? trailing,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Padding(
    padding: const .fromLTRB(10, 0, WsMetrics.space1, WsMetrics.space1),
    child: Row(
      children: [
        Expanded(
          child: Text(
            title,
            maxLines: 1,
            overflow: .ellipsis,
            style: TextStyle(
              fontSize: WsMetrics.fsCaption,
              fontWeight: WsMetrics.fwMedium,
              color: context.ws.textMuted,
            ),
          ),
        ),
        ?trailing,
      ],
    ),
  );
}

List<MenuEntry> threadDetailsEntries(
  SessionCardSettingsController settings,
  ValueChanged<bool> choose,
) => [
  const MenuHeading('Show in thread details'),
  for (final item in CardItem.values)
    MenuRow(
      label: item.label,
      checked: settings.value.shows(item),
      onTap: () => unawaited(
        settings.change(
          settings.value.withItem(item, !settings.value.shows(item)),
        ),
      ),
    ),
  const MenuDivider(),
  MenuRow(
    label: 'Reset to default',
    onTap: settings.value.isDefault
        ? null
        : () {
            choose(true);
            unawaited(
              settings.change(
                SessionCardSettings(editor: settings.value.editor),
              ),
            );
          },
  ),
];

class const PagedRows({
  super.key,
  required final List<Widget> rows,
  required final int initial,
  final int? page,
  final bool collapsible = false,
}) extends StatefulWidget {
  @override
  State<PagedRows> createState() => _PagedRowsState();
}

class _PagedRowsState() extends State<PagedRows> {
  late int _visible = widget.initial;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final hidden = widget.rows.length - _visible;
    final more = widget.page == null ? hidden : math.min(hidden, widget.page!);
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        ...widget.rows.take(_visible),
        if (hidden > 0)
          CardRow(
            onTap: () => setState(() => _visible += more),
            children: [
              Icon(LucideIcons.plus, size: 16, color: ws.textFaint),
              Text('Show $more more'),
            ],
          ),
        if (hidden <= 0 && widget.collapsible && _visible > widget.initial)
          CardRow(
            onTap: () => setState(() => _visible = widget.initial),
            children: [
              Icon(LucideIcons.chevronUp, size: 16, color: ws.textFaint),
              const Text('Show less'),
            ],
          ),
      ],
    );
  }
}

class const CardChoice<T>({
  super.key,
  required final String label,
  required final String value,
  required final List<(T, String)> options,
  final String? Function(T option)? describe,
  required final ValueChanged<T> onSelect,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return MenuButton<T>(
      onSelected: onSelect,
      entries: (choose) => [
        for (final (option, name) in options)
          MenuRow(
            label: name,
            description: describe?.call(option),
            wrap: describe != null,
            checked: name == value,
            onTap: () => choose(option),
          ),
      ],
      trigger: (open) => CardRow(
        onTap: open,
        children: [
          Expanded(
            child: Row(
              mainAxisAlignment: .spaceBetween,
              spacing: WsMetrics.space2,
              children: [
                Flexible(child: Text(label, maxLines: 1, overflow: .ellipsis)),
                Flexible(
                  child: Row(
                    mainAxisSize: .min,
                    spacing: WsMetrics.space1,
                    children: [
                      Flexible(
                        child: Text(
                          value,
                          maxLines: 1,
                          overflow: .ellipsis,
                          style: smallStyle(ws.textFaint),
                        ),
                      ),
                      Icon(
                        LucideIcons.chevronDown,
                        size: WsMetrics.iconSm,
                        color: ws.textFaint,
                      ),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}
