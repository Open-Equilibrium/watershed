import 'package:flutter/material.dart';

import '../controls.dart';
import '../drop_hint.dart';
import '../theme/theme.dart';
import 'rail.dart';

const sheetGap = 48.0;
const listBesideFrom = 768.0;
const sidebarBesideFrom = listBesideFrom + railWidth;
const panelBesideFrom = 980 + railWidth;

class const Covered({
  super.key,
  required final bool covered,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ExcludeFocus(
    excluding: covered,
    child: ExcludeSemantics(
      excluding: covered,
      child: DropScope(
        blocked: covered || DropScope.blockedOf(context),
        child: child,
      ),
    ),
  );
}

class const SidebarOver({
  super.key,
  required final VoidCallback onClose,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return LargeDialog(
      onClose: onClose,
      alignment: AlignmentDirectional.centerStart,
      child: Padding(
        padding: const EdgeInsetsDirectional.only(end: sheetGap),
        child: Semantics(
          container: true,
          explicitChildNodes: true,
          scopesRoute: true,
          namesRoute: true,
          label: 'Sidebar',
          child: DecoratedBox(
            decoration: BoxDecoration(color: ws.chrome, boxShadow: ws.shadow),
            child: child,
          ),
        ),
      ),
    );
  }
}
