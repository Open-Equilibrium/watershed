import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:intl/intl.dart';

import '../after_build.dart';
import '../app_locale.dart';
import '../controls.dart';
import 'lookup.dart';
import '../format.dart';
import '../rust/api/database.dart';
import '../rust/third_party/liquid_core.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'address_view.dart';
import 'file_cells.dart';
import 'cell_values.dart';
import 'link_cells.dart';
import 'media_block.dart';
import 'moved_rows.dart' show MovedLinks;
import 'row_id.dart';

BridgeTypedNumber readNumber(
  BridgeNumberFormat? format,
  NumberFormat numbers,
  String typed,
) {
  final symbols = numbers.symbols;
  final (decimal, group) = (symbols.DECIMAL_SEP, symbols.GROUP_SEP);
  final zero = symbols.ZERO_DIGIT.codeUnitAt(0);
  return typedNumber(
    text: .fromCharCodes([
      for (final unit in typed.codeUnits)
        unit >= zero && unit < zero + 10 ? unit - zero + 0x30 : unit,
    ]),
    signs: [...signsOf(format, numbers), ?format?.currency],
    decimal: decimal,
    group: group,
    percent: format?.style == .percent,
  );
}

List<String> signsOf(BridgeNumberFormat? format, NumberFormat numbers) => [
  if (format?.style == .currency) currencySign(format!, numbers) else '',
  if (format?.style == .percent) '%' else '',
];

String numberText(NumberFormat format, double number, {int shift = 0}) {
  if (!number.isFinite) return format.format(number);
  final [mantissa, ...exponent] = number.abs().toString().split('e');
  final [whole, ...fraction] = mantissa.split('.');
  var digits = whole + fraction.join();
  var point =
      whole.length +
      (exponent.isEmpty ? 0 : int.parse(exponent.single)) +
      shift;
  if (point <= 0) {
    digits = '0' * (1 - point) + digits;
    point = 1;
  }
  digits = digits.padRight(point, '0');
  final integer = digits.substring(0, point);
  final decimals = digits.substring(point).replaceFirst(RegExp(r'0+$'), '');
  final zero = format.symbols.ZERO_DIGIT.codeUnitAt(0);
  String local(String digits) =>
      .fromCharCodes(digits.codeUnits.map((unit) => unit - 0x30 + zero));
  final text = [
    if (integer.length <= 18)
      format.format(int.parse(integer))
    else
      local(integer),
    if (decimals.isNotEmpty) ...[format.symbols.DECIMAL_SEP, local(decimals)],
  ].join();
  return number < 0
      ? '${format.negativePrefix}$text${format.negativeSuffix}'
      : text;
}

String typedText(BridgeField field, BridgeCell? cell, NumberFormat numbers) =>
    switch (cell?.kind) {
      .text => cell!.text ?? '',
      .number when field.found && field.format?.style != .plain =>
        fieldNumberText(field.format, numbers, cell!.number),
      .number when field.format?.style == .plain => fieldNumberText(
        field.format,
        numbers,
        cell!.number,
        exact: true,
      ),
      .number => numberText(numbers, cell!.number),
      _ => '',
    };

String fieldNumberText(
  BridgeNumberFormat? format,
  NumberFormat numbers,
  double number, {
  bool computed = false,
  bool exact = false,
  bool bare = false,
}) {
  if (!number.isFinite) return numberText(numbers, number);
  if (computed) {
    number = double.parse(number.toStringAsPrecision(15));
  }
  final style = format?.style ?? .plain;
  final decimals = format?.decimals ?? (style == .currency ? 2 : null);
  final whole = exact || decimals == null;
  final shift = style == .percent ? 2 : 0;
  final rounded = whole
      ? number
      : double.parse(
          (shift == 0 ? number : number * 100).toStringAsFixed(decimals),
        );
  final magnitude = style == .currency && !bare ? rounded.abs() : rounded;
  var text = numberText(numbers, magnitude, shift: whole ? shift : 0);
  if (decimals != null) {
    final point = numbers.symbols.DECIMAL_SEP;
    final have = text.contains(point) ? text.split(point).last.length : 0;
    if (have < decimals) {
      text = '$text${have == 0 ? point : ''}${'0' * (decimals - have)}';
    }
  }
  if (format?.thousands == false) {
    text = text.replaceAll(numbers.symbols.GROUP_SEP, '');
  }
  return switch (style) {
    _ when bare => text,
    .plain => text,
    .percent => '$text%',
    .currency =>
      '${rounded < 0 ? '-' : ''}'
          '${currencySign(format!, numbers)}$text',
  };
}

String currencySign(BridgeNumberFormat format, NumberFormat numbers) =>
    NumberFormat.simpleCurrency(
      locale: numbers.locale,
      name: format.currency,
    ).currencySymbol;

