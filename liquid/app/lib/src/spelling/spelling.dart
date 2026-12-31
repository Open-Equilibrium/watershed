import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';

import '../editing/line_field.dart';
import '../editing/lines.dart';
import '../editing/markdown_lines.dart';
import '../editing/spell_checker.dart';
import '../editing/text_change.dart';
import '../menu.dart';
import '../pasted_keys/key_pastes.dart';
import '../shortcuts/keymap.dart';
import '../theme/theme.dart';
import '../under_key.dart';
import 'spelling_menu.dart';

typedef Exclusions = Iterable<TextRange>? Function(int line);
typedef Choices = List<MenuEntry> Function(ValueChanged<VoidCallback> choose);

final _skip = RegExp(
  r'`[^`]*`|\$[^$]+\$|\[[^\[\]]*\]\([^)]*\)|(?<!\S)\S*(?:[@_/]|[\p{L}]\.[\p{L}]|\d)\S*',
  unicode: true,
);

String _masked(String text, Iterable<TextRange> excluded) {
  if (excluded.isNotEmpty) {
    final units = text.codeUnits.toList();
    for (final range in excluded) {
      units.fillRange(range.start, range.end, 32);
    }
    text = String.fromCharCodes(units);
  }
  return text;
}

String prose(String text, Iterable<TextRange> excluded) => _masked(
  text,
  excluded,
).replaceAllMapped(_skip, (match) => ' ' * (match.end - match.start));

Future<void> announceSpelling(
  BuildContext context,
  String word,
  String? language,
) async {
  final guesses = await checker.guesses(word, language);
  if (context.mounted) {
    await SemanticsService.sendAnnouncement(
      View.of(context),
      '$word, misspelled, ${guesses.length} suggestion${guesses.length == 1 ? '' : 's'}',
      Directionality.of(context),
    );
  }
}

class const Spelling({
  super.key,
  required final TextEditingController text,
  final FocusNode? focus,
  final GlobalKey<LineFieldState>? lines,
  final Listenable? formatting,
  final KeyFormatter? keys,
  final Exclusions? exclude,
  final Iterable<TextRange> Function(String)? tokens,
  final void Function(TextRange, String)? correct,
  final Future<void> Function(Offset, Choices)? menu,
  final int? pageIndex,
  required final Widget Function(SpellingState spelling) builder,
}) extends StatefulWidget {
  @override
  State<Spelling> createState() => SpellingState();
}

class SpellingState() extends State<Spelling> {
  final _own = FocusNode();
  FocusNode get focus => widget.focus ?? _own;
  TextEditingController get _text => widget.text;
  LineFieldState? get _field => widget.lines?.currentState;
  final _cache = <String, List<Misspelling>>{};
  final _paragraphs = <int, String>{};
  List<Misspelling> _hits = const [];
  Timer? _timer;
  String? _language;
  int _revision = 0;
  bool _menu = false;
  late String _before;
  int? _typing;
  bool get _active =>
      (focus.hasFocus || _menu) &&
      _text.value.composing.isCollapsed &&
      checker.available(_language);

  @override
  void initState() {
    super.initState();
    checker.addListener(_reset);
    _listen(widget);
    _schedule();
  }

  void _listen(Spelling field) {
    _before = field.text.text;
    (field.focus ?? _own).addListener(_focused);
    field.text.addListener(_edited);
    field.formatting?.addListener(_formatted);
  }

  void _stop(Spelling field) {
    (field.focus ?? _own).removeListener(_focused);
    field.text.removeListener(_edited);
    field.formatting?.removeListener(_formatted);
    _timer?.cancel();
    _revision++;
  }

