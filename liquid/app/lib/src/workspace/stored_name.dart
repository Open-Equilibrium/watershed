import 'dart:async';

import 'package:flutter/material.dart';

import '../text.dart';
import '../theme/theme.dart';
import 'explorer.dart' show untitled;
import 'workspace_state.dart';

class StoredName(
  String stored, {
  required final Future<void> Function(String name) rename,
  required final Future<String?> Function() restore,
  required final bool Function() quitting,
  required final VoidCallback replaced,
  final bool live = true,
}) {
  this : _named = stored {
    _controller = TextEditingController(text: stored)..addListener(typed);
  }

  bool get unwritten => _controller.text != _named;

  TextEditingController get controller => _controller;
  late TextEditingController _controller;

  String _named;
  int _renames = 0;

  void typed() {
    if ((!live || composing) && !quitting()) return;
    write();
  }

  bool get composing => !_controller.value.composing.isCollapsed;

  void write() {
    final name = _controller.text;
    if (name == _named) return;
    _named = name;
    final asked = ++_renames;
    unawaited(
      rename(name).then<void>(
        (_) {},
        onError: (Object _) async {
          if (asked != _renames) return;
          final stored = await restore();
          if (stored == null || asked != _renames) return;
          _controller.text == name ? show(stored) : _named = stored;
        },
      ),
    );
  }

  void show(String name) {
    _named = name;
    if (_controller.text == name) return;
    _controller = adoptController(
      _controller,
      listener: typed,
      create: (_) => TextEditingController(text: name),
    );
    replaced();
  }

  void dispose() {
    write();
    _controller.dispose();
  }
}

mixin NamedState<T extends StatefulWidget> on State<T> {
  late final name = StoredName(
    storedName ?? '',
    rename: rename,
    restore: () async => mounted ? storedName : null,
    quitting: () => nameOwner?.quitting ?? false,
    replaced: () {
      if (mounted) setState(() {});
    },
  );
  late final nameFocus = FocusNode(debugLabel: nameLabel);
  VoidCallback? _nameFinished;

  WorkspaceState? get nameOwner;
  String get nameLabel;
  String? get storedName;
  Future<void> rename(String name);

  @override
  void initState() {
    super.initState();
    _nameFinished = nameOwner?.finishing.add(name.typed);
    nameFocus.addListener(() {
      if (!nameFocus.hasFocus) finishName();
    });
  }

  void finishName() => name.write();

  Widget nameField(String key) => TextField(
    key: Key(key),
    controller: name.controller,
    focusNode: nameFocus,
    style: Theme.of(context).textTheme.displaySmall,
    decoration: .collapsed(
      hintText: untitled,
      hintStyle: TextStyle(color: context.ws.textFaint),
    ),
  );

  void showName() {
    if (storedName case final stored? when !nameFocus.hasFocus) {
      name.show(stored);
    }
  }

  @override
  void dispose() {
    _nameFinished?.call();
    name.dispose();
    nameFocus.dispose();
    super.dispose();
  }
}
