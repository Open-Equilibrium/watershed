import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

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
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _focus.requestFocus();
    });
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

  @override
  void dispose() {
    _name.dispose();
    _focus.dispose();
    super.dispose();
  }
}
