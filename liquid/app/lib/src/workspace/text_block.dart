import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../editing/text_change.dart';
import '../rust/api/workspace.dart';
import '../text.dart';
import 'undo_scope.dart' show LiveFocusNode;
import 'page_block.dart';
import 'page_views.dart';
import 'page_writing.dart';
import 'section/section_model.dart' as section;
import 'workspace_state.dart';

abstract class TextBlockState<T extends PageBlock>(
  final BridgeQueryKind _query,
  final String _label,
) extends State<T> implements CaretRect {
  final fieldKey = GlobalKey();
  late final focus = LiveFocusNode(
    debugLabel: _label,
    onKeyEvent: (_, event) => onKey(event),
  );
  late TextEditingController controller = createController(.empty);
  late final BlockWatch _watch;
  String? _stored;
  PageDraft? _draft;
  final _loaded = ValueNotifier(false);
  int _reads = 0;
  bool _quiet = false;
  late final VoidCallback _finished;

  bool get loaded => _loaded.value;
  bool get composing => !controller.value.composing.isCollapsed;

  TextEditingController createController(TextEditingValue value) =>
      .fromValue(value);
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
    _finished = widget.views.state.finishing.add(typed);
    widget.views.caret.addListener(takeCaret);
    _watch = BlockWatch(widget.views, widget.view.block, _read, _report);
  }

  @override
  void dispose() {
    if (loaded && controller.text != _stored) _send(controller.text);
    _finished();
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
    if (_draft?.writing != null) return;
    final read = ++_reads;
    final views = widget.views;
    final block = widget.view.block;
    final clean = views.pending(block) == 0;
    final sent = views.sent(block);
    final announced = _watch.seen.announced;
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
    if (!mounted || read != _reads || text == null || _draft?.writing != null) {
      return;
    }
    if (_stored != null &&
        (!clean || views.pending(block) > 0 || sent != views.sent(block))) {
      return;
    }
    _watch.seen.shows(announced);
    final from = _stored;
    _stored = text;
    _draft = PageDraft(
      views,
      block,
      widget.view.id,
      kind: _query,
      base: text,
      version: answer.drawnFrom.single.seq + 1,
    )..seen = _watch.seen;
    setState(() {
      if (composing && from != null) {
        if (text != from) showValue(joined(from, controller.value, text).value);
      } else if (controller.text != text) {
        showValue(joined(controller.text, controller.value, text).value);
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
    if (text == stored) return;
    _stored = text;
    final (:start, :removed, :inserted) = changeBetween(stored, text);
    _draft!.send([
      section.edit(
        .splice,
        at: start,
        end: start + removed.length,
        text: inserted,
      ),
    ]);
  }

  KeyEventResult moveAtEdge(
    LogicalKeyboardKey key,
    int? index, {
    VoidCallback? beforeMove,
  }) {
    final TextEditingValue(:selection, :text) = controller.value;
    if (index == null || !selection.isValid || !selection.isCollapsed) {
      return .ignored;
    }
    final at = selection.baseOffset;
    final by = switch (key) {
      .arrowUp when !text.substring(0, at).contains('\n') => -1,
      .arrowLeft when at == 0 => -1,
      .arrowDown when !text.substring(at).contains('\n') => 1,
      .arrowRight when at == text.length => 1,
      _ => 0,
    };
    return by != 0 &&
            widget.views.stepCaret(
              index,
              by,
              below: key == .arrowDown,
              beforeMove: beforeMove,
            )
        ? .handled
        : .ignored;
  }
}
