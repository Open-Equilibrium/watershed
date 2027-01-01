import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../controls.dart';
import '../../menu.dart';
import 'css_area_lines.dart';
import 'css_box.dart';
import 'css_control.dart';
import 'css_input.dart';
import 'css_kinds.dart';
import 'css_paste.dart';
import 'css_shape.dart';
import 'css_style.dart';
import 'css_suggestions.dart';
import 'css_value.dart';
import 'css_zoomed.dart';

class const CssField({
  super.key,
  required final Box box,
  required final String? name,
  required final CssInput input,
  required final TextShaper shaper,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    Widget zoomed(Widget child) => Zoomed(by: box.style.zoom, child: child);
    if (box.tag == 'select') return zoomed(_select());
    return switch (box.kind) {
      'checkbox' || 'radio' => _Tick(box: box, name: name, input: input),
      'range' => MergeSemantics(
        child: Semantics(
          label: name,
          child: zoomed(_Range(box: box, input: input)),
        ),
      ),
      _ => Semantics(
        label: name,
        child: _Text(box: box, input: input, shaper: shaper),
      ),
    };
  }

  Widget _select() {
    return MenuButton<String>(
      width: 200,
      fromChecked: true,
      returnTo: () => input.focusOf(box),
      enabled: input.focusable(box),
      entries: (choose) => [
        for (final option in optionsOf(box))
          if (option.heading)
            MenuHeading(option.label)
          else
            MenuRow(
              label: option.label,
              checked: option.chosen,
              onTap: option.off ? null : () => choose(option.value),
            ),
      ],
      onSelected: (choice) => input.changed(box, {'value': choice}),
      trigger: (open) {
        input.openers[box.token] = open;
        return Builder(
          builder: (context) => Semantics(
            container: true,
            expanded: open == null ? null : MenuOpen.of(context),
            button: true,
            enabled: open != null,
            label: name,
            value: labelOfChoice(box),
            onTap: open,
            child: Focus(
              focusNode: input.focusOf(box),
              canRequestFocus: open != null,
              onFocusChange: (on) => input.focused(box, on: on),
              child: GestureDetector(
                behavior: .opaque,
                excludeFromSemantics: true,
                onTap: open == null ? null : () => input.menus.once(open),
                child: const SizedBox.expand(),
              ),
            ),
          ),
        );
      },
    );
  }
}

class const _Text({
  required final Box box,
  required final CssInput input,
  required final TextShaper shaper,
}) extends StatefulWidget {
  @override
  State<_Text> createState() => _TextState();
}

class _TextState() extends State<_Text> implements CssTextControl {
  late final _text = _Written(this, _value);
  late final _focus = widget.input.focusOf(widget.box);
  late final _offers = Suggestions(
    offered: () => suggestionsOf(_input.now(widget.box), _text.text),
    onTake: (value) {
      _text.value = TextEditingValue(
        text: value,
        selection: .collapsed(offset: value.length),
      );
      _changed(value);
    },
  );
  late final _paste = CssPaste(_input, () => widget.box);
  final _scroll = ScrollController();
  final _across = ScrollController();
  TextSelection? _selection;
  int _sent = 0;

  CssInput get _input => widget.input;

  bool get _offered => widget.box.props['choices'] != null;

  String get _value {
    final props = _input.now(widget.box).props;
    return '${props['value'] ?? ''}';
  }

  @override
  void initState() {
    super.initState();
    _input.texts[widget.box.token] = this;
    _input.events.answered.addListener(_follow);
    _focus.addListener(_focused);
    _text.addListener(_moved);
    _scroll.addListener(_slid);
    _across.addListener(_slid);
  }

  void _moved() {
    final held = _text.selection;
    if (held == _selection || !held.isValid || !_focus.hasFocus) return;
    _selection = held;
    _input.selected(widget.box);
  }

