import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../menu.dart';
import '../rust/api/database.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'cell_values.dart';
import 'choice_anchor.dart';
import 'joined_data.dart';
import 'lookup.dart';
import 'tab_name.dart';
import 'table_data.dart';
import 'table_groups.dart';
import 'table_query.dart';
import 'table_view_parts.dart' show touchFirst;

const mostRowsOfALimit = 100000;

class const ColumnHead({
  super.key,
  required final TableData data,
  required final BridgeField field,
  required final BridgeGroupUnit unit,
  required final BridgeGroup group,
  required final int counted,
  required final int? limit,
  required final ValueListenable<String?> entered,
  required final VoidCallback onHide,
  required final ValueChanged<int?> onLimit,
}) extends StatefulWidget {
  @override
  State<ColumnHead> createState() => _ColumnHeadState();
}

class _ColumnHeadState() extends State<ColumnHead> with TabName<ColumnHead> {
  bool _hovered = false;

  @override
  String get focusLabel => 'Column name';

  BridgeOption? get _option =>
      widget.data is JoinedData || widget.group.value.kind != .select
      ? null
      : widget.field.options.byId(widget.group.value.text);

  @override
  void rename(String id, String name) {
    final option = _option;
    if (option == null || option.name == name) return;
    widget.data
        .write(
          widget.data.change(
            .setOption,
            field: widget.field.id,
            option: option.id,
            text: name,
            color: option.color,
          ),
        )
        .ignore();
  }

  Widget _count(BuildContext context, String? entered) {
    final ws = context.ws;
    final numbers = widget.data.numbers;
    final limit = widget.limit;
    if (limit == null) {
      return Text(
        numbers.format(widget.group.count),
        style: compactStyle(ws.textFaint),
      );
    }
    final count =
        widget.counted + (entered == groupKey(widget.group.value) ? 1 : 0);
    final text = '${numbers.format(count)} / ${numbers.format(limit)}';
    if (count <= limit) return Text(text, style: compactStyle(ws.textFaint));
    return Tooltip(
      message: 'Over the limit',
      child: Row(
        mainAxisSize: .min,
        children: [
          Icon(LucideIcons.triangleAlert, size: 14, color: ws.warning),
          const SizedBox(width: WsMetrics.space1),
          Text(text, style: compactStyle(ws.warning, WsMetrics.fwSemibold)),
        ],
      ),
    );
  }

  Widget _menu(VoidCallback close) => queryMenu([
    if (_option case final option?)
      queryChoice(
        close,
        LucideIcons.pencil,
        'Rename',
        () => startRename(option.id, option.name),
      ),
    queryChoice(close, LucideIcons.eyeOff, 'Hide column', widget.onHide),
    const MenuDivider(),
    MenuWidget(
      LimitField(limit: widget.limit, onLimit: widget.onLimit, onClose: close),
    ),
  ]);

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return MouseRegion(
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: Row(
        children: [
          Expanded(
            child: Row(
              children: [
                Flexible(
                  child: renaming == null
                      ? GroupLabel(
                          field: widget.field,
                          value: widget.group.value,
                          days: widget.data.dayFormat,
                          numbers: widget.data.numbers,
                          unit: widget.unit,
                        )
                      : nameEditor(
                          const Key('column name'),
                          compactStyle(ws.text),
                        ),
                ),
                const SizedBox(width: WsMetrics.space2),
                ValueListenableBuilder(
                  valueListenable: widget.entered,
                  builder: (context, entered, _) => _count(context, entered),
                ),
              ],
            ),
          ),
          QueryAnchor(
            anchor: (toggle, open) => _HeadButton(
              shown: _hovered || open || touchFirst,
              onTap: toggle,
            ),
            menu: _menu,
          ),
        ],
      ),
    );
  }
}

class const _HeadButton({
  required final bool shown,
  required final VoidCallback onTap,
}) extends StatefulWidget {
  @override
  State<_HeadButton> createState() => _HeadButtonState();
}

