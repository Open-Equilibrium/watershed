import 'dart:async';

import 'package:flutter/widgets.dart';

import '../../controls.dart';
import '../../menu.dart';
import '../../theme/theme.dart';
import '../../theme/tokens.g.dart';
import '../../told.dart';
import 'css_box.dart';

typedef Note = ({Object token, String text});

class const CssNote({
  super.key,
  required final Box box,
  required final ValueNotifier<Note?> note,
  required final Widget child,
}) extends StatefulWidget {
  @override
  State<CssNote> createState() => _CssNoteState();
}

class _CssNoteState() extends State<CssNote> {
  final _shown = OverlayPortalController();
  Timer? _over;
  var _text = '';

  @override
  void initState() {
    super.initState();
    widget.note.addListener(_noted);
  }

  @override
  void dispose() {
    _over?.cancel();
    widget.note.removeListener(_noted);
    super.dispose();
  }

  void _noted() {
    _over?.cancel();
    final note = widget.note.value;
    if (note?.token != widget.box.token) {
      if (_shown.isShowing) _shown.hide();
      return;
    }
    setState(() => _text = note!.text);
    _shown.show();
    final time = Duration(milliseconds: (_text.length * 50).clamp(5000, 30000));
    _over = Timer(time, () => widget.note.value = null);
  }

  @override
  Widget build(BuildContext context) => AnchoredMenu(
    controller: _shown,
    menu: (context) => IgnorePointer(
      child: FloatingPanel(
        constraints: const BoxConstraints(maxWidth: 300),
        padding: const .all(WsMetrics.space2),
        child: Told(
          _text,
          child: Text(
            _text,
            style: TextStyle(fontSize: WsMetrics.fsUi, color: context.ws.text),
          ),
        ),
      ),
    ),
    child: widget.child,
  );
}