  void _focused() {
    _input.focused(widget.box, on: _focus.hasFocus);
    if (!_long && !_focus.hasFocus) {
      slide(widget.box.style.rtl ? .infinity : 0, null);
    }
    _selection = null;
    _moved();
  }

  void _follow() {
    final value = _value;
    if (_input.events.answered.value < _sent || _text.text == value) {
      return;
    }
    final after = _text.text.length - math.max<int>(0, _text.selection.end);
    _text.value = TextEditingValue(
      text: value,
      selection: .collapsed(offset: math.max(0, value.length - after)),
    );
  }

  void _typed(String value) {
    _changed(value);
    if (_offered) _offers.show();
  }

  void _changed(String value) =>
      _sent = _input.changed(widget.box, {'value': value});

  @override
  Json get marks => {
    'from': math.max(0, _text.selection.start),
    'to': math.max(0, _text.selection.end),
  };

  @override
  bool get offering => _offers.open;

  @override
  bool takes(String key) => switch (key) {
    'ArrowUp' || 'ArrowDown' => widget.box.kind == 'number' || _offered,
    'Enter' || 'Escape' => offering,
    'Tab' => true,
    _ => false,
  };

  @override
  void select(int from, int to) {
    final length = _text.text.length;
    _text.selection = TextSelection(
      baseOffset: from.clamp(0, length),
      extentOffset: to.clamp(0, length),
    );
  }

  @override
  void place(Offset at) {
    final editor = _editor;
    final words = editor?.renderEditable;
    if (words == null || words.size.contains(words.globalToLocal(at))) {
      return _focus.requestFocus();
    }
    editor!.requestKeyboard();
    words.selectPositionAt(from: at, cause: .tap);
  }

  EditableTextState? get _editor =>
      _focus.context?.findAncestorStateOfType<EditableTextState>();

  @override
  bool scrolls(double by) {
    if (widget.box.tag != 'textarea' || !_scroll.hasClients) return false;
    final ScrollPosition(:pixels, :maxScrollExtent) = _scroll.position;
    return by > 0 ? pixels < maxScrollExtent - 0.5 : by < 0 && pixels > 0.5;
  }

  @override
  String get words => _text.text;

  @override
  Offset get scrolled =>
      _long ? Offset(_at(_across), _at(_scroll)) : Offset(_at(_scroll), 0);

  @override
  Size get range => _scroll.hasClients && _scroll.position.hasContentDimensions
      ? Size(_scroll.position.maxScrollExtent, 0)
      : .zero;

  bool get _long => widget.box.tag == 'textarea';

  static double _at(ScrollController held) =>
      held.hasClients && held.position.hasPixels ? held.offset : 0;

  @override
  void slide(double? left, double? top) {
    for (final (held, to) in [
      if (_long) ...[(_across, left), (_scroll, top)] else (_scroll, left),
    ]) {
      if (to == null || !held.hasClients) continue;
      held.jumpTo(to.clamp(0, held.position.maxScrollExtent));
    }
  }

  @override
  void shut() => _editor?.hideToolbar(false);

  void _slid() => _input.events.later(_input.now(widget.box), 'onScroll');

  @override
  bool get composing => _text.value.isComposingRangeValid;

  @override
  void write(String letter) {
    final held = _text.selection;
    final fixed = widget.box.props['readOnly'] == true;
    if (letter.isEmpty || !held.isValid || fixed) return;
    _editor?.userUpdateTextEditingValue(
      TextEditingValue(
        text: _text.text.replaceRange(held.start, held.end, letter),
        selection: .collapsed(offset: held.start + letter.length),
      ),
      .keyboard,
    );
  }

