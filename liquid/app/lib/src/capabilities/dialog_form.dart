import 'package:flutter/material.dart';

import '../controls.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../agent/key_pastes.dart';

class DialogLabel extends StatelessWidget {
  const DialogLabel(this.text, {super.key});

  final String text;

  @override
  Widget build(BuildContext context) =>
      Text(text, style: compactStyle(context.ws.text, WsMetrics.fwMedium));
}

class DialogField extends StatelessWidget {
  const DialogField({
    super.key,
    required this.label,
    required this.controller,
    this.hint,
    this.problem = false,
    this.placeholder,
    this.lines = 1,
    this.autofocus = false,
    this.code = false,
    this.prefix,
  });

  final String label;
  final TextEditingController controller;
  final String? hint;
  final bool problem;
  final String? placeholder;
  final int lines;
  final bool autofocus;
  final bool code;
  final String? prefix;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    spacing: WsMetrics.space2,
    children: [
      DialogLabel(label),
      WithoutKeys(
        builder: (keys) => TextField(
          key: Key('$label field'),
          controller: controller,
          autofocus: autofocus,
          minLines: lines,
          maxLines: lines,
          style: code ? codeStyle(context) : null,
          decoration: InputDecoration(
            isDense: true,
            hintText: placeholder,
            prefixText: prefix,
          ),
          inputFormatters: [keys],
          contextMenuBuilder: keys.menu,
        ),
      ),
      if (hint case final hint?)
        Text(
          hint,
          style: DangerDialog.text(context)
              .copyWith(color: problem ? context.ws.danger : null),
        ),
    ],
  );
}

class DialogForm extends StatefulWidget {
  const DialogForm({super.key, required this.fields, required this.build});

  final List<TextEditingController> fields;
  final Widget Function(BuildContext context, VoidCallback changed) build;

  @override
  State<DialogForm> createState() => _DialogFormState();
}

class _DialogFormState extends State<DialogForm> {
  late final _fields = Listenable.merge(widget.fields);

  @override
  void initState() {
    super.initState();
    _fields.addListener(_changed);
  }

  @override
  void dispose() {
    _fields.removeListener(_changed);
    for (final field in widget.fields) {
      field.dispose();
    }
    super.dispose();
  }

  void _changed() => setState(() {});

  @override
  Widget build(BuildContext context) => widget.build(context, _changed);
}

String? takenName(String typed, Iterable<String> names, String word) {
  final wanted = typed.trim().toLowerCase();
  return names.any((name) => name.toLowerCase() == wanted)
      ? 'Another $word has that name.'
      : null;
}

Future<String?> nameAsked(
  BuildContext context, {
  required String title,
  required String action,
  String label = 'Name',
  String before = '',
  String? hint,
  String? Function(String typed)? problem,
}) async {
  final name = TextEditingController(text: before)
    ..selection = TextSelection(baseOffset: 0, extentOffset: before.length);
  final given = await showDialog<String>(
    context: context,
    builder: (_) => DialogForm(
      fields: [name],
      build: (context, _) {
        final typed = name.text.trim();
        final wrong = problem?.call(typed);
        return ActionDialog(
          title: title,
          actions: [
            PrimaryButton(
              label: action,
              onPressed: typed.isEmpty || wrong != null
                  ? null
                  : () => Navigator.of(context).pop(name.text.trim()),
              disabledReason: wrong ?? 'Give it a name',
            ),
          ],
          children: [
            DialogField(
              label: label,
              controller: name,
              autofocus: true,
              hint: wrong ?? hint,
              problem: wrong != null,
            ),
          ],
        );
      },
    ),
  );
  return given == before ? null : given;
}

Future<bool> deletionConfirmed(
  BuildContext context, {
  required String title,
  required List<String> lines,
}) async {
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (context) => DangerDialog(
      title: title,
      action: 'Delete',
      children: [
        Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            for (final line in lines)
              Text(line, style: DangerDialog.text(context)),
          ],
        ),
      ],
    ),
  );
  return confirmed == true;
}
