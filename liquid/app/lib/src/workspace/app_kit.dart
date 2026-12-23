import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import '../controls.dart';
import '../menu.dart';
import '../text.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'app_drawing.dart';
import 'app_table.dart';
import 'app_view.dart';
import 'cell_pickers.dart';
import 'table_cells.dart';

const _spaces = [
  WsMetrics.space1,
  WsMetrics.space2,
  WsMetrics.space3,
  WsMetrics.space4,
  WsMetrics.space5,
  WsMetrics.space6,
  WsMetrics.space7,
  WsMetrics.space8,
];

double _space(Object? gap, double fallback) {
  if (gap is! num) return fallback;
  return _spaces.reduce(
    (nearer, space) =>
        (nearer - gap).abs() <= (space - gap).abs() ? nearer : space,
  );
}

String _plain(List<Object?> children) => [
  for (final child in children)
    if (child is! Map && child != null && child is! bool) '$child',
].join();

class const AppKit({
  super.key,
  required final Map<String, Object?> node,
  required final AppSend send,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => _element(context, node, send);
}

Widget _element(BuildContext context, Object? raw, AppSend send) {
  if (raw is! Map<String, Object?>) {
    return Text(
      '$raw',
      style: appType(
        WsMetrics.fsProse,
        WsMetrics.lhProse,
        color: context.ws.text,
      ),
    );
  }
  final ws = context.ws;
  final props = raw['props']! as Map<String, Object?>;
  final children = (raw['children'] as List?) ?? const [];
  final handler =
      handlerOf(props, 'onChange') ??
      handlerOf(props, 'onPress') ??
      handlerOf(props, 'onRowPress');
  List<Widget> kids() => [
    for (final child in children) _element(context, child, send),
  ];
  final label = props['label'] as String?;
  return switch (raw['type']) {
    'Stack' => Column(
      crossAxisAlignment: .stretch,
      spacing: _space(props['gap'], WsMetrics.space4),
      children: kids(),
    ),
    'Row' => Wrap(
      spacing: _space(props['gap'], WsMetrics.space4),
      runSpacing: _space(props['gap'], WsMetrics.space4),
      crossAxisAlignment: .center,
      children: kids(),
    ),
    'Card' => DecoratedBox(
      decoration: BoxDecoration(
        color: ws.surface,
        borderRadius: .circular(WsMetrics.radius),
      ),
      child: Padding(
        padding: const .all(WsMetrics.space5),
        child: Column(
          crossAxisAlignment: .stretch,
          spacing: WsMetrics.space3,
          children: kids(),
        ),
      ),
    ),
    'Heading' => Text(
      _plain(children),
      style: appType(
        WsMetrics.fsH3,
        WsMetrics.lhH3,
        color: ws.text,
        weight: WsMetrics.fwSemibold,
      ),
    ),
    'Text' => Text(
      _plain(children),
      style: appType(
        WsMetrics.fsProse,
        WsMetrics.lhProse,
        color: toneOf(ws, props['color'], ws.text),
      ),
    ),
    'Button' => SecondaryButton(
      label: children.isEmpty ? label ?? '' : _plain(children),
      onPressed: handler == null ? null : () => send(handler, null),
      disabledReason: handler == null ? 'This button has no action' : null,
    ),
    'TextField' => _Field(
      label: label,
      value: '${props['value'] ?? ''}',
      handler: handler,
      send: send,
    ),
    'NumberField' => _Field(
      label: label,
      value: '${props['value'] ?? ''}',
      handler: handler,
      send: send,
      numeric: true,
    ),
    'DateField' => _Date(
      label: label,
      value: '${props['value'] ?? ''}',
      handler: handler,
      send: send,
    ),
    'Select' => _Select(
      label: label,
      options: [
        for (final option in (props['options'] as List?) ?? const []) '$option',
      ],
      value: '${props['value'] ?? ''}',
      handler: handler,
      send: send,
    ),
    'Checkbox' => _Check(
      label: label,
      checked: props['checked'] == true,
      handler: handler,
      send: send,
    ),
    'Segments' => Segments<String>(
      options: [
        for (final option in (props['options'] as List?) ?? const [])
          ('$option', '$option'),
      ],
      selected: '${props['value'] ?? ''}',
      onSelect: (choice) {
        if (handler != null && choice != '${props['value']}') {
          send(handler, choice);
        }
      },
    ),
    'Table' => AppTable(
      columns: [
        for (final column in (props['columns'] as List?) ?? const []) '$column',
      ],
      rows: [
        for (final row in (props['rows'] as List?) ?? const [])
          [for (final cell in (row as List?) ?? const []) cell],
      ],
      onRowPress: handler == null ? null : (index) => send(handler, index),
    ),
    'Drawing' => AppDrawing(node: raw, send: send),
    _ => const SizedBox.shrink(),
  };
}

class const AppErrorView({super.key, required final String message})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Column(
      crossAxisAlignment: .start,
      spacing: WsMetrics.space2,
      children: [
        Row(
          spacing: WsMetrics.space2,
          children: [
            Icon(
              LucideIcons.triangleAlert,
              size: WsMetrics.iconSm,
              color: ws.danger,
            ),
            Text(
              'This App could not run.',
              style: appType(
                WsMetrics.fsUi,
                WsMetrics.lhUi,
                color: ws.danger,
                weight: WsMetrics.fwMedium,
              ),
            ),
          ],
        ),
        Text(
          '“$message”',
          style: appType(
            WsMetrics.fsSmall,
            WsMetrics.lhSmall,
            color: ws.textMuted,
          ),
        ),
      ],
    );
  }
}

