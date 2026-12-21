import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../menu.dart';
import '../highlight.dart';
import '../text.dart';
import '../rust/api/workspace.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'text_block.dart';
import 'page_block.dart';
import 'page_views.dart';
import 'paste.dart' show writeClipboard;
import 'workspace_state.dart';

const codeLanguages = [
  ('', 'Plain text'),
  ('bash', 'Bash'),
  ('c', 'C'),
  ('cpp', 'C++'),
  ('csharp', 'C#'),
  ('css', 'CSS'),
  ('dart', 'Dart'),
  ('go', 'Go'),
  ('html', 'HTML'),
  ('java', 'Java'),
  ('javascript', 'JavaScript'),
  ('json', 'JSON'),
  ('kotlin', 'Kotlin'),
  ('markdown', 'Markdown'),
  ('python', 'Python'),
  ('ruby', 'Ruby'),
  ('rust', 'Rust'),
  ('sql', 'SQL'),
  ('swift', 'Swift'),
  ('toml', 'TOML'),
  ('typescript', 'TypeScript'),
  ('yaml', 'YAML'),
];

String languageLabel(String language) =>
    codeLanguages.where((known) => known.$1 == language).firstOrNull?.$2 ??
    language;

const codeLines = 24;

const _indent = '  ';

int _lineStart(String text, int at) =>
    at == 0 ? 0 : text.lastIndexOf('\n', at - 1) + 1;

TextEditingValue newLine(TextEditingValue value) {
  final TextEditingValue(:text, :selection) = value;
  final start = _lineStart(text, selection.start);
  final indent = RegExp(r'^[ \t]*')
      .stringMatch(text.substring(start, selection.start))!;
  final insert = '\n$indent';
  return TextEditingValue(
    text: text.replaceRange(selection.start, selection.end, insert),
    selection: TextSelection.collapsed(offset: selection.start + insert.length),
  );
}

TextEditingValue indentLines(TextEditingValue value, {required bool out}) {
  var TextEditingValue(:text, :selection) = value;
  var (start, end) = (selection.start, selection.end);
  final last = end > start && text.codeUnitAt(end - 1) == 0x0A ? end - 1 : end;
  final starts = [_lineStart(text, start)];
  for (
    var next = text.indexOf('\n', starts.last);
    next >= 0 && next < last;
    next = text.indexOf('\n', starts.last)
  ) {
    starts.add(next + 1);
  }
  int moved(int at, int line, int by) => by > 0
      ? (at >= line ? at + by : at)
      : (at > line ? at - math.min(-by, at - line) : at);
  for (final line in starts.reversed) {
    var by = _indent.length;
    if (out) {
      by = 0;
      while (by < _indent.length &&
          line + by < text.length &&
          text.codeUnitAt(line + by) == 0x20) {
        by++;
      }
      text = text.replaceRange(line, line + by, '');
      by = -by;
    } else {
      text = text.replaceRange(line, line, _indent);
    }
    (start, end) = (moved(start, line, by), moved(end, line, by));
  }
  return TextEditingValue(
    text: text,
    selection: TextSelection(baseOffset: start, extentOffset: end),
  );
}

class CodeText extends TextEditingController {
  CodeText.fromValue(super.value, this.language) : super.fromValue();

  final String Function() language;

  @override
  TextSpan buildTextSpan({
    required BuildContext context,
    TextStyle? style,
    required bool withComposing,
  }) {
    if (withComposing && !value.composing.isCollapsed) {
      return super.buildTextSpan(
        context: context,
        style: style,
        withComposing: withComposing,
      );
    }
    return highlight(context, text, language: language());
  }
}

class CodeBlock extends PageBlock {
  const CodeBlock({
    super.key,
    required super.views,
    required super.view,
    required this.index,
  });

  final int index;

  @override
  State<CodeBlock> createState() => _CodeBlockState();
}

class _CodeBlockState extends TextBlockState<CodeBlock> {
  _CodeBlockState() : super(BridgeQueryKind.code, 'Code Block');

  String _language = '';
  @override
  TextEditingController createController(TextEditingValue value) =>
      CodeText.fromValue(value, () => _language);

  @override
  void received(BridgeAnswer answer, String? previous) =>
      _language = answer.language ?? '';
  final _picker = OverlayPortalController();
  final _search = TextEditingController();
  late final _searchFocus = FocusNode(
    debugLabel: 'Language search',
    onKeyEvent: (_, event) => _pickerKey(event),
  );
  int _chosen = 0;

