import 'dart:async';

import 'package:flutter/material.dart';

import 'controls.dart';
import 'owned_subtree.dart';
import 'owns.dart';
import 'pasted_keys/key_pastes.dart';
import 'text.dart';
import 'theme/theme.dart';
import 'theme/tokens.g.dart';
import 'waits.dart';

class const DialogLabel(final String text, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) =>
      Text(text, style: compactStyle(context.ws.text, WsMetrics.fwMedium));
}

class const DialogField({
  super.key,
  required final String label,
  required final TextEditingController controller,
  final String? hint,
  final bool problem = false,
  final String? placeholder,
  final int lines = 1,
  final int? maxLines,
  final bool autofocus = false,
  final bool enabled = true,
  final VoidCallback? submit,
  final bool code = false,
  final String? prefix,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: .stretch,
    spacing: WsMetrics.space2,
    children: [
      DialogLabel(label),
      WithoutKeys(
        builder: (keys) => Semantics(
          label: label,
          child: TextField(
            key: Key('$label field'),
            controller: controller,
            autofocus: autofocus,
            enabled: enabled,
            onSubmitted: submit == null ? null : (_) => submit!(),
            minLines: lines,
            maxLines: maxLines ?? lines,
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

class const FormDialog<R>({
  super.key,
  required final String title,
  required final String action,
  final String? doing,
  final String wait = 'Wait until it is done',
  final List<ChangeNotifier> fields = const [],
  final String? Function()? missing,
  final String? Function()? wrong,
  required final Future<R> Function() send,
  final String Function(Object error)? failed,
  final void Function(Object error)? unseen,
  final List<Widget> Function(BuildContext context)? others,
  required final List<Widget> Function(
    BuildContext context,
    FormDialogState form,
  )
  children,
}) extends StatefulWidget {
  @override
  State<FormDialog<R>> createState() => FormDialogState();
}

class FormDialogState<R>() extends State<FormDialog<R>> with Waits, Owns {
  @override
  void initState() {
    super.initState();
    for (final field in widget.fields) {
      own(field);
      listen(field, changed);
    }
  }

  void changed() => setState(() => problem = null);

  void submit() => unawaited(_submit());

  Future<void> _submit() async {
    if (waiting || widget.missing?.call() != null) return;
    if (widget.wrong?.call() case final wrong?) {
      return setState(() => problem = wrong);
    }
    late final R sent;
    final done = await waitFor(
      () async => sent = await widget.send(),
      failed: widget.failed,
      unseen: widget.unseen,
    );
    if (done && mounted) Navigator.of(context).pop(sent);
  }

  @override
  Widget build(BuildContext context) {
    final missing = waiting ? widget.wait : widget.missing?.call();
    final label = waiting ? widget.doing ?? widget.action : widget.action;
    final onPressed = missing == null ? submit : null;
    return ActionDialog(
      title: widget.title,
      dismissible: !waiting,
      dismissReason: widget.wait,
      actions: [
        PrimaryButton(
          label: label,
          onPressed: onPressed,
          disabledReason: missing,
        ),
        ...?widget.others?.call(context),
      ],
      children: [
        ...widget.children(context, this),
        if (problem case final problem?) WarningNotice(problem, danger: true),
      ],
    );
  }
}

Future<R?> askForm<R>(BuildContext context, FormDialog<R> form) =>
    showOwnedDialog<R>(context: context, builder: (_) => form);

String? takenName(String typed, Iterable<String> names, String word) {
  final wanted = typed.trim().toLowerCase();
  return names.any((name) => name.toLowerCase() == wanted)
      ? 'Another $word has that name.'
      : null;
}

Future<String?> askText(
  BuildContext context, {
  required String title,
  required String action,
  String label = 'Name',
  String before = '',
  String? hint,
  String? Function(String typed)? problem,
  Future<void> Function(String typed)? send,
}) => showOwnedDialog<String>(
  context: context,
  builder: (_) => TextDialog(
    title: title,
    action: action,
    label: label,
    before: before,
    hint: hint,
    problem: problem,
    send: send,
  ),
);

class const TextDialog({
  super.key,
  required final String title,
  required final String action,
  final String label = 'Name',
  final String before = '',
  final String? hint,
  final String? Function(String typed)? problem,
  final Future<void> Function(String typed)? send,
  final int lines = 1,
}) extends StatefulWidget {
  bool get _name => lines == 1;

  @override
  State<TextDialog> createState() => _TextDialogState();
}

class _TextDialogState() extends State<TextDialog> {
  late final _text = TextEditingController(text: widget.before);

  @override
  void initState() {
    super.initState();
    if (widget._name) {
      _text.selection = .new(baseOffset: 0, extentOffset: _text.text.length);
    }
  }

  String get _typed => widget._name ? _text.text.trim() : _text.text;

  bool get _empty => widget._name && _typed.isEmpty;

  String? get _wrong => _empty ? null : widget.problem?.call(_typed);

  @override
  Widget build(BuildContext context) => FormDialog<String?>(
    title: widget.title,
    action: widget.action,
    fields: [_text],
    missing: () => _empty ? 'Give it a name' : _wrong,
    failed: messageOf,
    send: () async {
      final text = _typed;
      if (text == widget.before) return null;
      await widget.send?.call(text);
      return text;
    },
    children: (_, form) => [
      DialogField(
        submit: widget._name ? form.submit : null,
        label: widget.label,
        controller: _text,
        autofocus: true,
        hint: _wrong ?? widget.hint,
        problem: _wrong != null,
        lines: widget.lines,
      ),
    ],
  );
}
