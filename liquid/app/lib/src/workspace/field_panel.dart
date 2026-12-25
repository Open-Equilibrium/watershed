import 'package:flutter/material.dart';

import '../rust/api/database.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';

enum ShownKind(
  final String label,
  final IconData icon,
  final BridgeFieldKind kind, [
  final BridgeAddressKind? address,
]) {
  text('Text', LucideIcons.text, .text),
  number('Number', LucideIcons.hash, .number),
  select('Select', LucideIcons.circleChevronDown, .select),
  date('Date', LucideIcons.calendar, .date),
  checkbox('Checkbox', LucideIcons.squareCheck, .checkbox),
  url('URL', LucideIcons.globe, .text, .url),
  email('Email', LucideIcons.mail, .text, .email),
  phone('Phone', LucideIcons.phone, .text, .phone),
  file('File', LucideIcons.paperclip, .file),
  formula('Formula', LucideIcons.functionSquare, .formula),
  button('Button', LucideIcons.mousePointerClick, .button),
  link('Link', LucideIcons.link, .link),
  agent('Agent', LucideIcons.bot, .agent),
  id('ID', LucideIcons.barcode, .id);

  static ShownKind of(BridgeFieldKind kind, [BridgeAddressKind? address]) =>
      values.firstWhere(
        (shown) => shown.kind == kind && shown.address == address,
      );

  static final addable = [
    for (final kind in values)
      if (kind != agent && kind != id) kind,
  ];

  static final convertible = [
    for (final kind in values)
      if (const [text, number, select, date, checkbox].contains(kind) ||
          kind.address != null)
        kind,
  ];

  bool get converts => convertible.contains(this);
}

extension ShownField on BridgeField {
  ShownKind get shown => .of(kind, address);
}

class const AddField({super.key, required final VoidCallback onTap})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Semantics(
    button: true,
    label: 'Add field',
    child: GestureDetector(
      key: const Key('add field'),
      behavior: .opaque,
      onTap: onTap,
      child: Center(
        child: Icon(LucideIcons.plus, size: 14, color: context.ws.textMuted),
      ),
    ),
  );
}