String cellPlainText(
  BridgeField field,
  BridgeCell cell,
  NumberFormat numbers,
  DateFormat days,
) => switch (cell.kind) {
  .text => cell.text ?? '',
  .number => fieldNumberText(
    field.format,
    numbers,
    cell.number,
    computed: field.kind == .formula,
  ),
  .date => dateText(cell.text ?? '', days),
  .select =>
    field.options.where((option) => option.id == cell.text).firstOrNull?.name ??
        '',
  .options => [
    for (final option in field.options)
      if (cell.options.contains(option.id)) option.name,
  ].join(', '),
  .checkbox => cell.checked ? '✓' : '',
  .id => cell.text ?? '',
  _ => '',
};

String numbersLocale(BuildContext context) => intlLocale(
  formatLocale('LC_NUMERIC') ?? Localizations.localeOf(context),
  NumberFormat.localeExists,
);

String daysLocale(BuildContext context) => intlLocale(
  formatLocale('LC_TIME') ?? Localizations.localeOf(context),
  DateFormat.localeExists,
);

String intlLocale(Locale locale, bool Function(String) exists) {
  final Locale(:languageCode, :scriptCode, :countryCode) = locale;
  return [
        locale.toString(),
        if (scriptCode != null) '${languageCode}_$scriptCode',
        if (countryCode != null) '${languageCode}_$countryCode',
        languageCode,
      ].where(exists).firstOrNull ??
      'en_US';
}

Widget _editTime(String value, DateFormat days) {
  final time = DateTime.parse(value.split('[').first);
  final when = switch (calendarDay(DateTime.now()) - calendarDay(time)) {
    0 => formatClock(time),
    1 => 'yesterday ${formatClock(time)}',
    _ => days.format(time),
  };
  return Tooltip(
    message: '${days.format(time)} ${formatClock(time)}',
    child: cellText(when),
  );
}

Widget _dateCell(String value, DateFormat days) {
  final child = cellText(dateText(value, days));
  if (!value.contains('[')) return child;
  final here = localMinute(value: value);
  if (here == null || value.startsWith(here)) return child;
  final at = DateTime.parse(here);
  return Tooltip(
    message:
        '${days.format(at)} ${formatClock(at)} in ${zonePlace(deviceZone())}',
    child: child,
  );
}

Widget cellText(String text, {TextStyle? style}) => OneLine(text, style);