  @override
  void initState() {
    super.initState();
    widget.views.state.finishing.add(typed);
    focus.addListener(_redraw);
    widget.views.ready.addListener(_redraw);
  }

  @override
  void dispose() {
    widget.views.state.finishing.remove(typed);
    widget.views.ready.removeListener(_redraw);
    _search.dispose();
    _searchFocus.dispose();
    super.dispose();
  }

  void _redraw() {
    if (mounted) setState(() {});
  }

  @override
  void takeCaret() {
    final caret = widget.views.caret.value;
    if (caret == null ||
        caret.view != widget.view.id ||
        caret.kind != BridgeBlockKind.code ||
        !loaded) {
      return;
    }
    if (!_editable) {
      setState(() {});
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) takeCaret();
      });
      return;
    }
    widget.views.caret.value = null;
    focus.requestFocus();
    controller.selection = TextSelection.collapsed(
      offset: caret.offset.clamp(0, controller.text.length),
    );
    revealEditableCaret(fieldKey, controller);
  }

  bool get _editable => loaded && widget.views.ready.value;

  @override
  KeyEventResult onKey(KeyEvent event) {
    if (event is KeyUpEvent || composing || !loaded) {
      return KeyEventResult.ignored;
    }
    if (!widget.views.ready.value) return KeyEventResult.handled;
    final keys = HardwareKeyboard.instance;
    if (keys.isMetaPressed ||
        keys.isControlPressed ||
        keys.isAltPressed ||
        keys.logicalKeysPressed.contains(liquidKey)) {
      return KeyEventResult.ignored;
    }
    final value = controller.value;
    final selection = value.selection;
    if (!selection.isValid) return KeyEventResult.ignored;
    final key = event.logicalKey;
    if (key == LogicalKeyboardKey.tab) {
      edit(indentLines(value, out: keys.isShiftPressed));
      return KeyEventResult.handled;
    }
    if (keys.isShiftPressed) return KeyEventResult.ignored;
    final text = value.text;
    switch (key) {
      case LogicalKeyboardKey.enter || LogicalKeyboardKey.numpadEnter:
        edit(newLine(value));
      case LogicalKeyboardKey.escape:
        _leave();
      case LogicalKeyboardKey.backspace when text.isEmpty:
        unawaited(
          widget.views
              .turnIntoSection(widget.view, widget.index)
              .then<void>((_) {}, onError: (Object _) {}),
        );
      default:
        return moveAtEdge(key, widget.index);
    }
    return KeyEventResult.handled;
  }

  void _leave() {
    final below = widget.views.textFrom(widget.index + 1, 1);
    if (below == null) {
      focus.unfocus();
    } else {
      widget.views.moveCaret(Caret(below.id, 0));
    }
  }

  void _copy() => unawaited(writeClipboard(controller.text));

  List<(String, String)> get _choices {
    final typed = _search.text.toLowerCase();
    return [
      for (final language in codeLanguages)
        if (language.$2.toLowerCase().contains(typed)) language,
    ];
  }

  void _openPicker() {
    _search.clear();
    setState(
      () => _chosen = math.max(
        0,
        codeLanguages.indexWhere((known) => known.$1 == _language),
      ),
    );
    _picker.show();
    WidgetsBinding.instance.addPostFrameCallback(
      (_) => _searchFocus.requestFocus(),
    );
  }

  void _closePicker() {
    if (!_picker.isShowing) return;
    _picker.hide();
    focus.requestFocus();
    setState(() {});
  }

  void _choose((String, String) language) {
    _closePicker();
    if (language.$1 == _language) return;
    setState(() => _language = language.$1);
    write(
      mutation(
        BridgeMutationKind.setCodeLanguage,
        page: widget.views.page,
        block: widget.view.block,
        text: language.$1,
      ),
    );
  }

  Picker get _choiceKeys {
    final choices = _choices;
    return Picker(
      count: choices.length,
      chosen: _chosen,
      onChoose: (index) => setState(() => _chosen = index),
      onTake: (index) => _choose(choices[index]),
    );
  }

  KeyEventResult _pickerKey(KeyEvent event) {
    if (event is KeyUpEvent) return KeyEventResult.ignored;
    if (event.logicalKey != LogicalKeyboardKey.escape) {
      return _choiceKeys.key(event);
    }
    _closePicker();
    return KeyEventResult.handled;
  }

  Widget _pickerView(BuildContext context) {
    final ws = context.ws;
    final choices = _choices;
    return FloatingPanel(
      key: const Key('language picker'),
      width: 240,
      padding: const EdgeInsets.all(WsMetrics.space1),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.all(WsMetrics.space1),
            child: TextField(
              key: const Key('language search'),
              controller: _search,
              focusNode: _searchFocus,
              onChanged: (_) => setState(() => _chosen = 0),
              style: TextStyle(fontSize: WsMetrics.fsUi, color: ws.text),
              decoration: InputDecoration(
                isDense: true,
                hintText: 'Search',
                hintStyle: TextStyle(color: ws.textFaint),
                prefixIcon: Icon(
                  LucideIcons.search,
                  size: WsMetrics.iconSm,
                  color: ws.textFaint,
                ),
                contentPadding: const EdgeInsets.symmetric(
                  horizontal: WsMetrics.space3,
                  vertical: WsMetrics.space2,
                ),
                border: OutlineInputBorder(
                  borderRadius: BorderRadius.circular(WsMetrics.radius),
                ),
              ),
            ),
          ),
          Flexible(
            child: _choiceKeys.menu(
              (index, take) => MenuRow(
                label: choices[index].$2,
                checked: choices[index].$1 == _language,
                onTap: take,
              ),
            ),
          ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final header = Container(
      height: _headerHeight,
      padding: const EdgeInsetsDirectional.only(
        start: WsMetrics.space4,
        end: WsMetrics.space2,
      ),
      decoration: BoxDecoration(
        border: Border(bottom: BorderSide(color: ws.border)),
      ),
      child: Row(
        spacing: WsMetrics.space3,
        children: [
          Icon(LucideIcons.code, size: WsMetrics.iconMd, color: ws.textMuted),
          AnchoredMenu(
            controller: _picker,
            height: 360,
            onTapOutside: (_) => _closePicker(),
            menu: _pickerView,
            child: MouseRegion(
              cursor: SystemMouseCursors.click,
              child: GestureDetector(
                key: const Key('code language'),
                onTap: _openPicker,
                child: Text(
                  languageLabel(_language),
                  style: TextStyle(
                    fontSize: WsMetrics.fsCompact,
                    fontWeight: WsMetrics.fwSemibold,
                    color: ws.text,
                  ),
                ),
              ),
            ),
          ),
          Expanded(
            child: Text(
              '· snippet, never runs',
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: WsMetrics.fsCompact,
                color: ws.textFaint,
              ),
            ),
          ),
          MenuButton<VoidCallback>(
            key: const Key('code options'),
            tooltip: 'More actions',
            icon: LucideIcons.ellipsis,
            end: true,
            onSelected: (run) => run(),
            entries: (choose) => [
              MenuRow(
                key: const Key('copy code'),
                icon: LucideIcons.copy,
                label: 'Copy',
                onTap: () => choose(_copy),
              ),
            ],
          ),
        ],
      ),
    );
    final mono = codeStyle(context);
    final code = !loaded
        ? const LoadingRow()
        : ListenableBuilder(
            listenable: controller,
            builder: (context, _) => LayoutBuilder(
              builder: (context, constraints) {
                final width = measureText(
                  controller.text,
                  mono,
                  MediaQuery.textScalerOf(context),
                ).width;
                return ConstrainedBox(
                  constraints: BoxConstraints(
                    maxHeight: codeLines * WsMetrics.lhCode,
                  ),
                  child: SingleChildScrollView(
                    child: SingleChildScrollView(
                      scrollDirection: Axis.horizontal,
                      child: SizedBox(
                        key: fieldKey,
                        width: math.max(
                          constraints.maxWidth,
                          width + WsMetrics.space2,
                        ),
                        child: TextField(
                          key: const Key('code'),
                          controller: controller,
                          focusNode: focus,
                          readOnly: !_editable,
                          maxLines: null,
                          keyboardType: TextInputType.multiline,
                          style: mono,
                          decoration: InputDecoration.collapsed(
                            hintText: 'Code',
                            hintStyle: mono.copyWith(color: ws.textFaint),
                          ),
                        ),
                      ),
                    ),
                  ),
                );
              },
            ),
          );
    return Container(
      margin: const EdgeInsets.symmetric(vertical: WsMetrics.space1),
      clipBehavior: Clip.antiAlias,
      decoration: BoxDecoration(
        color: ws.recess,
        borderRadius: BorderRadius.circular(WsMetrics.radius),
        border: Border.all(color: ws.border),
        boxShadow: focus.hasFocus ? focusRing(ws) : null,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          header,
          Padding(
            padding: const EdgeInsets.fromLTRB(14, 10, 14, WsMetrics.space4),
            child: code,
          ),
        ],
      ),
    );
  }
}

const double _headerHeight = 34;
