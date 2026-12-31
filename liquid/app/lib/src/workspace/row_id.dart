import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../controls.dart';
import '../entry_switch.dart';
import '../format.dart';
import '../pasted_keys/name_text.dart';
import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'field_panel.dart';
import 'lookup.dart';
import '../owns.dart';
import '../waits.dart';

const longestPrefix = 10;

final _notInPrefix = RegExp('[^A-Za-z0-9]');

class const RowIdView(final BridgeCell cell, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final pending = cell.number == 0;
    final text = OneLine(
      cell.text ?? '',
      TextStyle(
        color: pending ? ws.textFaint : null,
        fontFeatures: const [.tabularFigures()],
      ),
    );
    if (pending) {
      return Tooltip(message: 'This row has no number yet', child: text);
    }
    if (!cell.shared) return text;
    return Tooltip(
      message: 'Another row has this ID too',
      child: Row(
        mainAxisSize: .min,
        spacing: WsMetrics.space1,
        children: [
          Flexible(child: text),
          Icon(LucideIcons.triangleAlert, size: 12, color: ws.warning),
        ],
      ),
    );
  }
}

class const _InputBox({
  required final FocusNode focus,
  required final Widget child,
  final bool refused = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: focus,
    builder: (context, _) {
      final ws = context.ws;
      return Container(
        height: WsMetrics.rowMenu,
        padding: const .symmetric(horizontal: WsMetrics.space3),
        alignment: .centerLeft,
        decoration: roundedBox(
          ws.card,
          border: refused
              ? ws.danger
              : focus.hasFocus
              ? ws.focus
              : ws.borderStrong,
          width: focus.hasFocus ? WsMetrics.focusWidth : 1,
        ),
        child: child,
      );
    },
  );
}

class const _PrefixInput({
  required final TextEditingController text,
  required final FocusNode focus,
  required final String? refusal,
  required final VoidCallback onSubmit,
  required final VoidCallback onChanged,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final prefix = text.text;
    return Column(
      crossAxisAlignment: .start,
      mainAxisSize: .min,
      spacing: WsMetrics.space1,
      children: [
        Row(
          spacing: WsMetrics.space2,
          children: [
            SizedBox(
              width: 104,
              child: _InputBox(
                focus: focus,
                refused: refusal != null,
                child: Semantics(
                  label: 'Prefix',
                  child: TextField(
                    key: const Key('id prefix'),
                    controller: text,
                    focusNode: focus,
                    style: uiStyle(ws.text),
                    inputFormatters: [
                      FilteringTextInputFormatter.deny(_notInPrefix),
                      LengthLimitingTextInputFormatter(longestPrefix),
                      .withFunction(
                        (_, next) =>
                            next.copyWith(text: next.text.toUpperCase()),
                      ),
                    ],
                    decoration: const .collapsed(hintText: null),
                    onChanged: (_) => onChanged(),
                    onSubmitted: (_) => onSubmit(),
                  ),
                ),
              ),
            ),
            if (prefix.isNotEmpty)
              Expanded(
                child: OneLine(
                  '$prefix-1, $prefix-2, …',
                  smallStyle(ws.textMuted),
                ),
              ),
          ],
        ),
        if (refusal case final refusal?)
          Text(refusal, style: smallStyle(ws.danger)),
      ],
    );
  }
}

class const PrefixEditor({
  super.key,
  required final String prefix,
  required final Future<void> Function(String prefix) onWrite,
  required final VoidCallback onClose,
}) extends StatefulWidget {
  @override
  State<PrefixEditor> createState() => _PrefixEditorState();
}

class _PrefixEditorState() extends State<PrefixEditor> with Waits, Owns {
  late final _text = own(TextEditingController(text: widget.prefix));
  late final _focus = own(FocusNode(debugLabel: 'ID prefix'));

  Future<void> _submit() async {
    final prefix = _text.text;
    if (prefix.isEmpty || prefix == widget.prefix) return widget.onClose();
    final written = await waitFor(() => widget.onWrite(prefix));
    if (written && mounted) widget.onClose();
  }

  @override
  Widget build(BuildContext context) => _PrefixInput(
    text: _text,
    focus: _focus,
    refusal: problem,
    onChanged: () => setState(() => problem = null),
    onSubmit: () => unawaited(_submit()),
  );
}

class const NewId({
  required final List<BridgeField> fields,
  required final Future<BridgeIdOffer> Function(String? prefix) offer,
  required final Future<void> Function(
    String name,
    String prefix,
    String? numbers,
  )
  onAdd,
});

class const IdForm({
  super.key,
  required final NewId id,
  required final String name,
  required final VoidCallback onKind,
  required final VoidCallback onClose,
}) extends StatefulWidget {
  @override
  State<IdForm> createState() => _IdFormState();
}

