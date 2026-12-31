import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/database.dart';
import '../rust/third_party/liquid_core.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';

enum ShownKind(
  final String label,
  final IconData icon,
  final FieldKind kind, [
  final AddressKind? address,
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
  id('ID', LucideIcons.barcode, .id),
  createdTime('Created time', LucideIcons.clock, .createdTime),
  createdBy('Created by', LucideIcons.user, .createdBy),
  editedTime('Last edited time', LucideIcons.clock, .editedTime),
  editedBy('Last edited by', LucideIcons.user, .editedBy);

  static ShownKind of(FieldKind kind, [AddressKind? address]) => values
      .firstWhere((shown) => shown.kind == kind && shown.address == address);

  static final addable = [
    for (final kind in values)
      if (kind.index < agent.index) kind,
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
  Widget build(BuildContext context) => TapButton(
    key: const Key('add field'),
    label: 'Add field',
    onTap: onTap,
    child: Center(
      child: Icon(LucideIcons.plus, size: 14, color: context.ws.textMuted),
    ),
  );
}
