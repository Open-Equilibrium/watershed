import 'dart:async';

import 'package:flutter/widgets.dart';

import '../text.dart';
import 'workspace_state.dart';

class StoredName {
  StoredName(
    String stored, {
    required this.rename,
    required this.restore,
    required this.quitting,
    required this.replaced,
    this.live = true,
  }) : _named = stored {
    _controller = TextEditingController(text: stored)..addListener(typed);
  }

  final Future<void> Function(String name) rename;

  final Future<String?> Function() restore;

  final bool Function() quitting;

  final VoidCallback replaced;

  final bool live;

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

  WorkspaceState? get nameOwner;
  String get nameLabel;
  String? get storedName;
  Future<void> rename(String name);

  @override
  void initState() {
    super.initState();
    nameOwner?.finishing.add(name.typed);
    nameFocus.addListener(() {
      if (!nameFocus.hasFocus) finishName();
    });
  }

  void finishName() => name.write();

  void showName() {
    if (storedName case final stored? when !nameFocus.hasFocus) {
      name.show(stored);
    }
  }

  @override
  void dispose() {
    nameOwner?.finishing.remove(name.typed);
    name.dispose();
    nameFocus.dispose();
    super.dispose();
  }
}
