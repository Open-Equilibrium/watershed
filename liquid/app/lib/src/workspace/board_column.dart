import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../finishing.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../text.dart' show OwnsText;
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
import 'total_menu.dart';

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
  required final List<BridgeFieldTotal> totals,
  required final void Function(BridgeField field, BridgeTotal? total) onTotal,
  required final Widget Function(BridgeField field, VoidCallback onDone)
  formula,
}) extends StatefulWidget {
  @override
  State<ColumnHead> createState() => _ColumnHeadState();
}

class _ColumnHeadState() extends State<ColumnHead> with TabName<ColumnHead> {
  bool _hovered = false;
  BridgeField? _totalled;
  BridgeField? _formula;

  @override
  Finishing get finishing => widget.data.views.state.finishing;

  BridgeTotal? _totalOf(BridgeField field) => widget.totals
      .where((total) => total.field == field.id)
      .firstOrNull
      ?.total;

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

  Widget _totalMenu(BridgeField field, VoidCallback close) => TotalMenu(
    heading: field.name,
    numeric: numericField(field),
    formula: widget.data is! JoinedData,
    chosen: _totalOf(field),
    onPick: (total) {
      close();
      if (total == .formula) {
        setState(() => _formula = field);
      } else {
        widget.onTotal(field, total);
      }
    },
  );

  Widget _total(BridgeField field) {
    if (_formula?.id == field.id) {
      return widget.formula(field, () => setState(() => _formula = null));
    }
    final ws = context.ws;
    final total = _totalOf(field)!;
    final value = widget.group.totals
        .where((value) => value.field == field.id)
        .firstOrNull;
    final text = totalText(
      field,
      total,
      value,
      widget.data.numbers,
      mixesCurrencies: switch (widget.data) {
        final JoinedData joined => joined.mixesCurrencies(field.id),
        _ => false,
      },
    );
    final name = total == .sum
        ? field.name
        : '${totalName(total)} ${field.name}';
    return Text.rich(
      key: ValueKey('column total ${field.id}'),
      TextSpan(
        children: [
          TextSpan(text: '$name ', style: smallStyle(ws.textFaint)),
          TextSpan(
            text: text.isEmpty ? '–' : text,
            style: compactStyle(
              ws.text,
              WsMetrics.fwSemibold,
            ).copyWith(fontFeatures: const [.tabularFigures()]),
          ),
        ],
      ),
      maxLines: 1,
      overflow: .ellipsis,
    );
  }

  Widget _menu(VoidCallback close) => queryMenu([
    if (_option case final option?)
      queryChoice(
        close,
        LucideIcons.pencil,
        'Rename',
        () => startRename(option.id),
      ),
    queryChoice(close, LucideIcons.eyeOff, 'Hide column', widget.onHide),
    const MenuDivider(),
    MenuRow.submenu(
      icon: LucideIcons.sigma,
      label: 'Calculate',
      submenu: [
        for (final field in widget.data.database.fields.where(calculable))
          MenuRow(
            label: field.name,
            detail: switch (_totalOf(field)) {
              final total? => totalName(total),
              null => null,
            },
            onTap: () => setState(() => _totalled = field),
          ),
      ],
    ),
    const MenuDivider(),
    MenuWidget(
      LimitField(limit: widget.limit, onLimit: widget.onLimit, onClose: close),
    ),
  ]);

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final option = _option;
    final head = SizedBox(
      height: 28,
      child: Row(
        children: [
          Expanded(
            child: Row(
              children: [
                Flexible(
                  child: option == null || renaming == null
                      ? GroupLabel(
                          field: widget.field,
                          value: widget.group.value,
                          days: widget.data.dayFormat,
                          numbers: widget.data.numbers,
                          unit: widget.unit,
                        )
                      : nameEditor(
                          const Key('column name'),
                          option.id,
                          option.name,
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
              onTap: () {
                setState(() => _totalled = null);
                toggle();
              },
            ),
            menu: (close) => switch (_totalled) {
              final field? => _totalMenu(field, close),
              null => _menu(close),
            },
          ),
        ],
      ),
    );
    final totals = [
      for (final field in widget.data.database.fields)
        if (_totalOf(field) != null || field.id == _formula?.id) field,
    ];
    return MouseRegion(
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: Column(
        crossAxisAlignment: .start,
        mainAxisSize: .min,
        children: [
          head,
          for (final field in totals)
            Padding(
              padding: const .only(bottom: WsMetrics.space1),
              child: _total(field),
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
  Widget build(BuildContext context) => InkButton(
    key: const Key('board column menu'),
    label: 'Column menu',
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

class _LimitFieldState() extends State<LimitField> with OwnsText {
  @override
  late final input = TextEditingController(text: widget.limit?.toString());

  void _save() {
    final typed = int.tryParse(input.text) ?? 0;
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
                  controller: input,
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
  required final Widget Function(
    BridgeGroup group,
    Widget Function(bool over, String? refused) shown,
  )
  target,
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
            KeyedSubtree(
              key: ValueKey('hidden column ${groupKey(group.value)}'),
              child: target(
                group,
                (over, refused) => HiddenGroup(
                  field: field,
                  group: group,
                  days: data.dayFormat,
                  numbers: data.numbers,
                  unit: unit,
                  tooltip: 'Show column',
                  onShow: () => onShow(group.value),
                  over: over,
                  refused: refused,
                ),
              ),
            ),
        ],
      ),
    );
  }
}
