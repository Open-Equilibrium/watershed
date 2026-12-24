import 'package:flutter/material.dart';

import '../rust/api/database.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';

const addableFields = [
  BridgeFieldKind.text,
  BridgeFieldKind.number,
  BridgeFieldKind.select,
  BridgeFieldKind.date,
  BridgeFieldKind.checkbox,
  BridgeFieldKind.file,
  BridgeFieldKind.formula,
  BridgeFieldKind.button,
  BridgeFieldKind.link,
];

String fieldKindName(BridgeFieldKind kind) => switch (kind) {
  .text => 'Text',
  .number => 'Number',
  .select => 'Select',
  .date => 'Date',
  .checkbox => 'Checkbox',
  .file => 'File',
  .formula => 'Formula',
  .button => 'Button',
  .link => 'Link',
  .agent => 'Agent',
  .id => 'ID',
};

IconData fieldKindIcon(BridgeFieldKind kind) => switch (kind) {
  .text => LucideIcons.text,
  .number => LucideIcons.hash,
  .select => LucideIcons.circleChevronDown,
  .date => LucideIcons.calendar,
  .checkbox => LucideIcons.squareCheck,
  .file => LucideIcons.paperclip,
  .formula => LucideIcons.functionSquare,
  .link => LucideIcons.link,
  .button => LucideIcons.mousePointerClick,
  .agent => LucideIcons.bot,
  .id => LucideIcons.barcode,
};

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
