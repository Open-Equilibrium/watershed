import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../controls.dart';
import '../rust/api/database.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'field_panel.dart';
import 'table_cells.dart';

const longestPrefix = 10;

final _key = RegExp('^([A-Za-z][A-Za-z0-9]{0,${longestPrefix - 1}})-[0-9]+\$');
final _written = RegExp(
  r'(?<![\p{L}\p{N}-])[A-Za-z][A-Za-z0-9]{0,9}-[0-9]{1,15}$',
  unicode: true,
);
final _notInPrefix = RegExp('[^A-Za-z0-9]');
final _number = RegExp(r'^(?:[A-Za-z][A-Za-z0-9]*[ -]?)?([0-9]{1,15})$');

int? typedNumber(String typed) =>
    int.tryParse(_number.firstMatch(typed.trim())?[1] ?? '');

int? idBefore(String text) => _written.firstMatch(text)?.start;

bool namesId(String typed, String? shownId) {
  final number = typedNumber(typed);
  return number != null &&
      int.tryParse(typed.trim()) == null &&
      (shownId?.endsWith('-$number') ?? false);
}

String suggestedPrefix(String table) {
  final known = table
      .replaceAll(_notInPrefix, '')
      .replaceFirst(RegExp('^[0-9]+'), '')
      .toUpperCase();
  return known.length <= 3 ? known : known.substring(0, 3);
}

({BridgeField field, String prefix})? keysIn(
  List<BridgeField> fields,
  Iterable<BridgeRow> rows,
) {
  for (final field in fields) {
    if (field.kind != BridgeFieldKind.text) continue;
    final prefixes = {
      for (final row in rows)
        for (final cell in row.cells)
          if (cell.field == field.id && (cell.value.text ?? '').isNotEmpty)
            _key.firstMatch(cell.value.text!.trim())?[1]?.toUpperCase(),
    };
    if (prefixes.singleOrNull case final prefix?) {
      return (field: field, prefix: prefix);
    }
  }
  return null;
}

class RowIdView extends StatelessWidget {
  const RowIdView(this.cell, {super.key});

  final BridgeCell cell;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final pending = cell.number == 0;
    final text = Text(
      cell.text ?? '',
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: TextStyle(
        color: pending ? ws.textFaint : null,
        fontFeatures: const [FontFeature.tabularFigures()],
      ),
    );
    if (pending) {
      return Tooltip(message: 'This row has no number yet', child: text);
    }
    if (!cell.shared) return text;
    return Tooltip(
      message: 'Another row has this ID too',
      child: Row(
        mainAxisSize: MainAxisSize.min,
        spacing: WsMetrics.space1,
        children: [
          Flexible(child: text),
          Icon(LucideIcons.triangleAlert, size: 12, color: ws.warning),
        ],
      ),
    );
  }
}

class _InputBox extends StatelessWidget {
  const _InputBox({
    required this.focus,
    required this.child,
    this.refused = false,
  });

