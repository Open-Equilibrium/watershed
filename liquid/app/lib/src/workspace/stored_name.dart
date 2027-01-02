import 'dart:async';

import 'package:flutter/material.dart';

import '../found_text.dart';
import '../pasted_keys/name_text.dart';
import '../text.dart';
import 'explorer.dart' show untitled;
import 'workspace_state.dart';
import 'page_find.dart';
import '../theme/theme.dart';

class _TitleText(String text, final String view) extends TextEditingController {
  this : super(text: text);

  @override
  TextSpan buildTextSpan({
    required BuildContext context,
    TextStyle? style,
    required bool withComposing,
  }) {
    final span = super.buildTextSpan(
      context: context,
      style: style,
      withComposing: withComposing,
    );
    final range = FindOnPage.range(context, view);
    return range == null
        ? span
        : markedText(span, [range], 0, context.ws.warning);
  }
}

class StoredName(
  String stored, {
  final String? view,
  required final Future<void> Function(String before, String name) rename,
  required final Future<String?> Function() restore,
  required final bool Function() quitting,
  required final VoidCallback replaced,
  final bool live = true,
}) {
  this : _named = stored {
    _controller = _create(stored)..addListener(typed);
  }

  TextEditingController _create(String text) => view == null
      ? TextEditingController(text: text)
      : _TitleText(text, view!);

  bool get unwritten => _controller.text != _named;

  TextEditingController get controller => _controller;
  late TextEditingController _controller;

  String _named;
  int _renames = 0;
  int _open = 0;

  bool get renaming => _open > 0;

  void typed() {
    if ((!live || composing) && !quitting()) return;
    write();
  }

  bool get composing => !_controller.value.composing.isCollapsed;

  void write() {
    final name = _controller.text;
    if (name == _named) return;
    final before = _named;
    _named = name;
    final asked = ++_renames;
    _open++;
    unawaited(
      rename(before, name)
          .then<void>(
            (_) {},
            onError: (Object _) async {
              if (asked != _renames) return;
              if (!live) {
                _named = before;
                return;
              }
              final stored = await restore();
              if (stored == null || asked != _renames) return;
              _controller.text == name ? show(stored) : _named = stored;
            },
          )
          .whenComplete(() {
            _open--;
            replaced();
          }),
    );
  }

  void show(String name) {
    _named = name;
    if (_controller.text == name) return;
    _controller = adoptController(
      _controller,
      listener: typed,
      create: (_) => _create(name),
    );
    replaced();
  }

  void selectAll() => _controller.selection = TextSelection(
    baseOffset: 0,
    extentOffset: _controller.text.length,
  );

  void dispose() {
    scheduleMicrotask(write);
    _controller.dispose();
  }
}

class const NameField({
  super.key,
  final Key? field,
  final String? view,
  final String label = 'Name',
  required final WorkspaceState? owner,
  required final String stored,
  required final Future<void> Function(String before, String name) rename,
  final FocusNode? focusNode,
  final bool live = true,
  final bool enabled = true,
  final bool? selectAllOnFocus,
  final TextStyle? style,
  final InputDecoration? decoration,
  final VoidCallback? onSubmitted,
}) extends StatefulWidget {
  @override
  State<NameField> createState() => _NameFieldState();
}

class _NameFieldState() extends State<NameField> {
  late final _focus = widget.focusNode ?? FocusNode();
  late String _seen = widget.stored;
  late final _name = StoredName(
    _seen,
    view: widget.view,
    live: widget.live,
    rename: (before, name) => widget.rename(before, name),
    restore: () async => mounted ? widget.stored : null,
    quitting: () => widget.owner?.quitting ?? false,
    replaced: () {
      if (mounted) setState(_follow);
    },
  );
  VoidCallback? _finished;

  @override
  void initState() {
    super.initState();
    _finished = widget.owner?.finishing.add(_name.typed);
    _focus.addListener(_left);
  }

  void _left() {
    if (_focus.hasFocus) return;
    _name.write();
    _follow();
  }

  void _follow() {
    final stored = widget.stored;
    final TextEditingValue(:text, :selection) = _name.controller.value;
    if (stored == _seen || _name.renaming) return;
    if (_focus.hasFocus && text != _seen && text != stored) return;
    _seen = stored;
    _name.show(stored);
    if (!selection.isCollapsed && selection.textInside(text) == text) {
      _name.selectAll();
    }
  }

  @override
  void didUpdateWidget(NameField old) {
    super.didUpdateWidget(old);
    _follow();
  }

  @override
  void dispose() {
    _finished?.call();
    _focus.removeListener(_left);
    if (widget.focusNode == null) _focus.dispose();
    _name.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Semantics(
    label: widget.label,
    child: NameText(
      field: widget.field,
      controller: _name.controller,
      focusNode: _focus,
      enabled: widget.enabled,
      selectAllOnFocus: widget.selectAllOnFocus,
      onSubmitted: (_) => widget.onSubmitted?.call(),
      style: widget.style,
      decoration: widget.decoration ?? .collapsed(hintText: untitled),
    ),
  );
}