class const CellButton({
  super.key,
  required final String label,
  required final VoidCallback onPressed,
  final IconData icon = LucideIcons.mousePointerClick,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return InkButton(
      borderRadius: .circular(WsMetrics.radius),
      onTap: onPressed,
      child: Container(
        height: 22,
        padding: const .symmetric(horizontal: WsMetrics.space2),
        decoration: roundedBox(null, border: ws.borderStrong),
        child: Row(
          mainAxisSize: .min,
          children: [
            Icon(icon, size: 12, color: ws.textMuted),
            const SizedBox(width: WsMetrics.space1),
            Flexible(
              child: cellText(
                label.isEmpty ? 'Button' : label,
                style: compactStyle(ws.textMuted),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class const NumberLabel(
  final String value, {
  super.key,
  final TextSpan? prefix,
  final TextStyle? style,
}) extends StatefulWidget {
  @override
  State<NumberLabel> createState() => _NumberLabelState();
}

class _NumberLabelState() extends State<NumberLabel> {
  bool _tooltip = false;

  void _shortened() => afterBuild(() => setState(() => _tooltip = true));

  @override
  Widget build(BuildContext context) {
    final NumberLabel(:value, :prefix, :style) = widget;
    final digits = (style ?? const TextStyle()).copyWith(
      fontFeatures: const [.tabularFigures()],
    );
    final span = TextSpan(
      children: [
        ?prefix,
        TextSpan(text: value, style: digits),
      ],
    );
    final full = span.toPlainText();
    Widget shorter(String shown) {
      final label = Text(
        shown,
        semanticsLabel: full,
        style: digits,
        softWrap: false,
        overflow: .clip,
      );
      return _tooltip
          ? Tooltip(message: full, excludeFromSemantics: true, child: label)
          : label;
    }

    return _NumberChoices(
      shortened: _tooltip ? null : _shortened,
      children: [
        Text.rich(span, softWrap: false),
        if (prefix != null) shorter(value),
        shorter('###'),
      ],
    );
  }
}

class const _NumberChoices({
  required final VoidCallback? shortened,
  required super.children,
}) extends MultiChildRenderObjectWidget {
  @override
  _RenderNumber createRenderObject(BuildContext context) =>
      _RenderNumber(shortened);

  @override
  void updateRenderObject(BuildContext context, _RenderNumber renderObject) {
    renderObject.shortened = shortened;
  }

  @override
  MultiChildRenderObjectElement createElement() => _NumberElement(this);
}

class _NumberElement(super.widget) extends MultiChildRenderObjectElement {
  @override
  void debugVisitOnstageChildren(ElementVisitor visitor) {
    visitor(children.elementAt((renderObject as _RenderNumber).index));
  }
}

class _RenderNumber(var VoidCallback? shortened) extends RenderIndexedStack {
  this : super(alignment: Alignment.centerLeft);

  int _shown = 0;

  @override
  int get index => _shown;

  @override
  void performLayout() {
    var choice = firstChild!;
    _shown = 0;
    while (choice != lastChild) {
      choice.layout(const BoxConstraints(), parentUsesSize: true);
      if (choice.size.width <= constraints.maxWidth) break;
      choice = childAfter(choice)!;
      _shown++;
    }
    if (choice == lastChild) {
      choice.layout(constraints.loosen(), parentUsesSize: true);
    }
    size = constraints.constrain(choice.size);
    if (_shown > 0) shortened?.call();
  }
}

class const CellView({
  final BridgeRow? row,
  super.key,
  required final BridgeCell? cell,
  required final FieldKind kind,
  required final Map<String, BridgeOption> options,
  required final NumberFormat numbers,
  required final DateFormat days,
  final List<PendingUpload> uploading = const [],
  final BridgeNumberFormat? format,
  final AddressKind? address,
  final ValueChanged<String>? onLink,
  final MovedLinks? moved,
  final bool wrap = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final cell = this.cell;
    final via = switch (kind) {
      .createdBy => row?.createdVia,
      .editedBy => row?.editedVia,
      _ => null,
    };
    return switch (cell?.kind) {
      null ||
      .empty when kind == .checkbox => const CellCheckbox(checked: false),
      null || .empty when uploading.isNotEmpty => FileChips(
        const [],
        uploading: uploading,
      ),
      .empty when kind.fromHistory => Container(
        height: 10,
        width: 74,
        decoration: roundedBox(context.ws.subtle),
      ),
      null when kind.fromHistory => cellText('—'),
      null || .empty => const SizedBox.shrink(),
      .date when kind.fromHistory => _editTime(cell!.text!, days),
      .text when via != null => Tooltip(
        message: switch (via) {
          'agent' => '${cell!.text}, working for you',
          'automation' => 'Automation · ${cell!.text}',
          'app' => '${cell!.text}, used by you',
          _ => 'Imported by you',
        },
        child: cellText(cell!.text!),
      ),
      .text => switch (addressOf(address, cell!.text)) {
        final opened? => AddressView(text: cell.text!, address: opened),
        null => cellText(cell.text ?? ''),
      },
      .links => LinkChips(links: cell!.links, onOpen: onLink, moved: moved),
      .number => NumberLabel(
        fieldNumberText(
          format,
          numbers,
          cell!.number,
          computed: kind == .formula,
        ),
      ),
      .select => switch (options[cell!.text]) {
        final option? => OptionTag(option),
        null => const SizedBox.shrink(),
      },
      .options => OptionTags([
        for (final id in heldValues(cell)) ?options[id],
      ], wrap: wrap),
      .date => _dateCell(cell!.text ?? '', days),
      .checkbox => CellCheckbox(checked: cell!.checked),
      .agent => cellText(cell!.worker?.agent?.name ?? 'Thread'),
      .files => FileChips(cell!.files, uploading: uploading),
      .id => RowIdView(cell!),
    };
  }
}

class const OptionTag(final BridgeOption option, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final colors = [
      ws.tag0,
      ws.tag1,
      ws.tag2,
      ws.tag3,
      ws.tag4,
      ws.tag5,
      ws.tag6,
      ws.tag7,
      ws.tag8,
      ws.tag9,
    ];
    return Container(
      padding: const .symmetric(horizontal: WsMetrics.space2),
      decoration: roundedBox(colors[option.color % colors.length]),
      child: OneLine(
        option.name,
        TextStyle(
          fontSize: WsMetrics.fsCompact,
          height: WsMetrics.lhCompact / WsMetrics.fsCompact,
          color: ws.tagText,
        ),
      ),
    );
  }
}

class const OptionTags(
  final List<BridgeOption> options, {
  super.key,
  final bool wrap = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final tags = [for (final option in options) OptionTag(option)];
    return wrap
        ? Wrap(
            spacing: WsMetrics.space1,
            runSpacing: WsMetrics.space1,
            children: tags,
          )
        : SingleChildScrollView(
            scrollDirection: .horizontal,
            physics: const NeverScrollableScrollPhysics(),
            child: Row(
              mainAxisSize: .min,
              spacing: WsMetrics.space1,
              children: tags,
            ),
          );
  }
}

class const CellCheckbox({super.key, required final bool checked})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      checked: checked,
      child: Container(
        width: 14,
        height: 14,
        decoration: roundedBox(
          checked ? ws.accent : null,
          border: checked ? null : ws.borderStrong,
          width: 1.5,
        ),
        child: checked
            ? Icon(LucideIcons.check, size: 10, color: ws.onAccent)
            : null,
      ),
    );
  }
}
