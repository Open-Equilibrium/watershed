import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../menu.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'session_card_settings.dart';

class CardRow extends StatelessWidget {
  const CardRow({super.key, required this.children, this.onTap});

  final List<Widget> children;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Material(
      type: MaterialType.transparency,
      child: InkWell(
        borderRadius: BorderRadius.circular(WsMetrics.radiusLg),
        hoverColor: ws.hover,
        highlightColor: Colors.transparent,
        splashColor: Colors.transparent,
        onTap: onTap,
        child: Container(
          height: 32,
          padding: const EdgeInsets.symmetric(horizontal: 10),
          child: DefaultTextStyle.merge(
            style: TextStyle(
              fontSize: WsMetrics.fsCompact,
              fontWeight: WsMetrics.fwMedium,
              color: ws.text,
            ),
            child: Row(spacing: 10, children: children),
          ),
        ),
      ),
    );
  }
}

class CardSection extends StatelessWidget {
  const CardSection({super.key, this.divided = false, required this.children});

  final bool divided;
  final List<Widget> children;

  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(
      border: divided
          ? Border(top: BorderSide(color: context.ws.border))
          : null,
    ),
    child: Padding(
      padding: const EdgeInsets.fromLTRB(
        WsMetrics.space3,
        WsMetrics.space3,
        WsMetrics.space3,
        10,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: children,
      ),
    ),
  );
}

class CardHeading extends StatelessWidget {
  const CardHeading({super.key, required this.title, this.trailing});

  final String title;
  final Widget? trailing;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(
      10,
      0,
      WsMetrics.space1,
      WsMetrics.space1,
    ),
    child: Row(
      children: [
        Expanded(
          child: Text(
            title,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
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

class PagedRows extends StatefulWidget {
  const PagedRows({
    super.key,
    required this.rows,
    required this.initial,
    this.page,
    this.collapsible = false,
  });

  final List<Widget> rows;
  final int initial;
  final int? page;
  final bool collapsible;

  @override
  State<PagedRows> createState() => _PagedRowsState();
}

class _PagedRowsState extends State<PagedRows> {
  late int _visible = widget.initial;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final hidden = widget.rows.length - _visible;
    final more = widget.page == null ? hidden : math.min(hidden, widget.page!);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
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

class CardChoice<T> extends StatelessWidget {
  const CardChoice({
    super.key,
    required this.label,
    required this.value,
    required this.options,
    required this.onSelect,
  });

  final String label;
  final String value;
  final List<(T, String)> options;
  final ValueChanged<T> onSelect;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return MenuButton<T>(
      onSelected: onSelect,
      entries: (choose) => [
        for (final (option, name) in options)
          MenuRow(
            label: name,
            checked: name == value,
            onTap: () => choose(option),
          ),
      ],
      trigger: (open) => CardRow(
        onTap: open,
        children: [
          Flexible(
            child: Text(label, maxLines: 1, overflow: TextOverflow.ellipsis),
          ),
          Expanded(
            child: Row(
              mainAxisAlignment: MainAxisAlignment.end,
              spacing: WsMetrics.space1,
              children: [
                Flexible(
                  child: Text(
                    value,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    textAlign: TextAlign.end,
                    style: TextStyle(
                      color: ws.textFaint,
                      fontSize: WsMetrics.fsSmall,
                    ),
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
    );
  }
}