  @override
  void act(String key, {required bool shift}) {
    if (!mounted || _offered && _offers.act(key)) return;
    final held = _text.selection;
    switch (key) {
      case 'Enter' when _long:
        write('\n');
      case 'Enter':
        _input.submitted(widget.box);
      case 'Tab':
        _input.leave(widget.box, back: shift);
      case 'Escape':
        Actions.maybeInvoke(context, const DismissIntent());
      case 'ArrowUp' || 'ArrowDown' when widget.box.kind == 'number':
        _input.step(widget.box, key == 'ArrowUp' ? 1 : -1);
      case 'ArrowUp' || 'ArrowDown':
        final to = key == 'ArrowUp' ? 0 : _text.text.length;
        _text.selection = TextSelection(
          baseOffset: shift ? math.max(0, held.baseOffset) : to,
          extentOffset: to,
        );
    }
  }

  @override
  void didUpdateWidget(_Text old) {
    super.didUpdateWidget(old);
    _follow();
  }

  @override
  void dispose() {
    if (_input.texts[widget.box.token] == this) {
      _input.texts.remove(widget.box.token);
    }
    _input.events.answered.removeListener(_follow);
    _focus.removeListener(_focused);
    _offers.dispose();
    _scroll.dispose();
    _across.dispose();
    _text.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final box = widget.box;
    final long = box.tag == 'textarea';
    final (:style, :hint) = _dressed(long: long);
    final split = splitsDots(box, widget.shaper);
    final written = TextField(
      controller: _text,
      focusNode: _focus,
      scrollController: _scroll,
      enabled: !box.disabled,
      clipBehavior: .none,
      readOnly: box.props['readOnly'] == true,
      obscureText: box.kind == 'password',
      maxLines: long ? null : 1,
      expands: long && box.size.height > 0,
      textAlignVertical: long ? .top : null,
      textDirection: _way(box),
      textAlign: _side(box),
      style: split ? _unseenText(style) : style,
      cursorWidth: box.style.zoom,
      cursorColor: colourOf(box.style.map['caret-color']) ?? box.style.colour,
      inputFormatters: [
        if (box.kind == 'number')
          FilteringTextInputFormatter.allow(RegExp('[-+0-9.eE]')),
        if (box.props['maxLength'] case final num most when most >= 0)
          .withFunction((old, next) => _fit(old, next, most.toInt())),
      ],
      decoration: InputDecoration(
        isCollapsed: true,
        border: .none,
        hint: _hint(
          split && hint != null ? _unseenText(hint) : hint,
          long: long,
        ),
      ),
      onChanged: _typed,
      onTapOutside: (event) {
        if (!_input.owns(event)) _focus.unfocus();
      },
      contextMenuBuilder: _menu,
      onEditingComplete: long ? null : _text.clearComposing,
      onSubmitted: long ? null : (_) => _input.submitted(box),
    );
    final field = Actions(actions: _paste.actions, child: written);
    final lined = split
        ? CustomPaint(
            foregroundPainter: AreaLines(box, widget.shaper, _text, _scroll, (
              style: style,
              hint: hint,
              side: _side(box),
            )),
            child: field,
          )
        : _cuts && !long && box.kind != 'password'
        ? _cut(field, style)
        : field;
    final placed = Align(
      alignment: long ? .topLeft : .centerLeft,
      child: _unwrapped(lined, style, long: long),
    );
    final edged = long
        ? placed
        : ClipRect(
            clipper: _Edge(
              _focus,
              widget.shaper.strut(box.style).lead,
              caretGap + box.style.zoom,
            ),
            child: placed,
          );
    return _offered
        ? _offers.around(
            math.max(140, box.size.width / _input.scene.scale),
            edged,
          )
        : edged;
  }

  Widget _menu(BuildContext context, EditableTextState editor) =>
      ValueListenableBuilder(
        valueListenable: _input.menus.turn,
        builder: (context, turn, _) {
          if (turn == .usual) return _paste.menu(context, editor);
          if (turn == .refused) {
            WidgetsBinding.instance.addPostFrameCallback((_) {
              if (editor.mounted) editor.hideToolbar(false);
            });
          }
          return const SizedBox.shrink();
        },
      );

