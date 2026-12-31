import 'package:flutter/material.dart';

import '../agent/session_card_rows.dart';
import '../agent/session_card_settings.dart';
import '../appearance.dart';
import '../choice_rows.dart';
import '../controls.dart';
import '../menu.dart';
import '../theme/font_probe.dart';
import '../theme/installed_fonts.dart';
import '../theme/look.dart';
import '../theme/text_figures.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'font_menu.dart';
import 'host_settings_pane.dart';
import 'saved_settings_pane.dart';
import 'setting_list.dart';
import 'setting_menu.dart';
import '../owns.dart';

class const AppearancePane({
  super.key,
  required final AppearanceController appearance,
  final SessionCardSettingsController? cardSettings,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => SavedSettingsPane(
    title: 'Appearance',
    settings: appearance,
    standard: const Appearance(),
    groups: appearanceSettings(cardSettings),
  );
}

List<SettingGroup<Appearance, Appearance>> appearanceSettings([
  SessionCardSettingsController? cards,
]) => [
  .new('', [
    .choice(
      'Theme',
      '',
      options: const [
        (ThemeChoice.system, 'System'),
        (ThemeChoice.light, 'Light'),
        (ThemeChoice.dark, 'Dark'),
      ],
      read: (it) => it.theme,
      write: (it, theme) => it.copyWith(theme: theme),
      wide: false,
    ),
    .choice(
      'Text size',
      '',
      options: const [
        (TextSize.compact, 'Compact'),
        (TextSize.standard, 'Default'),
        (TextSize.large, 'Large'),
      ],
      read: (it) => it.textSize,
      write: (it, size) => it.copyWith(textSize: size),
      wide: false,
    ),
    .choice(
      'Time format',
      'System default follows your OS clock preference.',
      options: const [
        (TimeFormat.system, 'System default'),
        (TimeFormat.hour12, '12-hour'),
        (TimeFormat.hour24, '24-hour'),
      ],
      read: (it) => it.timeFormat,
      write: (it, format) => it.copyWith(timeFormat: format),
      wide: false,
    ),
    .toggle(
      'Show usage consumed',
      'Fill usage limit bars from 0% to 100% used instead of draining the '
          'remaining allowance.',
      read: (it) => it.showUsageConsumed,
      write: (it, on) => it.copyWith(showUsageConsumed: on),
    ),
    .new(
      const .new(
        'Thread details',
        'Choose what the thread details card shows. You can also right-click the card.',
      ),
      shown: (_) => cards != null,
      (text, _) =>
          SettingRow.text(text, control: _ThreadDetailsMenu(settings: cards!)),
    ),
  ]),
  .new('Interface', [
    .of(
      'Contrast',
      'Adjust the contrast of colors and borders across the interface.',
      read: (it) => it.look.contrast,
      write: (it, contrast) => _look(it, it.look.copyWith(contrast: contrast)),
      control: (_, contrast, save) =>
          _Contrast(value: contrast, onChanged: save),
    ),
    .choice(
      'Chat width',
      'Set how wide messages and the composer can grow on large screens.',
      options: [for (final width in ChatWidth.values) (width, width.label)],
      read: (it) => it.look.chatWidth,
      write: (it, width) => _look(it, it.look.copyWith(chatWidth: width)),
      wide: false,
    ),
  ]),
  .new('Typography', [
    .of(
      'Interface font',
      'Everything outside code blocks and the terminal. Text size sets its size.',
      read: (it) => it.look.interfaceFont,
      write: (it, family) => _look(it, it.look.copyWith(interfaceFont: family)),
      control: (_, family, save) => _FamilyField(
        key: const Key('Interface font family'),
        title: 'Interface font family',
        value: family,
        hint: 'System default',
        monospace: false,
        onChanged: save,
      ),
    ),
    _font(
      'Monospace font',
      'Code blocks, diffs, file previews, and the terminal.',
      .code,
      separate: false,
    ),
    _font(
      'Prompt font',
      'Only the box you write prompts in. Mono works well here.',
      .prompt,
    ),
    _font('Code font', 'Code blocks, diffs, and file previews.', .code),
    _font(
      'Terminal font',
      'Terminal output, independent from code blocks and diffs.',
      .terminal,
    ),
    .toggle(
      'Separate fonts',
      'Set the prompt, code, and terminal fonts separately instead of one monospace font.',
      key: const Key('separate fonts'),
      read: (it) => it.look.separateFonts,
      write: (it, on) => _look(it, it.look.copyWith(separateFonts: on)),
    ),
  ]),
];

Appearance _look(Appearance appearance, Look look) =>
    appearance.copyWith(look: look);

Setting<Appearance, Appearance> _font(
  String title,
  String description,
  LookFont font, {
  bool separate = true,
}) => .of(
  title,
  description,
  shown: (it) => it.look.separateFonts == separate,
  read: (it) => it.look.picks[font],
  write: (it, pick) => _look(it, it.look.withPick(font, pick)),
  below: (it, _) => _Sample(look: it.look.drawn, font: font),
  control: (it, _, save) {
    final Look(:interfaceFont) = it.look;
    final pick = it.look.picked(font);
    return Row(
      mainAxisSize: .min,
      crossAxisAlignment: .start,
      spacing: WsMetrics.space2,
      children: [
        _FamilyField(
          key: Key('$title family'),
          title: '$title family',
          value: pick.family,
          hint: font != .prompt
              ? 'System monospace'
              : interfaceFont.isEmpty
              ? 'System default'
              : interfaceFont,
          monospace: font != .prompt,
          onChanged: (family) => save((family: family, size: pick.size)),
        ),
        SettingMenu(
          title: '$title size',
          shown: '${pick.size.round()} px',
          entries: (choose) => choiceRows(
            [
              for (var size = font.min; size <= font.max; size++)
                (size.toDouble(), '$size px'),
            ],
            pick.size,
            (size) => choose(() => save((family: pick.family, size: size))),
          ),
        ),
      ],
    );
  },
);

class const _ThreadDetailsMenu({
  required final SessionCardSettingsController settings,
}) extends StatefulWidget {
  @override
  State<_ThreadDetailsMenu> createState() => _ThreadDetailsMenuState();
}

class _ThreadDetailsMenuState() extends State<_ThreadDetailsMenu> with Owns {
  late final _button = own(FocusNode(debugLabel: 'thread details'));

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.settings,
    builder: (context, _) {
      final shown = CardItem.values.where(widget.settings.value.shows).length;
      final count = '$shown of ${CardItem.values.length} on';
      return MenuButton<bool>(
        listenable: widget.settings,
        entries: (choose) => threadDetailsEntries(widget.settings, choose),
        trigger: (open) => SecondaryButton(
          label: count,
          semanticsLabel: 'Thread details: $count',
          focusNode: _button,
          onPressed: open,
        ),
      );
    },
  );
}

