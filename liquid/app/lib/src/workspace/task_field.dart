import 'package:flutter/material.dart';

import '../owns.dart';
import '../menu.dart';
import '../pasted_keys/key_pastes.dart';
import '../rust/api/database.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'field_panel.dart' show ShownField;

class const TaskField({
  super.key,
  required final TextEditingController controller,
  required final List<BridgeField> fields,
  required final ValueChanged<bool> onFocus,
  final String hint = 'What should the agent do with the row?',
  final int longest = 3_800,
}) extends StatefulWidget {
  @override
  State<TaskField> createState() => _TaskFieldState();
}

class _TaskFieldState() extends State<TaskField> with Owns {
  static final _open = RegExp(r'\{([^{}\n]*)$');
  static const _most = 8;

  final _menu = OverlayPortalController();
  late final _focus = own(
    FocusNode(
      debugLabel: 'Task',
      onKeyEvent: (_, event) =>
          _offered.isEmpty ? .ignored : _picker.key(event),
    ),
  );
  List<BridgeField> _offered = const [];
  int _chosen = 0;

  @override
  void initState() {
    super.initState();
    widget.controller.addListener(_typed);
    _focus.addListener(_focused);
  }

  @override
  void didUpdateWidget(TaskField old) {
    super.didUpdateWidget(old);
    if (old.controller == widget.controller) return;
    old.controller.removeListener(_typed);
    widget.controller.addListener(_typed);
  }

  @override
  void dispose() {
    widget.controller.removeListener(_typed);
    super.dispose();
  }

  void _focused() {
    if (!_focus.hasFocus) _offer(const []);
    widget.onFocus(_focus.hasFocus);
  }

  RegExpMatch? get _brace {
    final TextEditingValue(:text, :selection) = widget.controller.value;
    return selection.isValid && selection.isCollapsed
        ? _open.firstMatch(text.substring(0, selection.start))
        : null;
  }

  void _typed() {
    if (!_focus.hasFocus) return;
    final typed = _brace?[1]!.toLowerCase();
    _offer(
      [
        if (typed != null)
          for (final field in widget.fields)
            if (field.name.isNotEmpty &&
                field.name.toLowerCase().contains(typed))
              field,
      ].take(_most).toList(),
    );
  }

  void _offer(List<BridgeField> fields) {
    if (fields.isEmpty && _offered.isEmpty) return;
    setState(() {
      _offered = fields;
      _chosen = 0;
    });
    fields.isEmpty ? _menu.hide() : _menu.show();
  }

  void _take(int index) {
    final start = _brace?.start;
    if (start == null) return;
    final TextEditingValue(:text, :selection) = widget.controller.value;
    final name = '{${_offered[index].name}}';
    widget.controller.value = TextEditingValue(
      text: text.replaceRange(start, selection.start, name),
      selection: .collapsed(offset: start + name.length),
    );
    _offer(const []);
    _focus.requestFocus();
  }

  Picker get _picker => Picker(
    count: _offered.length,
    chosen: _chosen,
    onChoose: (index) => setState(() => _chosen = index),
    onTake: _take,
    onEscape: () => _offer(const []),
    field: widget.controller,
    width: 280,
  );

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return AnchoredMenu(
      controller: _menu,
      height: WsMetrics.rowMenu * _offered.length + 2 * WsMetrics.space1,
      menu: (_) => _picker.menu(
        (index, take) => MenuRow(
          icon: _offered[index].shown.icon,
          label: _offered[index].name,
          onTap: take,
        ),
        framed: true,
      ),
      child: Container(
        padding: const .all(WsMetrics.space3),
        decoration: roundedBox(ws.subtle, border: ws.border),
        child: WithoutKeys(
          builder: (keys) => TextField(
            controller: widget.controller,
            focusNode: _focus,
            contextMenuBuilder: keys.menu,
            inputFormatters: [keys],
            minLines: 3,
            maxLines: 10,
            maxLength: widget.longest,
            maxLengthEnforcement: .enforced,
            style: uiStyle(ws.text),
            decoration: .collapsed(
              hintText: widget.hint,
              hintStyle: TextStyle(color: ws.textFaint),
            ).copyWith(counterText: ''),
          ),
        ),
      ),
    );
  }
}
