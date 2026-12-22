import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../shortcuts/keymap.dart';

class AppMenuBar extends StatelessWidget {
  const AppMenuBar({
    super.key,
    required this.keys,
    required this.actions,
    required this.child,
  });

  final ShortcutSettings keys;
  final Map<Command, VoidCallback> actions;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    if (defaultTargetPlatform != TargetPlatform.macOS) return child;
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
            PlatformMenuItemGroup(
              members: [provided(PlatformProvidedMenuItemType.about)],
            ),
            PlatformMenuItemGroup(members: [item(Command.settings)]),
            PlatformMenuItemGroup(
              members: [
                provided(PlatformProvidedMenuItemType.hide),
                provided(PlatformProvidedMenuItemType.hideOtherApplications),
                provided(PlatformProvidedMenuItemType.showAllApplications),
              ],
            ),
            provided(PlatformProvidedMenuItemType.quit),
          ],
        ),
        PlatformMenu(
          label: 'Tab',
          menus: [
            PlatformMenuItemGroup(
              members: [item(Command.newTab), item(Command.reopenTab)],
            ),
            PlatformMenuItemGroup(
              members: [item(Command.nextTab), item(Command.previousTab)],
            ),
            PlatformMenuItemGroup(members: [item(Command.closeTab)]),
          ],
        ),
        PlatformMenu(label: 'Page', menus: [item(Command.newPage)]),
        PlatformMenu(
          label: 'Thread',
          menus: [item(Command.newSession), item(Command.newBuiltInThread)],
        ),
        PlatformMenu(
          label: 'View',
          menus: [
            PlatformMenuItemGroup(
              members: [
                item(Command.toggleSidebar),
                item(Command.diff),
                item(Command.terminal),
                item(Command.usage),
                item(Command.sessionDetails),
              ],
            ),
            PlatformMenuItemGroup(members: [item(Command.focusInput)]),
            provided(PlatformProvidedMenuItemType.toggleFullScreen),
          ],
        ),
        PlatformMenu(
          label: 'Window',
          menus: [
            provided(PlatformProvidedMenuItemType.minimizeWindow),
            provided(PlatformProvidedMenuItemType.zoomWindow),
          ],
        ),
      ],
      child: child,
    );
  }
}
