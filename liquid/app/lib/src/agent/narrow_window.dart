import 'package:flutter/material.dart';

import '../controls.dart';
import '../theme/theme.dart';
import 'rail.dart';

const listBesideFrom = 768.0;
const sidebarBesideFrom = listBesideFrom + railWidth;
const panelBesideFrom = 980 + railWidth;

typedef WindowRoom = ({bool sidebar, bool panel});

class const WindowRoomBuilder({
  super.key,
  required final Widget Function(WindowRoom room) builder,
}) extends StatefulWidget {
  @override
  State<WindowRoomBuilder> createState() => _WindowRoomBuilderState();
}

class _WindowRoomBuilderState() extends State<WindowRoomBuilder> {
  WindowRoom? _room;
  Widget? _built;

  @override
  void didUpdateWidget(WindowRoomBuilder old) {
    super.didUpdateWidget(old);
    _built = null;
  }

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) {
      final room = (
        sidebar: box.maxWidth >= sidebarBesideFrom,
        panel: box.maxWidth >= panelBesideFrom,
      );
      if (_built == null || room != _room) _built = widget.builder(room);
      _room = room;
      return _built!;
    },
  );
}

class const Covered({
  super.key,
  required final bool covered,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ExcludeFocus(
    excluding: covered,
    child: ExcludeSemantics(excluding: covered, child: child),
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
    );
  }
}
