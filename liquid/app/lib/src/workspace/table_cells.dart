import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import '../rust/api/database.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'file_cells.dart';
import 'cell_values.dart';
import 'link_cells.dart';
import 'media_block.dart';

String numberText(NumberFormat format, double number) {
  if (!number.isFinite) return format.format(number);
  final [mantissa, ...exponent] = number.abs().toString().split('e');
  final [whole, ...fraction] = mantissa.split('.');
  var digits = whole + fraction.join();
  var point =
      whole.length + (exponent.isEmpty ? 0 : int.parse(exponent.single));
  if (point <= 0) {
    digits = '0' * (1 - point) + digits;
    point = 1;
  }
  digits = digits.padRight(point, '0');
  final integer = digits.substring(0, point);
  final decimals = digits.substring(point).replaceFirst(RegExp(r'0+$'), '');
  final zero = format.symbols.ZERO_DIGIT.codeUnitAt(0);
  String local(String digits) =>
      String.fromCharCodes(digits.codeUnits.map((unit) => unit - 0x30 + zero));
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

String fieldNumberText(
  BridgeNumberFormat? format,
  NumberFormat numbers,
  double number,
) {
  if (!number.isFinite) return numberText(numbers, number);
  final style = format?.style ?? BridgeNumberStyle.plain;
  final decimals =
      format?.decimals ?? (style == BridgeNumberStyle.currency ? 2 : null);
  final scaled = style == BridgeNumberStyle.percent ? number * 100 : number;
  final rounded = decimals == null
      ? scaled
      : double.parse(scaled.toStringAsFixed(decimals));
  final magnitude = style == BridgeNumberStyle.currency
      ? rounded.abs()
      : rounded;
  var text = numberText(numbers, magnitude);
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
    BridgeNumberStyle.plain => text,
    BridgeNumberStyle.percent => '$text%',
    BridgeNumberStyle.currency =>
      '${rounded < 0 ? '-' : ''}'
          '${NumberFormat.simpleCurrency(locale: numbers.locale, name: format!.currency).currencySymbol}$text',
  };
}

String cellPlainText(
  BridgeField field,
  BridgeCell cell,
  NumberFormat numbers,
  DateFormat days,
) => switch (cell.kind) {
  BridgeCellKind.text => cell.text ?? '',
  BridgeCellKind.number => fieldNumberText(field.format, numbers, cell.number),
  BridgeCellKind.date => switch (DateTime.tryParse(cell.text ?? '')) {
    final day? => days.format(day),
    null => cell.text ?? '',
  },
  BridgeCellKind.select =>
    field.options.where((option) => option.id == cell.text).firstOrNull?.name ??
        '',
  BridgeCellKind.options => [
    for (final option in field.options)
      if (cell.options.contains(option.id)) option.name,
  ].join(', '),
  BridgeCellKind.checkbox => cell.checked ? '✓' : '',
  _ => '',
};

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

Widget cellText(String text, {TextStyle? style}) =>
    Text(text, maxLines: 1, overflow: TextOverflow.ellipsis, style: style);

class CellButton extends StatelessWidget {
  const CellButton({super.key, required this.label, required this.onPressed});

  final String label;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return InkWell(
      borderRadius: BorderRadius.circular(WsMetrics.radius),
      onTap: onPressed,
      child: Container(
        height: 22,
        padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
        decoration: roundedBox(null, border: ws.borderStrong),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(LucideIcons.mousePointerClick, size: 12, color: ws.textMuted),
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

class CellView extends StatelessWidget {
  const CellView({
    super.key,
    required this.cell,
    required this.kind,
    required this.options,
    required this.numbers,
    required this.days,
    this.uploading = const [],
    this.format,
    this.onLink,
    this.wrap = false,
  });

  final BridgeCell? cell;

  final BridgeFieldKind kind;

  final Map<String, BridgeOption> options;
  final NumberFormat numbers;
  final DateFormat days;
  final List<PendingUpload> uploading;
  final BridgeNumberFormat? format;
  final ValueChanged<String>? onLink;
  final bool wrap;

  @override
  Widget build(BuildContext context) {
    final cell = this.cell;
    return switch (cell?.kind) {
      null || BridgeCellKind.empty when kind == BridgeFieldKind.checkbox =>
        const CellCheckbox(checked: false),
      null || BridgeCellKind.empty when uploading.isNotEmpty => FileChips(
        const [],
        uploading: uploading,
      ),
      null || BridgeCellKind.empty => const SizedBox.shrink(),
      BridgeCellKind.text => cellText(cell!.text ?? ''),
      BridgeCellKind.links => LinkChips(links: cell!.links, onOpen: onLink),
      BridgeCellKind.number => cellText(
        fieldNumberText(format, numbers, cell!.number),
        style: const TextStyle(fontFeatures: [FontFeature.tabularFigures()]),
      ),
      BridgeCellKind.select => switch (options[cell!.text]) {
        final option? => OptionTag(option),
        null => const SizedBox.shrink(),
      },
      BridgeCellKind.options => OptionTags([
        for (final id in heldValues(cell)) ?options[id],
      ], wrap: wrap),
      BridgeCellKind.date => cellText(switch (DateTime.tryParse(
        cell!.text ?? '',
      )) {
        final day? => days.format(day),
        null => cell.text ?? '',
      }),
      BridgeCellKind.checkbox => CellCheckbox(checked: cell!.checked),
      BridgeCellKind.files => FileChips(cell!.files, uploading: uploading),
    };
  }
}

class OptionTag extends StatelessWidget {
  const OptionTag(this.option, {super.key});

  final BridgeOption option;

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
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
      decoration: roundedBox(colors[option.color % colors.length]),
      child: Text(
        option.name,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: TextStyle(
          fontSize: WsMetrics.fsCompact,
          height: WsMetrics.lhCompact / WsMetrics.fsCompact,
          color: ws.tagText,
        ),
      ),
    );
  }
}

class OptionTags extends StatelessWidget {
  const OptionTags(this.options, {super.key, this.wrap = false});

  final List<BridgeOption> options;
  final bool wrap;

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
            scrollDirection: Axis.horizontal,
            physics: const NeverScrollableScrollPhysics(),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              spacing: WsMetrics.space1,
              children: tags,
            ),
          );
  }
}

class CellCheckbox extends StatelessWidget {
  const CellCheckbox({super.key, required this.checked});

  final bool checked;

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
