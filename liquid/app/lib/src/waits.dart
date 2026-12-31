import 'package:flutter/widgets.dart';

mixin Waits<T extends StatefulWidget> on State<T> {
  var waiting = false;
  String? problem;

  Future<bool> waitFor(
    Future<void> Function() work, {
    String Function(Object error)? failed,
    void Function(Object error)? unseen,
  }) async {
    if (waiting) return false;
    setState(() {
      waiting = true;
      problem = null;
    });
    Object? refused;
    try {
      await work();
    } on Object catch (error) {
      refused = error;
      if (!mounted) unseen?.call(error);
    }
    waiting = false;
    if (refused case final error?) problem = failed?.call(error) ?? '$error';
    if (mounted) setState(() {});
    return refused == null;
  }
}
