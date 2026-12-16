import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import 'workspace_state.dart';

class LoadedDialog<T, R> extends StatefulWidget {
  const LoadedDialog({
    super.key,
    required this.state,
    required this.title,
    required this.load,
    required this.builder,
    this.settle,
  });

  final WorkspaceState state;
  final String title;
  final Future<T> load;
  final Widget Function(BuildContext context, T loaded) builder;
  final R? Function(T loaded)? settle;

  @override
  State<LoadedDialog<T, R>> createState() => _LoadedDialogState<T, R>();
}

class _LoadedDialogState<T, R> extends State<LoadedDialog<T, R>> {
  @override
  void initState() {
    super.initState();
    unawaited(
      widget.load.then<void>((loaded) {
        final result = widget.settle?.call(loaded);
        if (result != null &&
            mounted &&
            (ModalRoute.of(context)?.isCurrent ?? false)) {
          Navigator.of(context).pop(result);
        }
      }, onError: widget.state.readFailed),
    );
  }

  @override
  Widget build(BuildContext context) => FutureBuilder<T>(
    future: widget.load,
    builder: (context, snapshot) {
      if (snapshot.data case final loaded?
          when widget.settle?.call(loaded) == null) {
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