  Widget _unwrapped(Widget field, TextStyle style, {required bool long}) {
    final box = widget.box;
    if (!long || !box.style.nowrap) return field;
    return SingleChildScrollView(
      controller: _across,
      scrollDirection: .horizontal,
      reverse: box.style.rtl,
      clipBehavior: .none,
      child: ValueListenableBuilder(
        valueListenable: _text,
        builder: (context, value, child) {
          final words = TextPainter(
            text: widget.shaper.written(
              value.text.isEmpty ? box.word('placeholder') ?? '' : value.text,
              box.style,
              style,
            ),
            textDirection: _way(box),
          )..layout();
          final wide = words.width + caretGap + box.style.zoom;
          words.dispose();
          return SizedBox(
            width: math.max(wide, box.contentRect.width),
            child: child,
          );
        },
        child: field,
      ),
    );
  }

  Widget? _hint(TextStyle? style, {required bool long}) {
    final box = widget.box;
    final text = box.word('placeholder');
    if (text == null) return null;
    return Opacity(
      opacity: box.placeholder!.opacity,
      child: ExcludeSemantics(
        child: _words(text, box.placeholder!, style!, long: long),
      ),
    );
  }

  bool get _cuts => widget.box.style.str('text-overflow') == 'ellipsis';

  Widget _cut(Widget field, TextStyle style) => ListenableBuilder(
    listenable: .merge([_focus, _text]),
    child: field,
    builder: (context, child) {
      final cut = !_focus.hasFocus && _text.text.isNotEmpty;
      final own = widget.box.style;
      return Stack(
        children: [
          Opacity(
            opacity: cut ? 0 : 1,
            alwaysIncludeSemantics: true,
            child: child,
          ),
          if (cut)
            Positioned.fill(
              child: IgnorePointer(
                child: ExcludeSemantics(
                  child: _words(_text.text, own, style, long: false),
                ),
              ),
            ),
        ],
      );
    },
  );

  Widget _words(
    String text,
    CssStyle own,
    TextStyle style, {
    required bool long,
  }) {
    final box = widget.box;
    return Padding(
      padding: .only(right: caretGap + box.style.zoom),
      child: Text.rich(
        widget.shaper.written(text, own, style),
        textDirection: _way(box),
        textAlign: _side(box),
        maxLines: long ? null : 1,
        softWrap: long,
        overflow: _cuts ? .ellipsis : .clip,
      ),
    );
  }

  ({TextStyle style, TextStyle? hint}) _dressed({required bool long}) {
    final (box, shaper) = (widget.box, widget.shaper);
    final height = long
        ? shaper.lineHeight(box.style) / math.max(box.style.fontSize, _least)
        : null;
    final fonts = shaper.ink.fonts;
    final own = box.style.text(fonts, height: height);
    return (
      style: own.copyWith(fontSize: math.max(own.fontSize!, _least)),
      hint: box.placeholder?.text(fonts, height: height),
    );
  }
}

final class _Written(final _TextState field, String text)
    extends TextEditingController {
  this : super(text: text);

  @override
  TextSpan buildTextSpan({
    required BuildContext context,
    TextStyle? style,
    required bool withComposing,
  }) => style == null || withComposing && value.isComposingRangeValid
      ? super.buildTextSpan(
          context: context,
          style: style,
          withComposing: withComposing,
        )
      : field.widget.shaper.written(text, field.widget.box.style, style);
}

const _least = 1 / 64;

TextStyle _unseenText(TextStyle style) => style.copyWith(
  color: _unseen,
  decorationColor: style.color,
  shadows: const [],
);

final class const _Edge(
  final FocusNode focus,
  final double lead,
  final double spare,
) extends CustomClipper<Rect> {
  this : super(reclip: focus);

  @override
  Rect getClip(Size size) => .fromLTRB(
    lead,
    -size.height,
    size.width + lead - (focus.hasFocus ? 0 : spare),
    size.height * 2,
  );

  @override
  bool shouldReclip(_Edge old) =>
      (old.focus, old.lead, old.spare) != (focus, lead, spare);
}