class _HeadButtonState() extends State<_HeadButton> {
  bool _focused = false;

  @override
  Widget build(BuildContext context) => Semantics(
    button: true,
    label: 'Column menu',
    child: InkWell(
      key: const Key('board column menu'),
      borderRadius: .circular(WsMetrics.radius),
      onFocusChange: (focused) => setState(() => _focused = focused),
      onTap: widget.onTap,
      child: SizedBox.square(
        dimension: 24,
        child: Icon(
          LucideIcons.ellipsis,
          size: 14,
          color: widget.shown || _focused
              ? context.ws.textMuted
              : const Color(0x00000000),
        ),
      ),
    ),
  );
}

class const LimitField({
  super.key,
  required final int? limit,
  required final ValueChanged<int?> onLimit,
  required final VoidCallback onClose,
}) extends StatefulWidget {
  @override
  State<LimitField> createState() => _LimitFieldState();
}

class _LimitFieldState() extends State<LimitField> {
  late final _text = TextEditingController(text: widget.limit?.toString());

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  void _save() {
    final typed = int.tryParse(_text.text) ?? 0;
    final limit = typed == 0 ? null : typed.clamp(1, mostRowsOfALimit);
    if (limit != widget.limit) widget.onLimit(limit);
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Padding(
      padding: const .symmetric(
        horizontal: WsMetrics.space3,
        vertical: WsMetrics.space1,
      ),
      child: Column(
        crossAxisAlignment: .start,
        children: [
          Row(
            children: [
              Expanded(child: Text('Limit', style: uiStyle(ws.text))),
              Container(
                width: 56,
                height: 26,
                alignment: .center,
                padding: const .symmetric(horizontal: WsMetrics.space2),
                decoration: roundedBox(ws.surface, border: ws.borderStrong),
                child: TextField(
                  key: const Key('column limit'),
                  controller: _text,
                  keyboardType: .number,
                  inputFormatters: [
                    FilteringTextInputFormatter.digitsOnly,
                    LengthLimitingTextInputFormatter(6),
                  ],
                  onSubmitted: (_) {
                    _save();
                    widget.onClose();
                  },
                  onTapOutside: (_) => _save(),
                  style: uiStyle(ws.text),
                  decoration: const .collapsed(hintText: ''),
                ),
              ),
            ],
          ),
          const SizedBox(height: WsMetrics.space2),
          Text(
            'Rows this Board should have here at most. Empty means no limit.',
            style: compactStyle(ws.textMuted),
          ),
        ],
      ),
    );
  }
}

class const HiddenColumns({
  super.key,
  required final TableData data,
  required final BridgeField field,
  required final BridgeGroupUnit unit,
  required final List<BridgeGroup> groups,
  required final ValueChanged<BridgeCell> onShow,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return SizedBox(
      width: 160,
      child: Column(
        crossAxisAlignment: .start,
        mainAxisSize: .min,
        children: [
          SizedBox(
            height: 28,
            child: Align(
              alignment: .centerLeft,
              child: Text('Hidden', style: compactStyle(ws.textFaint)),
            ),
          ),
          for (final group in groups)
            Tooltip(
              message: 'Show column',
              child: InkWell(
                key: ValueKey('hidden column ${groupKey(group.value)}'),
                borderRadius: .circular(WsMetrics.radius),
                onTap: () => onShow(group.value),
                child: SizedBox(
                  height: 28,
                  child: Row(
                    children: [
                      Icon(LucideIcons.eyeOff, size: 14, color: ws.textFaint),
                      const SizedBox(width: WsMetrics.space2),
                      Flexible(
                        child: GroupLabel(
                          field: field,
                          value: group.value,
                          days: data.dayFormat,
                          numbers: data.numbers,
                          unit: unit,
                        ),
                      ),
                      const SizedBox(width: WsMetrics.space2),
                      Text(
                        data.numbers.format(group.count),
                        style: compactStyle(ws.textFaint),
                      ),
                    ],
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }
}
