import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';

mixin TabName<T extends StatefulWidget> on State<T> {
  String? renaming;
  final _name = TextEditingController();
  late final FocusNode _focus = FocusNode(debugLabel: focusLabel)
    ..addListener(() {
      if (!_focus.hasFocus) _finish();
    });

  String get focusLabel;
  void rename(String id, String name);

  void startRename(String id, String name) {
    setState(() => renaming = id);
    _name.value = TextEditingValue(
      text: name,
      selection: TextSelection(baseOffset: 0, extentOffset: name.length),
    );
    afterBuild(_focus.requestFocus);
  }

  void _finish({bool keep = true}) {
    final id = renaming;
    if (id == null) return;
    setState(() => renaming = null);
    final name = _name.text.trim();
    if (keep && name.isNotEmpty) rename(id, name);
  }

  Widget nameEditor(Key key, TextStyle style) => SizedBox(
    width: 120,
    child: CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.escape): () =>
            _finish(keep: false),
      },
      child: TextField(
        key: key,
        controller: _name,
        focusNode: _focus,
        onSubmitted: (_) => _finish(),
        style: style,
        decoration: const InputDecoration.collapsed(hintText: ''),
      ),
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
      axis: Axis.horizontal,
      feedback: Material(color: Colors.transparent, child: shown),
      childWhenDragging: Opacity(opacity: 0.4, child: shown),
      child: child,
    ),
  );

  @override
  void dispose() {
    _name.dispose();
    _focus.dispose();
    super.dispose();
  }
}
