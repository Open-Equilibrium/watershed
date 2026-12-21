import 'package:flutter/widgets.dart';

extension AfterBuild on State {
  void afterBuild(VoidCallback run) =>
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) run();
      });
}
