import 'package:flutter/material.dart';

import '../controls.dart' show FloatingPanel;
import '../menu.dart' show AnchoredMenu;
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../told.dart';
import 'key_pastes.dart';

const _noteWidth = 280.0;
const _noteHeight = 90.0;

class const NameKeys({
  super.key,
  required final Widget Function(KeyFormatter keys) builder,
}) extends StatefulWidget {
  @override
  State<NameKeys> createState() => _NameKeysState();
}

class _NameKeysState() extends State<NameKeys> {
  final _note = OverlayPortalController();

  @override
  Widget build(BuildContext context) => AnchoredMenu(
    controller: _note,
    width: _noteWidth,
    height: _noteHeight,
    menu: (context) => IgnorePointer(
      child: FloatingPanel(
        width: _noteWidth,
        padding: const .all(WsMetrics.space3),
        child: Told(
          keyLeftOut,
          child: Text(keyLeftOut, style: smallStyle(context.ws.warning)),
        ),
      ),
    ),
    child: Focus(
      canRequestFocus: false,
      skipTraversal: true,
      onFocusChange: (focused) {
        if (!focused) _note.hide();
      },
      child: WithoutKeys(onLeftOut: _note.show, builder: widget.builder),
    ),
  );
}

class const NameText({
  super.key,
  final Key? field,
  required final TextEditingController controller,
  final FocusNode? focusNode,
  final TextStyle? style,
  final InputDecoration? decoration = const InputDecoration(),
  final bool enabled = true,
  final bool autofocus = false,
  final bool? selectAllOnFocus,
  final ValueChanged<String>? onChanged,
  final ValueChanged<String>? onSubmitted,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => NameKeys(
    builder: (keys) => TextField(
      key: field,
      controller: controller,
      focusNode: focusNode,
      style: style,
      decoration: decoration,
      enabled: enabled,
      autofocus: autofocus,
      selectAllOnFocus: selectAllOnFocus,
      onChanged: onChanged,
      onSubmitted: onSubmitted,
      inputFormatters: [keys],
      contextMenuBuilder: keys.menu,
    ),
  );
}