TextEditingValue _fit(TextEditingValue old, TextEditingValue next, int most) {
  final over = next.text.length - math.max<int>(most, old.text.length);
  if (over <= 0) return next;
  final end = next.selection.end;
  if (end < over) return old;
  final room = end - over;
  var at = 0;
  final held = old.selection.isValid ? old.selection.start : old.text.length;
  while (at < math.min(held, room) && old.text[at] == next.text[at]) {
    at++;
  }
  for (final letter in next.text.substring(at, end).characters) {
    if (at + letter.length > room) break;
    at += letter.length;
  }
  return TextEditingValue(
    text: next.text.replaceRange(at, end, ''),
    selection: .collapsed(offset: at),
  );
}

TextDirection _way(Box box) => box.style.rtl ? .rtl : .ltr;

TextAlign _side(Box box) => switch (box.style.leaning) {
  0.5 => .center,
  1 => .right,
  _ => .left,
};

class const _Tick({
  required final Box box,
  required final String? name,
  required final CssInput input,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final round = box.kind == 'radio';
    final on = box.props['checked'] == true;
    return Semantics(
      checked: on,
      inMutuallyExclusiveGroup: round,
      label: name,
      onTap: box.disabled ? null : () => input.press(box),
      child: Focus(
        focusNode: input.focusOf(box),
        onFocusChange: (on) => input.focused(box, on: on),
        child: const SizedBox.expand(),
      ),
    );
  }
}

const _unseen = Color(0x00000000);

class const _UnseenThumb(final Box box) extends SliderComponentShape {
  @override
  Size getPreferredSize(bool isEnabled, bool isDiscrete) =>
      switch (box.inside(thumbTag)) {
        final thumb? => .square(thumb.size.width / box.style.zoom),
        null => const .square(16),
      };

  @override
  void paint(
    PaintingContext context,
    Offset center, {
    required Animation<double> activationAnimation,
    required Animation<double> enableAnimation,
    required bool isDiscrete,
    required TextPainter labelPainter,
    required RenderBox parentBox,
    required SliderThemeData sliderTheme,
    required TextDirection textDirection,
    required double value,
    required double textScaleFactor,
    required Size sizeWithOverflow,
  }) {}
}

class const _Range({required final Box box, required final CssInput input})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final least = number(box.props['min']);
    final most = number(box.props['max'], 100);
    final free = box.props['step'] == 'any';
    final given = number(box.props['step'], 1);
    final step = given > 0 ? given : 1;
    String text(double value) =>
        value == value.roundToDouble() ? '${value.round()}' : '$value';
    return SliderTheme(
      data: SliderThemeData(
        trackHeight: 8,
        activeTrackColor: _unseen,
        inactiveTrackColor: _unseen,
        disabledActiveTrackColor: _unseen,
        disabledInactiveTrackColor: _unseen,
        tickMarkShape: .noTickMark,
        thumbColor: _unseen,
        disabledThumbColor: _unseen,
        overlayShape: const RoundSliderOverlayShape(overlayRadius: 0),
        thumbShape: _UnseenThumb(box),
      ),
      child: RotatedBox(
        quarterTurns: box.style.upended ? 1 : 0,
        child: Directionality(
          textDirection: _way(box),
          child: Slider(
            focusNode: input.focusOf(box),
            min: least,
            max: most > least ? most : least + 1,
            value: number(
              box.props['value'],
              least,
            ).clamp(least, most > least ? most : least + 1),
            divisions: !free && (most - least) / step < 1000
                ? ((most - least) / step).round().clamp(1, 1000)
                : null,
            semanticFormatterCallback: text,
            onChanged: box.disabled
                ? null
                : (value) => input.menus.once(
                    () => input.changed(box, {'value': text(value)}),
                  ),
          ),
        ),
      ),
    );
  }
}