  @override
  void didUpdateWidget(Spelling oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.text != oldWidget.text ||
        widget.focus != oldWidget.focus ||
        widget.formatting != oldWidget.formatting) {
      _stop(oldWidget);
      _listen(widget);
      _reset();
    }
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final language = context
        .dependOnInheritedWidgetOfExactType<PageLanguage>()
        ?.language;
    if (language != _language) {
      _language = language;
      _reset();
    }
  }

  @override
  void dispose() {
    _stop(widget);
    checker.removeListener(_reset);
    _own.dispose();
    super.dispose();
  }

  void changed(Lines lines, LineSplice? splice) {
    if (splice == null || splice.removed + splice.added > 0) {
      _paragraphs.clear();
    } else {
      _paragraphs.remove(splice.line);
    }
  }

  void _formatted() {
    _clear();
    _paragraphs.clear();
    _schedule();
  }

  void _reset() {
    _cache.clear();
    _formatted();
  }

  void _focused() {
    if (_menu) return;
    if (!focus.hasFocus) {
      _typing = null;
      return _reset();
    }
    _schedule();
  }

  void _clear() {
    if (_hits.isNotEmpty) setState(() => _hits = const []);
  }

  void _edited() {
    final changed = _before != _text.text;
    if (!_text.value.composing.isCollapsed) {
      _clear();
    } else if (changed && _hits.isNotEmpty) {
      final (:start, :removed, :inserted) = changeBetween(
        _before,
        _text.text,
        _text.selection.extentOffset,
      );
      final delta = inserted.length - removed.length;
      setState(
        () => _hits = [
          for (final hit in _hits)
            if (hit.range.end < start)
              hit
            else if (hit.range.start > start + removed.length)
              (
                range: TextRange(
                  start: hit.range.start + delta,
                  end: hit.range.end + delta,
                ),
                language: hit.language,
              ),
        ],
      );
    }
    _before = _text.text;
    _typing = changed && _text.selection.isCollapsed
        ? _text.selection.extentOffset
        : null;
    _schedule();
  }

  void _schedule() {
    _revision++;
    _timer?.cancel();
    if (_active) _timer = Timer(const Duration(milliseconds: 300), _scan);
  }

  (int, int)? _window;

  void visible(int first, int end) {
    if (_window == (first, end)) return;
    _window = (first, end);
    _schedule();
  }

  Future<void> _scan({bool all = false}) async {
    final revision = _revision;
    final found = <Misspelling>[];
    final used = <String>{};
    final lines =
        _field?.lines ??
        Lines(_masked(_text.text, widget.tokens?.call(_text.text) ?? const []));
    String? fence;
    final (first, end) = all ? (0, lines.count) : _window ?? (0, lines.count);
    for (var index = first; index < end && index < lines.count; index++) {
      final offset = lines.startOf(index);
      if (widget.exclude == null) {
        final raw = lines.raw(index);
        if (fence != null) {
          if (MarkdownLine.closes(raw, fence)) fence = null;
          continue;
        }
        fence = MarkdownLine.opening(raw)?.fence;
        if (fence != null) continue;
      }
      var text = _paragraphs[index];
      if (text == null) {
        final exclude = widget.exclude;
        final skipped = exclude == null ? const <TextRange>[] : exclude(index);
        if (skipped == null) continue;
        text = prose(lines.raw(index), skipped);
      }
      if (widget.formatting != null) _paragraphs[index] = text;
      if (text.trim().isNotEmpty) {
        used.add(text);
        final hits = _cache[text] ?? await checker.check(text, _language);
        if (!mounted || revision != _revision) return;
        _cache[text] = hits;
        for (final (:range, :language) in hits) {
          found.add((
            range: TextRange(
              start: range.start + offset,
              end: range.end + offset,
            ),
            language: language,
          ));
        }
      }
    }
    _cache.removeWhere((key, _) => !used.contains(key));
    if (_hits.isNotEmpty || found.isNotEmpty) setState(() => _hits = found);
  }

  Iterable<Misspelling> get _visible sync* {
    for (final hit in _hits) {
      final range = hit.range;
      final at = _typing;
      if (at == null || at < range.start || at > range.end) yield hit;
    }
  }

  List<LineMark> get marks => [
    for (final hit in _visible)
      LineMark(hit.range, context.ws.danger, wave: true),
  ];

  Misspelling? get _here {
    final selection = _text.selection;
    for (final hit in _visible) {
      if (hit.range.start <= selection.start &&
          selection.end <= hit.range.end) {
        return hit;
      }
    }
    return null;
  }

  void _select(TextRange range) {
    final selection = TextSelection(
      baseOffset: range.start,
      extentOffset: range.end,
    );
    if (_field case final field?) {
      field.select(selection, .keyboard);
    } else {
      _text.selection = selection;
      _editable?.bringIntoView(selection.extent);
    }
  }

  Future<void> next() async {
    if (!mounted || !_active) return;
    _timer?.cancel();
    final revision = _revision;
    await _scan(all: true);
    if (!mounted || revision != _revision) return;
    final at = _text.selection.end;
    var hit = _hits.where((hit) => hit.range.start >= at).firstOrNull;
    if (widget.pageIndex case final index? when hit == null) {
      final page = context.getInheritedWidgetOfExactType<PageLanguage>();
      if (page != null &&
          await page.next(
            index,
            _language,
            () => mounted && revision == _revision && _active,
          )) {
        return;
      }
    }
    if (!mounted || revision != _revision) return;
    hit ??= _hits.firstOrNull;
    if (hit == null) {
      await SemanticsService.sendAnnouncement(
        View.of(context),
        'No misspellings',
        Directionality.of(context),
      );
      return;
    }
    final (:range, :language) = hit;
    underKey(revision, now: () => _revision, write: () => _select(range));
    await announceSpelling(context, range.textInside(_text.text), language);
  }

  Future<void> show(Offset at) async {
    final hit = _active ? _here : null;
    final menu = widget.menu;
    if (hit == null) {
      if (menu == null) return _field?.showMenu(at);
      return menu(at, (_) => []);
    }
    _select(hit.range);
    final items = await _suggestions(hit).items;
    if (items.isEmpty || !mounted || !_active || _here != hit) return;
    if (menu == null) {
      return underKey(
        hit,
        now: () => _here,
        write: () => _field!.showMenu(at, items),
      );
    }
    _menu = true;
    await menu(
      at,
      (choose) => [
        for (final item in items.take(items.length - 1))
          MenuRow.custom(
            child: Text(
              item.label!,
              style: uiStyle(context.ws.text, FontWeight.w600),
              overflow: TextOverflow.ellipsis,
            ),
            onTap: () => choose(item.onPressed!),
          ),
        if (items.length > 1) const MenuDivider(),
        MenuRow(
          label: items.last.label!,
          onTap: () => choose(items.last.onPressed!),
        ),
        const MenuDivider(),
      ],
    );
    _menu = false;
    if (mounted) _focused();
  }

  SpellCheckConfiguration? get configuration => _hits.isEmpty
      ? null
      : SpellCheckConfiguration(
          spellCheckService: _Ranges(_text.text, marks),
          misspelledTextStyle: TextStyle(
            decoration: TextDecoration.underline,
            decorationStyle: TextDecorationStyle.wavy,
            decorationColor: context.ws.danger,
          ),
        );

  Widget toolbar(BuildContext context, EditableTextState editor) {
    Widget menu(List<ContextMenuButtonItem> extra) =>
        widget.keys?.menu(context, editor, extra) ??
        AdaptiveTextSelectionToolbar.buttonItems(
          anchors: editor.contextMenuAnchors,
          buttonItems: [...extra, ...editor.contextMenuButtonItems],
        );
    final hit = _here;
    if (hit == null || !_active || editor.widget.readOnly) return menu([]);
    final (:learn, :items) = _suggestions(hit, editor);
    return FutureBuilder(
      future: items,
      builder: (context, snapshot) => menu(snapshot.data ?? [learn]),
    );
  }

  ({ContextMenuButtonItem learn, Future<List<ContextMenuButtonItem>> items})
  _suggestions(Misspelling hit, [EditableTextState? editor]) {
    final text = _text.text;
    bool current() => mounted && _active && _text.text == text && _here == hit;
    final range = hit.range;
    void replace(String guess) {
      if (widget.correct case final correct?) return correct(range, guess);
      if (_field case final field?) {
        return field.history.single(
          () => field.replace(range, guess, .toolbar),
        );
      }
      final selection = TextSelection.collapsed(
        offset: range.start + guess.length,
      );
      editor!.userUpdateTextEditingValue(
        _text.value.replaced(range, guess).copyWith(selection: selection),
        .toolbar,
      );
    }

    ContextMenuButtonItem item(String label, VoidCallback run) =>
        ContextMenuButtonItem(
          label: label,
          onPressed: () {
            if (!mounted) return;
            editor?.hideToolbar();
            _field?.hideMenu();
            if (current()) run();
          },
        );
    final word = range.textInside(text);
    final learn = item(
      'Learn word',
      () => unawaited(checker.learn(word, hit.language)),
    );
    Future<List<ContextMenuButtonItem>> items() async {
      final guesses = await checker.guesses(word, hit.language);
      if (!current()) return [];
      return [
        for (final guess in guesses) item(guess, () => replace(guess)),
        learn,
      ];
    }

    return (learn: learn, items: items());
  }

  EditableTextState? get _editable =>
      focus.context?.findAncestorStateOfType<EditableTextState>();

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent || !_active) return .ignored;
    final keys = HardwareKeyboard.instance;
    if (Fixed.nextMisspelling.keys.any(
          (key) => key.activator.accepts(event, keys),
        ) ||
        (event.character == ';' &&
            keys.isLeadPressed &&
            !keys.isOtherLeadPressed &&
            !keys.isAltPressed)) {
      unawaited(next());
      return .handled;
    }
    if (widget.menu != null ||
        !Fixed.spellingMenu.keys.single.activator.accepts(event, keys)) {
      return .ignored;
    }
    final word = _here;
    if (word == null) return .ignored;
    if (_field?.caretRect case final rect?) {
      final anchor = _field?.rectOf(word.range) ?? rect;
      unawaited(show(anchor.bottomLeft + const Offset(0, 4)));
    } else {
      _select(word.range);
      _editable?.showToolbar();
    }
    return .handled;
  }

  @override
  Widget build(BuildContext context) => Focus(
    canRequestFocus: false,
    onKeyEvent: _key,
    child: widget.builder(this),
  );
}

class _Ranges(final String checked, final List<LineMark> marks)
    implements SpellCheckService {
  @override
  Future<List<SuggestionSpan>?> fetchSpellCheckSuggestions(
    Locale locale,
    String text,
  ) async => text == checked
      ? [for (final mark in marks) SuggestionSpan(mark.range, const [])]
      : null;
}
