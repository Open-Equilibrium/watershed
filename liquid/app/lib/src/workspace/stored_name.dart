import 'dart:async';

import 'package:flutter/material.dart';

import '../found_text.dart';
import '../pasted_keys/name_text.dart';
import '../text.dart';
import 'explorer.dart' show untitled;
import 'workspace_state.dart';
import 'pending_values.dart';
import 'unsaved_value.dart';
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
  final DraftKey? place,
  final WorkspaceState? state,
  final int Function()? version,
  required final Future<void> Function(int version, String name) rename,
  required final Future<(String, int)?> Function() restore,
  required final bool Function() quitting,
  required final VoidCallback replaced,
  final bool live = true,
}) {
  this : _named = stored {
    _controller = _create(stored)..addListener(typed);
    _version = version?.call() ?? 0;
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
  late int _version;

  UnsentText? get draft =>
      place == null ? null : state?.pendingValues.refusedAt(place!);

  Widget marked(String Function() latest, Widget child) {
    final held = draft;
    if (held == null) return child;
    return UnsavedValue(
      state: state!,
      draft: held,
      message: '${held.refusal}: ${held.from}',
      typed: held.text == controller.text ? null : held.text,
      retry: () {
        _version = held.revision!;
        _named = held.from! as String;
        if (held.text != controller.text) controller.text = held.text;
        write();
      },
      onDiscard: () {
        show(latest());
        replaced();
      },
      child: child,
    );
  }

  bool get renaming => _open > 0 || draft != null;

  void typed() {
    if ((!live || composing) && !quitting()) return;
    write();
  }

  bool get composing => !_controller.value.composing.isCollapsed;

  void write() {
    final name = _controller.text;
    if (name == _named) return;
    final before = _named;
    if (draft case final old?) state!.pendingValues.discardDraft(old);
    _named = name;
    final asked = ++_renames;
    _open++;
    unawaited(_save(asked, name, before));
  }

  Future<void> _save(int asked, String name, String before) async {
    try {
      await rename(_version, name);
    } on Object catch (error) {
      if (asked != _renames) return;
      if (!live && state == null) {
        _named = before;
        return;
      }
      final read = restore().onError((_, _) => null);
      final current = await (state?.track(read) ?? read);
      if (asked != _renames || current?.$1 == name) return;
      final (stored, revision) = current ?? (before, _version);
      if (place != null) {
        state?.pendingValues.keep(
          UnsentText(place!, name, from: stored, revision: revision)
            ..refusal = '$error',
        );
      }
      if (_controller.text != name) {
        _named = stored;
      } else if (state == null || current?.$1 == before && live) {
        show(stored);
      }
    } finally {
      _open--;
      replaced();
    }
  }

  void show(String name) {
    _named = name;
    _version = version?.call() ?? 0;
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
  final DraftTarget? target,
  final String label = 'Name',
  required final WorkspaceState? owner,
  required final String stored,
  final Future<(String, int)?> Function()? restore,
  required final Future<void> Function(int version, String name) rename,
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
    view: widget.target?.id.view,
    place: widget.target?.id,
    live: widget.live,
    state: widget.target == null ? null : widget.owner,
    version: () => widget.target?.version ?? 0,
    rename: (version, name) => widget.rename(version, name),
    restore: () async => !mounted
        ? null
        : widget.restore != null
        ? await widget.restore!()
        : (widget.stored, widget.target?.version ?? 0),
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
    if (_name.renaming) return;
    if (stored == _seen && text != stored) return;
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
  Widget build(BuildContext context) => _name.marked(
    () => widget.stored,
    Semantics(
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
    ),
  );
}