  final FocusNode focus;
  final Widget child;
  final bool refused;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: focus,
    builder: (context, _) {
      final ws = context.ws;
      return Container(
        height: WsMetrics.rowMenu,
        padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
        alignment: Alignment.centerLeft,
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

class _PrefixInput extends StatelessWidget {
  const _PrefixInput({
    required this.text,
    required this.focus,
    required this.refusal,
    required this.onSubmit,
    required this.onChanged,
  });

  final TextEditingController text;
  final FocusNode focus;
  final String? refusal;
  final VoidCallback onSubmit;
  final VoidCallback onChanged;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final prefix = text.text;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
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
                child: TextField(
                  key: const Key('id prefix'),
                  controller: text,
                  focusNode: focus,
                  style: uiStyle(ws.text),
                  inputFormatters: [
                    FilteringTextInputFormatter.deny(_notInPrefix),
                    LengthLimitingTextInputFormatter(longestPrefix),
                    TextInputFormatter.withFunction(
                      (_, next) => next.copyWith(text: next.text.toUpperCase()),
                    ),
                  ],
                  decoration: const InputDecoration.collapsed(hintText: null),
                  onChanged: (_) => onChanged(),
                  onSubmitted: (_) => onSubmit(),
                ),
              ),
            ),
            if (prefix.isNotEmpty)
              Expanded(
                child: Text(
                  '$prefix-1, $prefix-2, …',
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: smallStyle(ws.textMuted),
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

class PrefixEditor extends StatefulWidget {
  const PrefixEditor({
    super.key,
    required this.prefix,
    required this.onWrite,
    required this.onClose,
  });

  final String prefix;
  final Future<void> Function(String prefix) onWrite;
  final VoidCallback onClose;

  @override
  State<PrefixEditor> createState() => _PrefixEditorState();
}

class _PrefixEditorState extends State<PrefixEditor> {
  late final _text = TextEditingController(text: widget.prefix);
  final _focus = FocusNode(debugLabel: 'ID prefix');
  String? _refusal;

  @override
  void dispose() {
    _text.dispose();
    _focus.dispose();
    super.dispose();
  }

  Future<void> _submit() async {
    final prefix = _text.text;
    if (prefix.isEmpty || prefix == widget.prefix) return widget.onClose();
    try {
      await widget.onWrite(prefix);
      if (mounted) widget.onClose();
    } on Object catch (error) {
      if (mounted) setState(() => _refusal = '$error');
    }
  }

  @override
  Widget build(BuildContext context) => _PrefixInput(
    text: _text,
    focus: _focus,
    refusal: _refusal,
    onChanged: () => setState(() => _refusal = null),
    onSubmit: () => unawaited(_submit()),
  );
}

class IdOffer {
  const IdOffer({
    required this.prefix,
    required this.keys,
    required this.onAdd,
  });

  final String prefix;
  final BridgeField? keys;
  final Future<void> Function(String name, String prefix, String? numbers)
  onAdd;
}

class IdForm extends StatefulWidget {
  const IdForm({
    super.key,
    required this.offer,
    required this.name,
    required this.onKind,
    required this.onClose,
  });

  final IdOffer offer;
  final String name;
  final VoidCallback onKind;
  final VoidCallback onClose;

  @override
  State<IdForm> createState() => _IdFormState();
}

class _IdFormState extends State<IdForm> {
  late final _name = TextEditingController(text: widget.name);
  late final _prefix = TextEditingController.fromValue(
    TextEditingValue(
      text: widget.offer.prefix,
      selection: TextSelection(
        baseOffset: 0,
        extentOffset: widget.offer.prefix.length,
      ),
    ),
  );
  final _nameFocus = FocusNode(debugLabel: 'Field name');
  final _prefixFocus = FocusNode(debugLabel: 'ID prefix');
  var _fromKeys = false;
  var _adding = false;
  String? _refusal;

  @override
  void initState() {
    super.initState();
    afterBuild(_prefixFocus.requestFocus);
  }

  @override
  void dispose() {
    _name.dispose();
    _prefix.dispose();
    _nameFocus.dispose();
    _prefixFocus.dispose();
    super.dispose();
  }

  Future<void> _add() async {
    final prefix = _prefix.text;
    if (_adding || prefix.isEmpty) return;
    _adding = true;
    final name = _name.text.trim();
    try {
      await widget.offer.onAdd(
        name.isEmpty ? fieldKindName(BridgeFieldKind.id) : name,
        prefix,
        _fromKeys ? widget.offer.keys?.id : null,
      );
    } on Object catch (error) {
      if (mounted) setState(() => _refusal = '$error');
    } finally {
      _adding = false;
    }
  }

  Widget _line(String label, Widget child) => Padding(
    padding: const EdgeInsets.only(bottom: WsMetrics.space3),
    child: Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        SizedBox(
          width: 72,
          height: WsMetrics.rowMenu,
          child: Align(
            alignment: Alignment.centerLeft,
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
    final keys = widget.offer.keys;
    return CallbackShortcuts(
      bindings: {
        const Keys(LogicalKeyboardKey.escape).activator: widget.onClose,
      },
      child: FloatingPanel(
        key: const Key('field panel'),
        width: 360,
        padding: const EdgeInsets.all(WsMetrics.space4),
        child: SingleChildScrollView(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            mainAxisSize: MainAxisSize.min,
            children: [
              _line(
                'Name',
                _InputBox(
                  focus: _nameFocus,
                  child: TextField(
                    controller: _name,
                    focusNode: _nameFocus,
                    style: uiStyle(ws.text),
                    decoration: const InputDecoration.collapsed(hintText: null),
                    onSubmitted: (_) => unawaited(_add()),
                  ),
                ),
              ),
              _line(
                'Kind',
                Align(
                  alignment: Alignment.centerLeft,
                  child: SecondaryButton(
                    key: const Key('id kind'),
                    icon: fieldKindIcon(BridgeFieldKind.id),
                    label: fieldKindName(BridgeFieldKind.id),
                    onPressed: widget.onKind,
                  ),
                ),
              ),
              _line(
                'Prefix',
                _PrefixInput(
                  text: _prefix,
                  focus: _prefixFocus,
                  refusal: _refusal,
                  onChanged: () => setState(() => _refusal = null),
                  onSubmit: () => unawaited(_add()),
                ),
              ),
              if (keys != null)
                Padding(
                  padding: const EdgeInsets.only(bottom: WsMetrics.space3),
                  child: GestureDetector(
                    key: const Key('id numbers'),
                    behavior: HitTestBehavior.opaque,
                    onTap: () => setState(() => _fromKeys = !_fromKeys),
                    child: Row(
                      spacing: WsMetrics.space2,
                      children: [
                        CellCheckbox(checked: _fromKeys),
                        Expanded(
                          child: Text(
                            'Take the numbers from “${keys.name}”',
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: compactStyle(ws.text),
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              Text(
                _fromKeys
                    ? 'Rows without a number there go on after the highest '
                          'one. Nobody can type into this field.'
                    : 'Rows that are already there are numbered in the order '
                          'they stand now. Nobody can type into this field.',
                style: smallStyle(ws.textMuted),
              ),
              const SizedBox(height: WsMetrics.space4),
              Row(
                mainAxisAlignment: MainAxisAlignment.end,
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
    );
  }
}
