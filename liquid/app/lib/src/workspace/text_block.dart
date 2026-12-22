import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../editing/text_change.dart';
import '../rust/api/workspace.dart';
import '../text.dart';
import 'history_dialog.dart' show LiveFocusNode;
import 'page_block.dart';
import 'page_views.dart';
import 'text_edit.dart';
import 'workspace_state.dart';

abstract class TextBlockState<T extends PageBlock> extends State<T>
    implements CaretRect {
  TextBlockState(this._query, this._label);

  final BridgeQueryKind _query;
  final String _label;
  final fieldKey = GlobalKey();
  late final focus = LiveFocusNode(
    debugLabel: _label,
    onKeyEvent: (_, event) => onKey(event),
  );
  late TextEditingController controller = createController(
    TextEditingValue.empty,
  );
  late final BlockWatch _watch;
  String? _stored;
  String? _acknowledged;
  final _loaded = ValueNotifier(false);
  int _reads = 0;
  var _edits = EditChain();
  bool _quiet = false;

  bool get loaded => _loaded.value;
  bool get composing => !controller.value.composing.isCollapsed;

  TextEditingController createController(TextEditingValue value) =>
      TextEditingController.fromValue(value);
  KeyEventResult onKey(KeyEvent event);
  void takeCaret();
  void received(BridgeAnswer answer) {}

  @override
  Rect? caretRect() => editableCaretRect(fieldKey, controller);

  @override
  void initState() {
    super.initState();
    _loaded.addListener(takeCaret);
    controller.addListener(typed);
    widget.views.state.finishing.add(typed);
    widget.views.caret.addListener(takeCaret);
    _watch = BlockWatch(widget.views, widget.view.block, _read, _report);
  }

  @override
  void dispose() {
    if (loaded && controller.text != _stored) _send(controller.text);
    widget.views.state.finishing.remove(typed);
    widget.views.caret.removeListener(takeCaret);
    _loaded.dispose();
    _watch.dispose();
    controller.dispose();
    focus.dispose();
    super.dispose();
  }

  void _report(Object error) {
    if (mounted) widget.views.state.readFailed(error);
  }

  Future<void> _read() async {
    final read = ++_reads;
    final views = widget.views;
    final block = widget.view.block;
    final clean = views.pending(block) == 0;
    final sent = views.sent(block);
    final BridgeAnswer answer;
    try {
      answer = await views.state.read(
        query(_query, page: views.page, block: block),
      );
    } on Object catch (error) {
      _report(error);
      return;
    }
    final text = answer.text;
    if (!mounted || read != _reads || text == null) return;
    if (_stored != null &&
        (!clean || views.pending(block) > 0 || sent != views.sent(block))) {
      return;
    }
    final from = _acknowledged;
    _acknowledged = _stored = text;
    _edits = EditChain();
    setState(() {
      if (composing && from != null) {
        if (text != from) showValue(joined(from, controller.value, text));
      } else if (controller.text != text) {
        showValue(
          TextEditingValue(
            text: text,
            selection: TextSelection.collapsed(
              offset: controller.selection.baseOffset.clamp(0, text.length),
            ),
          ),
        );
      }
      received(answer);
    });
    _loaded.value = true;
  }

  void showValue(TextEditingValue value) {
    controller = adoptController(
      controller,
      listener: typed,
      create: (_) => createController(value),
    );
  }

  void edit(TextEditingValue value) {
    _quiet = true;
    controller.value = value;
    _quiet = false;
    _send(value.text);
  }

  void typed() {
    if (_quiet || !loaded || (composing && !widget.views.state.quitting)) {
      return;
    }
    _send(controller.text);
  }

  void _send(String text) {
    final stored = _stored!;
    if (_edits.refused != null) {
      unawaited(_read());
      return;
    }
    if (text == stored) return;
    _stored = text;
    widget.views
        .write(textEdit(widget.views.page, widget.view.block, stored, text), [
          widget.view.block,
        ], chain: _edits)
        .then((_) => _acknowledged = text)
        .ignore();
  }

  KeyEventResult moveAtEdge(
    LogicalKeyboardKey key,
    int? index, {
    VoidCallback? beforeMove,
  }) {
    final TextEditingValue(:selection, :text) = controller.value;
    if (index == null || !selection.isValid || !selection.isCollapsed) {
      return KeyEventResult.ignored;
    }
    final at = selection.baseOffset;
    final by = switch (key) {
      LogicalKeyboardKey.arrowUp when !text.substring(0, at).contains('\n') =>
        -1,
      LogicalKeyboardKey.arrowLeft when at == 0 => -1,
      LogicalKeyboardKey.arrowDown when !text.substring(at).contains('\n') => 1,
      LogicalKeyboardKey.arrowRight when at == text.length => 1,
      _ => 0,
    };
    return by != 0 &&
            widget.views.stepCaret(
              index,
              by,
              below: key == LogicalKeyboardKey.arrowDown,
              beforeMove: beforeMove,
            )
        ? KeyEventResult.handled
        : KeyEventResult.ignored;
  }
}
