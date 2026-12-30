import 'package:flutter/widgets.dart';

import '../shortcuts/keymap.dart';
import 'title_bar.dart';

class const SystemKeys({super.key, required final Widget child})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => !controlLeads
      ? child
      : CallbackShortcuts(
          bindings: const {
            SingleActivator(.keyQ, control: true, includeRepeats: false):
                TitleBar.closeWindow,
            SingleActivator(.f11, includeRepeats: false):
                TitleBar.toggleFullScreen,
          },
          child: Shortcuts(
            shortcuts: const {
              SingleActivator(.keyY, control: true): RedoTextIntent(.keyboard),
            },
            child: child,
          ),
        );
}