class _IdFormState() extends State<IdForm> with Waits, Owns {
  late final _name = own(TextEditingController(text: widget.name));
  late final _prefix = own(TextEditingController());
  late final _nameFocus = own(FocusNode(debugLabel: 'Field name'));
  late final _prefixFocus = own(FocusNode(debugLabel: 'ID prefix'));
  BridgeIdOffer? _offer;
  var _offers = 0;
  var _fromKeys = false;

  @override
  void initState() {
    super.initState();
    afterBuild(_prefixFocus.requestFocus);
    unawaited(_ask(null));
  }

  Future<void> _ask(String? prefix) async {
    final asked = ++_offers;
    final BridgeIdOffer offer;
    try {
      offer = await widget.id.offer(prefix);
    } on Object catch (error) {
      if (mounted && asked == _offers) setState(() => problem = '$error');
      return;
    }
    if (!mounted || asked != _offers) return;
    setState(() => _offer = offer);
    if (prefix != null) return;
    _prefix.value = TextEditingValue(
      text: offer.prefix,
      selection: TextSelection(
        baseOffset: 0,
        extentOffset: offer.prefix.length,
      ),
    );
  }

  void _prefixTyped() {
    setState(() => problem = null);
    unawaited(_ask(_prefix.text));
  }

  Future<void> _add() async {
    final prefix = _prefix.text;
    if (prefix.isEmpty) return;
    final name = _name.text.trim();
    await waitFor(
      () => widget.id.onAdd(
        name.isEmpty ? ShownKind.id.label : name,
        prefix,
        _fromKeys ? _offer?.column : null,
      ),
    );
  }

  Widget _line(String label, Widget child) => Padding(
    padding: const .only(bottom: WsMetrics.space3),
    child: Row(
      crossAxisAlignment: .start,
      children: [
        SizedBox(
          width: 72,
          height: WsMetrics.rowMenu,
          child: Align(
            alignment: .centerLeft,
            child: Text(label, style: compactStyle(context.ws.textMuted)),
          ),
        ),
        Expanded(child: child),
      ],
    ),
  );

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final offer = _offer;
    final keys = widget.id.fields.byId(offer?.column);
    return FocusScope(
      child: CallbackShortcuts(
        bindings: {const Keys(.escape).activator: widget.onClose},
        child: FloatingPanel(
          key: const Key('field panel'),
          width: 360,
          padding: const .all(WsMetrics.space4),
          child: SingleChildScrollView(
            child: Column(
              crossAxisAlignment: .stretch,
              mainAxisSize: .min,
              children: [
                _line(
                  'Name',
                  _InputBox(
                    focus: _nameFocus,
                    child: Semantics(
                      label: 'Name',
                      child: NameText(
                        controller: _name,
                        focusNode: _nameFocus,
                        style: uiStyle(ws.text),
                        decoration: const .collapsed(hintText: null),
                        onSubmitted: (_) => unawaited(_add()),
                      ),
                    ),
                  ),
                ),
                _line(
                  'Kind',
                  Align(
                    alignment: .centerLeft,
                    child: SecondaryButton(
                      key: const Key('id kind'),
                      icon: ShownKind.id.icon,
                      label: ShownKind.id.label,
                      onPressed: widget.onKind,
                    ),
                  ),
                ),
                _line(
                  'Prefix',
                  _PrefixInput(
                    text: _prefix,
                    focus: _prefixFocus,
                    refusal: problem,
                    onChanged: _prefixTyped,
                    onSubmit: () => unawaited(_add()),
                  ),
                ),
                if (offer != null && keys != null)
                  Padding(
                    padding: const .only(bottom: WsMetrics.space3),
                    child: EntrySwitch(
                      key: const Key('id numbers'),
                      name: 'Take the numbers from “${keys.name}”',
                      label: 'Take the numbers from “${keys.name}”',
                      on: _fromKeys,
                      onChanged: (on) => setState(() => _fromKeys = on),
                    ),
                  ),
                Text(
                  '${switch (offer) {
                    BridgeIdOffer(numbered: true) => 'The rows keep the numbers they have.',
                    final offer? when _fromKeys && keys != null => 'Number from “${keys.name}”: ${plural(offer.fromColumn, 'row')}. New number after the highest: ${plural(offer.newNumbers, 'row')}.',
                    _ => 'Rows that are already there are numbered in the order they stand now.',
                  }} Nobody can type into this field.',
                  style: smallStyle(ws.textMuted),
                ),
                const SizedBox(height: WsMetrics.space4),
                Row(
                  mainAxisAlignment: .end,
                  spacing: WsMetrics.space2,
                  children: [
                    GhostButton(label: 'Cancel', onPressed: widget.onClose),
                    PrimaryButton(
                      label: 'Add ID',
                      onPressed: _prefix.text.isEmpty
                          ? null
                          : () => unawaited(_add()),
                      disabledReason: 'An ID needs a prefix',
                    ),
                  ],
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
