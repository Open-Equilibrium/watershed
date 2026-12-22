import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../menu.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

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

class LanguagePicker extends StatefulWidget {
  const LanguagePicker({
    super.key,
    required this.language,
    required this.onChosen,
    required this.onClosed,
  });

  final String language;
  final ValueChanged<String> onChosen;
  final VoidCallback onClosed;

  @override
  State<LanguagePicker> createState() => _LanguagePickerState();
}

class _LanguagePickerState extends State<LanguagePicker> {
  final _picker = OverlayPortalController();
  final _search = TextEditingController();
  late final _searchFocus = FocusNode(
    debugLabel: 'Language search',
    onKeyEvent: (_, event) => _key(event),
  );
  int _chosen = 0;

  @override
  void dispose() {
    _search.dispose();
    _searchFocus.dispose();
    super.dispose();
  }

  List<(String, String)> get _choices {
    final typed = _search.text.toLowerCase();
    return [
      for (final language in codeLanguages)
        if (language.$2.toLowerCase().contains(typed)) language,
    ];
  }

  void _open() {
    _search.clear();
    setState(
      () => _chosen = math.max(
        0,
        codeLanguages.indexWhere((known) => known.$1 == widget.language),
      ),
    );
    _picker.show();
    WidgetsBinding.instance.addPostFrameCallback(
      (_) => _searchFocus.requestFocus(),
    );
  }

  void _close() {
    if (!_picker.isShowing) return;
    _picker.hide();
    widget.onClosed();
    setState(() {});
  }

  void _choose((String, String) language) {
    _close();
    if (language.$1 != widget.language) widget.onChosen(language.$1);
  }

  Picker get _keys {
    final choices = _choices;
    return Picker(
      count: choices.length,
      chosen: _chosen,
      onChoose: (index) => setState(() => _chosen = index),
      onTake: (index) => _choose(choices[index]),
    );
  }

  KeyEventResult _key(KeyEvent event) {
    if (event is KeyUpEvent) return KeyEventResult.ignored;
    if (event.logicalKey != LogicalKeyboardKey.escape) return _keys.key(event);
    _close();
    return KeyEventResult.handled;
  }

  Widget _menu(BuildContext context) {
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
              style: uiStyle(ws.text),
              decoration: InputDecoration(
                isDense: true,
                hintText: 'Search languages',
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
          if (choices.isEmpty)
            Padding(
              padding: const EdgeInsets.all(WsMetrics.space3),
              child: Text(
                'No matching languages.',
                style: compactStyle(ws.textMuted),
              ),
            )
          else
            Flexible(
              child: _keys.menu(
                (index, take) => MenuRow(
                  label: choices[index].$2,
                  checked: choices[index].$1 == widget.language,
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
    final label = languageLabel(widget.language);
    return AnchoredMenu(
      controller: _picker,
      height: 360,
      onTapOutside: (_) => _close(),
      menu: _menu,
      child: Semantics(
        button: true,
        label: 'Code language: $label',
        onTap: _open,
        child: ExcludeSemantics(
          child: MouseRegion(
            cursor: SystemMouseCursors.click,
            child: GestureDetector(
              key: const Key('code language'),
              onTap: _open,
              child: Text(
                label,
                style: compactStyle(context.ws.text, WsMetrics.fwSemibold),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
