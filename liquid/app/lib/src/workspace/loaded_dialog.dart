import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import 'workspace_state.dart';

class LoadedDialog<T> extends StatefulWidget {
  const LoadedDialog({
    super.key,
    required this.state,
    required this.title,
    required this.load,
    required this.builder,
  });

  final WorkspaceState state;
  final String title;
  final Future<T> load;
  final Widget Function(BuildContext context, T loaded) builder;

  @override
  State<LoadedDialog<T>> createState() => _LoadedDialogState<T>();
}

class _LoadedDialogState<T> extends State<LoadedDialog<T>> {
  @override
  void initState() {
    super.initState();
    unawaited(widget.load.then<void>((_) {}, onError: widget.state.readFailed));
  }

  @override
  Widget build(BuildContext context) => FutureBuilder<T>(
    future: widget.load,
    builder: (context, snapshot) {
      if (snapshot.data case final loaded?) {
        return widget.builder(context, loaded);
      }
      return ActionDialog(
        title: widget.title,
        actions: const [],
        dismiss: 'Cancel',
        children: [if (!snapshot.hasError) const LoadingRow()],
      );
    },
  );
}