class const _Field({
  required final String? label,
  required final String value,
  required final int? handler,
  required final AppSend send,
  final bool numeric = false,
}) extends StatefulWidget {
  @override
  State<_Field> createState() => _FieldState();
}

class _FieldState() extends State<_Field> {
  late final _controller = TextEditingController(text: widget.value);
  final _focus = FocusNode();

  @override
  void didUpdateWidget(_Field old) {
    super.didUpdateWidget(old);
    if (!_focus.hasFocus && _controller.text != widget.value) {
      _controller.value = TextEditingValue(
        text: widget.value,
        selection: .collapsed(offset: widget.value.length),
      );
    }
  }

  @override
  void dispose() {
    _controller.dispose();
    _focus.dispose();
    super.dispose();
  }

  void _changed(String text) {
    final handler = widget.handler;
    if (handler == null) return;
    if (!widget.numeric) {
      widget.send(handler, text);
    } else if (num.tryParse(text) case final number?) {
      widget.send(handler, number);
    }
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final field = TextField(
      controller: _controller,
      focusNode: _focus,
      keyboardType: widget.numeric ? .number : null,
      style: appType(WsMetrics.fsUi, WsMetrics.lhUi, color: ws.text),
      onChanged: _changed,
      decoration: InputDecoration(
        isDense: true,
        border: OutlineInputBorder(borderRadius: .circular(WsMetrics.radius)),
      ),
    );
    return _labelled(context, widget.label, field);
  }
}

class const _Date({
  required final String? label,
  required final String value,
  required final int? handler,
  required final AppSend send,
}) extends StatefulWidget {
  @override
  State<_Date> createState() => _DateState();
}

class _DateState() extends State<_Date> {
  final _typed = TextEditingController();
  final _picks = OverlayPortalController();

  @override
  void dispose() {
    _typed.dispose();
    super.dispose();
  }

  void _send(String stored) {
    final handler = widget.handler;
    if (handler != null) widget.send(handler, stored);
  }

  void _close() => _picks.hide();

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final locale = intlLocale(
      Localizations.localeOf(context),
      DateFormat.localeExists,
    );
    final day = parseDay(widget.value, locale);
    final shown = day == null ? widget.value : shownDays(locale).format(day);
    final field = AnchoredMenu(
      controller: _picks,
      height: DatePicker.height,
      onTapOutside: (_) => _close(),
      menu: (_) => DatePicker(
        text: _typed,
        locale: locale,
        onDay: (day) {
          _send(storedDays.format(day));
          _close();
        },
        onEnter: () {
          if (parseDay(_typed.text, locale) case final day?) {
            _send(storedDays.format(day));
          }
          _close();
        },
        onClear: () {
          _send('');
          _close();
        },
        onClose: _close,
        onTab: (_) => _close(),
      ),
      child: InkWell(
        onTap: () {
          writeText(_typed, TextEditingValue(text: shown));
          _picks.show();
        },
        child: InputDecorator(
          decoration: InputDecoration(
            isDense: true,
            border: OutlineInputBorder(
              borderRadius: .circular(WsMetrics.radius),
            ),
            suffixIcon: Icon(
              LucideIcons.calendar,
              size: WsMetrics.iconSm,
              color: ws.textMuted,
            ),
          ),
          child: Text(
            shown,
            style: appType(WsMetrics.fsUi, WsMetrics.lhUi, color: ws.text),
          ),
        ),
      ),
    );
    return _labelled(context, widget.label, field);
  }
}

Widget _labelled(BuildContext context, String? label, Widget child) {
  if (label == null) return child;
  return Column(
    crossAxisAlignment: .stretch,
    spacing: WsMetrics.space1,
    children: [
      Text(
        label,
        style: appType(
          WsMetrics.fsSmall,
          WsMetrics.lhSmall,
          color: context.ws.textMuted,
        ),
      ),
      child,
    ],
  );
}

class const _Select({
  required final String? label,
  required final List<String> options,
  required final String value,
  required final int? handler,
  required final AppSend send,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return _labelled(
      context,
      label,
      MenuButton<String>(
        width: 200,
        entries: (choose) => [
          for (final option in options)
            MenuRow(
              label: option,
              checked: option == value,
              onTap: () => choose(option),
            ),
        ],
        onSelected: (choice) {
          if (handler != null && choice != value) send(handler!, choice);
        },
        child: Container(
          height: WsMetrics.rowMenu,
          padding: const .symmetric(horizontal: WsMetrics.space3),
          decoration: BoxDecoration(
            borderRadius: .circular(WsMetrics.radius),
            border: .all(color: ws.borderStrong),
          ),
          child: Row(
            children: [
              Expanded(
                child: Text(
                  value,
                  maxLines: 1,
                  overflow: .ellipsis,
                  style: appType(
                    WsMetrics.fsUi,
                    WsMetrics.lhUi,
                    color: ws.text,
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
      ),
    );
  }
}

class const _Check({
  required final String? label,
  required final bool checked,
  required final int? handler,
  required final AppSend send,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Semantics(
    checked: checked,
    enabled: handler != null,
    child: InkWell(
      onTap: handler == null ? null : () => send(handler!, !checked),
      child: Row(
        mainAxisSize: .min,
        spacing: WsMetrics.space2,
        children: [
          CellCheckbox(checked: checked),
          if (label case final label?)
            Text(
              label,
              style: appType(
                WsMetrics.fsUi,
                WsMetrics.lhUi,
                color: context.ws.text,
              ),
            ),
        ],
      ),
    ),
  );
}
