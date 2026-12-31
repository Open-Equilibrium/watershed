import 'package:flutter/widgets.dart';

extension AfterBuild on State {
  void afterBuild(VoidCallback run) =>
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) run();
      });
}

mixin FocusOnOpen<T extends StatefulWidget> on State<T> {
  FocusNode get initialFocus;

  @override
  void initState() {
    super.initState();
    afterBuild(initialFocus.requestFocus);
  }

  @override
  void dispose() {
    initialFocus.dispose();
    super.dispose();
  }
}
