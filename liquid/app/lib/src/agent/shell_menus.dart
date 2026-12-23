import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../shortcuts/keymap.dart';

class const AppMenuBar({
  super.key,
  required final ShortcutSettings keys,
  required final Map<Command, VoidCallback> actions,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    if (defaultTargetPlatform != .macOS) return child;
    PlatformMenuItem item(Command command) => PlatformMenuItem(
      label: command.label,
      shortcut: keys.menu(command)?.menuShortcut,
      onSelected: actions[command],
    );
    PlatformMenuItem provided(PlatformProvidedMenuItemType type) =>
        PlatformProvidedMenuItem(type: type);
    return PlatformMenuBar(
      menus: [
        PlatformMenu(
          label: 'Liquid',
          menus: [
            PlatformMenuItemGroup(members: [provided(.about)]),
            PlatformMenuItemGroup(members: [item(.settings)]),
            PlatformMenuItemGroup(
              members: [
                provided(.hide),
                provided(.hideOtherApplications),
                provided(.showAllApplications),
              ],
            ),
            provided(.quit),
          ],
        ),
        PlatformMenu(
          label: 'Tab',
          menus: [
            PlatformMenuItemGroup(members: [item(.newTab), item(.reopenTab)]),
            PlatformMenuItemGroup(
              members: [item(.nextTab), item(.previousTab)],
            ),
            PlatformMenuItemGroup(members: [item(.closeTab)]),
          ],
        ),
        PlatformMenu(label: 'Page', menus: [item(.newPage)]),
        PlatformMenu(
          label: 'Thread',
          menus: [item(.newSession), item(.newBuiltInThread)],
        ),
        PlatformMenu(
          label: 'View',
          menus: [
            PlatformMenuItemGroup(
              members: [
                item(.toggleSidebar),
                item(.diff),
                item(.terminal),
                item(.usage),
                item(.sessionDetails),
              ],
            ),
            PlatformMenuItemGroup(members: [item(.focusInput)]),
            provided(.toggleFullScreen),
          ],
        ),
        PlatformMenu(
          label: 'Window',
          menus: [provided(.minimizeWindow), provided(.zoomWindow)],
        ),
      ],
      child: child,
    );
  }
}
