import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../finishing.dart';
import '../owns.dart';
import '../pasted_keys/key_pastes.dart';

class const NameEditor({
  super.key,
  required final Key field,
  required final String name,
  required final Finishing finishing,
  required final ValueChanged<String> onName,
  required final void Function({required bool byKey}) onClose,
  final VoidCallback? onLeftOut,
  final String hint = '',
  final TextStyle? style,
}) extends StatefulWidget {
  @override
  State<NameEditor> createState() => _NameEditorState();
}

class _NameEditorState() extends State<NameEditor> with Owns {
  late final _text = own(
    TextEditingController.fromValue(
      TextEditingValue(
        text: widget.name,
        selection: .new(baseOffset: 0, extentOffset: widget.name.length),
      ),
    ),
  );
  late final _focus = own(
    FocusNode(debugLabel: 'Name', onKeyEvent: (_, event) => _key(event)),
  );
  late final VoidCallback _finished;
  late String _kept = widget.name;
  var _open = true;

  @override
  void initState() {
    super.initState();
    _finished = widget.finishing.add(_keep);
    listen(_focus, () {
      if (!_focus.hasFocus) _close();
    });
    afterBuild(_focus.requestFocus);
  }

  String? get _typed => switch (_text.text.trim()) {
    final name when _open && name.isNotEmpty && name != _kept => name,
    _ => null,
  };

  void _keep() {
    if (_typed case final name?) widget.onName(_kept = name);
  }

  void _close({bool keep = true, bool byKey = false}) {
    if (keep) _keep();
    if (!_open) return;
    _open = false;
    widget.onClose(byKey: byKey);
  }

  KeyEventResult _key(KeyEvent event) {
    if (event.logicalKey != .escape) return .ignored;
    if (!_text.value.composing.isCollapsed) return .skipRemainingHandlers;
    if (event is KeyDownEvent) _close(keep: false, byKey: true);
    return .handled;
  }

  @override
  void dispose() {
    _finished();
    if (_typed case final name?) scheduleMicrotask(() => widget.onName(name));
    super.dispose();
  }

  Widget _field([KeyFormatter? keys]) => TextField(
    key: widget.field,
    controller: _text,
    focusNode: _focus,
    onSubmitted: (_) => _close(byKey: true),
    style: widget.style,
    decoration: .collapsed(hintText: widget.hint),
    inputFormatters: [?keys],
    contextMenuBuilder: keys?.menu ?? const TextField().contextMenuBuilder,
  );

  @override
  Widget build(BuildContext context) => widget.onLeftOut == null
      ? _field()
      : WithoutKeys(onLeftOut: widget.onLeftOut, builder: _field);
}

mixin TabName<T extends StatefulWidget> on State<T> {
  String? renaming;

  Finishing get finishing;
  void rename(String id, String name);

  void startRename(String id) => setState(() => renaming = id);

  Widget nameEditor(Key key, String id, String name, TextStyle style) =>
      SizedBox(
        width: 120,
        child: NameEditor(
          field: key,
          name: name,
          finishing: finishing,
          onName: (name) => rename(id, name),
          onClose: ({required byKey}) => setState(() => renaming = null),
          style: style,
        ),
      );

  void press(String id, bool on, VoidCallback select, VoidCallback toggle) {
    if (renaming == id) return;
    on ? toggle() : select();
  }

  Widget movable(
    String id, {
    required List<String> Function() ids,
    required void Function(String moved, String? after) onMove,
    required Widget shown,
    required Widget child,
  }) => DragTarget<String>(
    onAcceptWithDetails: (dropped) {
      final moved = dropped.data;
      final rest = ids();
      final onto = rest.indexOf(id);
      final from = rest.indexOf(moved);
      if (moved == id || from < 0) return;
      rest.removeAt(from);
      final at = rest.indexOf(id) + (from < onto ? 1 : 0);
      onMove(moved, at == 0 ? null : rest[at - 1]);
    },
    builder: (context, _, _) => Draggable<String>(
      data: id,
      axis: .horizontal,
      feedback: Material(color: Colors.transparent, child: shown),
      childWhenDragging: Opacity(opacity: 0.4, child: shown),
      child: child,
    ),
  );
}