class const _Contrast({
  required final int value,
  required final ValueChanged<int> onChanged,
}) extends StatefulWidget {
  @override
  State<_Contrast> createState() => _ContrastState();
}

class _ContrastState() extends State<_Contrast> {
  int? _dragged;

  @override
  Widget build(BuildContext context) {
    final shown = _dragged ?? widget.value;
    return Row(
      mainAxisSize: .min,
      children: [
        Text('$shown%', style: smallStyle(context.ws.textMuted).tabular),
        SizedBox(
          width: 200,
          child: Slider(
            key: const Key('contrast'),
            min: contrastMin.toDouble(),
            max: contrastMax.toDouble(),
            divisions: (contrastMax - contrastMin) ~/ 5,
            value: shown.toDouble(),
            semanticFormatterCallback: (value) => '${value.round()}%',
            onChanged: (value) => setState(() => _dragged = value.round()),
            onChangeEnd: (value) {
              setState(() => _dragged = null);
              widget.onChanged(value.round());
            },
          ),
        ),
      ],
    );
  }
}

class const _FamilyField({
  super.key,
  required final String title,
  required final String value,
  required final String hint,
  required final bool monospace,
  required final Future<bool> Function(String) onChanged,
}) extends StatefulWidget {
  @override
  State<_FamilyField> createState() => _FamilyFieldState();
}

class _FamilyFieldState() extends State<_FamilyField> {
  final _families = InstalledFonts.families();
  String? _refused;

  bool _proportional(String family) =>
      family.isNotEmpty && widget.monospace && !FontProbe.monospace(family);

  String? _problem(String family) {
    if (family.isEmpty) return null;
    if (family.length > fontFamilyMax || !FontProbe.installed(family)) {
      return 'This font is not installed on this computer.';
    }
    if (_proportional(family)) {
      return 'Code and terminal need a fixed-width font.';
    }
    return null;
  }

  void _pick(String family) {
    final refused = _proportional(family) ? family : null;
    setState(() => _refused = refused);
    if (refused == null && family != widget.value) widget.onChanged(family);
  }

  @override
  Widget build(BuildContext context) => FutureBuilder(
    future: _families,
    builder: (context, read) {
      final families = read.connectionState == .done
          ? read.data
          : const <String>[];
      if (families == null) {
        return SizedBox(
          width: 200,
          child: CommitTextField(
            value: widget.value,
            hint: widget.hint,
            validate: _problem,
            onCommit: widget.onChanged,
          ),
        );
      }
      final menu = FontMenu(
        title: widget.title,
        families: families,
        value: widget.value,
        standard: widget.hint,
        onChanged: _pick,
      );
      final refused = _refused;
      if (refused == null) return menu;
      return SizedBox(
        width: 200,
        child: Column(
          crossAxisAlignment: .end,
          spacing: WsMetrics.space1,
          children: [
            menu,
            Text(
              '“$refused” isn’t monospace. Code and terminal need a '
              'fixed-width font, so the current font was kept.',
              textAlign: .end,
              style: smallStyle(context.ws.danger),
            ),
          ],
        ),
      );
    },
  );
}

class const _Sample({required final Look look, required final LookFont font})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final pick = look.used(font);
    final families = switch (font) {
      .prompt => null,
      .code => look.codeFonts,
      .terminal => look.terminalFonts,
    };
    return Text(
      switch (font) {
        .prompt => 'Fix the login page on small screens',
        .code => 'final total = prices.fold(0, add);',
        .terminal => r'$ git status --short',
      },
      style: TextStyle(
        fontFamily:
            families?.first ?? (pick.family.isEmpty ? null : pick.family),
        fontFamilyFallback: families,
        fontSize: pick.size,
        color: context.ws.textMuted,
      ),
    );
  }
}
