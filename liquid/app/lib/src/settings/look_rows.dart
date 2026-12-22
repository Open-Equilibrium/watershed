import 'package:flutter/material.dart';

import '../choice_rows.dart';
import '../controls.dart';
import '../theme/font_probe.dart';
import '../theme/installed_fonts.dart';
import '../theme/look.dart';
import '../theme/text_figures.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'font_menu.dart';
import 'host_settings_pane.dart';
import 'setting_menu.dart';

const contrastText = SettingText(
  'Contrast',
  'Adjust the contrast of colors and borders across the interface.',
);
const chatWidthText = SettingText(
  'Chat width',
  'Set how wide messages and the composer can grow on large screens.',
);
const interfaceFontText = SettingText(
  'Interface font',
  'Everything outside code blocks and the terminal. Text size sets its size.',
);
const monospaceFontText = SettingText(
  'Monospace font',
  'Code blocks, diffs, file previews, and the terminal.',
);
const promptFontText = SettingText(
  'Prompt font',
  'Only the box you write prompts in. Mono works well here.',
);
const codeFontText = SettingText(
  'Code font',
  'Code blocks, diffs, and file previews.',
);
const terminalFontText = SettingText(
  'Terminal font',
  'Terminal output, independent from code blocks and diffs.',
);
const separateFontsText = SettingText(
  'Separate fonts',
  'Set the prompt, code, and terminal fonts separately instead of one monospace font.',
);

const lookTexts = [
  contrastText,
  chatWidthText,
  interfaceFontText,
  monospaceFontText,
  separateFontsText,
];

class LookRows extends StatefulWidget {
  const LookRows({super.key, required this.look, required this.onChanged});

  final Look look;
  final ValueChanged<Look> onChanged;

  @override
  State<LookRows> createState() => _LookRowsState();
}

class _LookRowsState extends State<LookRows> {
  final _families = InstalledFonts.families();

  Look get look => widget.look;
  ValueChanged<Look> get onChanged => widget.onChanged;

  SettingRow _font(SettingText text, LookFont font) {
    final pick = look.picked(font);
    final title = text.title;
    return SettingRow.text(
      text,
      reset: look.picks.containsKey(font)
          ? SettingResetIcon(
              label: 'Reset ${title.toLowerCase()} to default',
              onPressed: () => onChanged(look.withPick(font, null)),
            )
          : null,
      control: Row(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: WsMetrics.space2,
        children: [
          _FamilyField(
            key: Key('$title family'),
            title: '$title family',
            families: _families,
            value: pick.family,
            hint: font == LookFont.prompt
                ? look.interfaceFont.isEmpty
                      ? 'System default'
                      : look.interfaceFont
                : 'System monospace',
            monospace: font != LookFont.prompt,
            onChanged: (family) => onChanged(
              look.withPick(font, (family: family, size: pick.size)),
            ),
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
              (size) => choose(
                () => onChanged(
                  look.withPick(font, (family: pick.family, size: size)),
                ),
              ),
            ),
          ),
        ],
      ),
      below: _Sample(look: look, font: font),
    );
  }

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      const SettingsSectionTitle('Interface'),
      SettingRow.text(
        contrastText,
        reset: look.contrast == contrastDefault
            ? null
            : SettingResetIcon(
                label: 'Reset contrast to default',
                onPressed: () =>
                    onChanged(look.copyWith(contrast: contrastDefault)),
              ),
        control: _Contrast(
          value: look.contrast,
          onChanged: (contrast) => onChanged(look.copyWith(contrast: contrast)),
        ),
      ),
      SettingRow.text(
        chatWidthText,
        reset: look.chatWidth == ChatWidth.comfortable
            ? null
            : SettingResetIcon(
                label: 'Reset chat width to default',
                onPressed: () =>
                    onChanged(look.copyWith(chatWidth: ChatWidth.comfortable)),
              ),
        control: Segments(
          dense: true,
          options: [for (final width in ChatWidth.values) (width, width.label)],
          selected: look.chatWidth,
          onSelect: (width) => onChanged(look.copyWith(chatWidth: width)),
        ),
      ),
      const SettingsSectionTitle('Typography'),
      SettingRow.text(
        interfaceFontText,
        reset: look.interfaceFont.isEmpty
            ? null
            : SettingResetIcon(
                label: 'Reset interface font to default',
                onPressed: () => onChanged(look.copyWith(interfaceFont: '')),
              ),
        control: _FamilyField(
          key: const Key('Interface font family'),
          title: 'Interface font family',
          families: _families,
          value: look.interfaceFont,
          hint: 'System default',
          monospace: false,
          onChanged: (family) =>
              onChanged(look.copyWith(interfaceFont: family)),
        ),
      ),
      if (look.separateFonts) ...[
        _font(promptFontText, LookFont.prompt),
        _font(codeFontText, LookFont.code),
        _font(terminalFontText, LookFont.terminal),
      ] else
        _font(monospaceFontText, LookFont.code),
      switchSetting(
        separateFontsText,
        key: const Key('separate fonts'),
        value: look.separateFonts,
        resetLabel: 'Reset separate fonts to default',
        defaultValue: false,
        onChanged: (on) => onChanged(look.copyWith(separateFonts: on)),
      ),
    ],
  );
}

class _Contrast extends StatefulWidget {
  const _Contrast({required this.value, required this.onChanged});

  final int value;
  final ValueChanged<int> onChanged;

  @override
  State<_Contrast> createState() => _ContrastState();
}

class _ContrastState extends State<_Contrast> {
  int? _dragged;

  @override
  Widget build(BuildContext context) {
    final shown = _dragged ?? widget.value;
    return Row(
      mainAxisSize: MainAxisSize.min,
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

class _FamilyField extends StatefulWidget {
  const _FamilyField({
    super.key,
    required this.title,
    required this.families,
    required this.value,
    required this.hint,
    required this.monospace,
    required this.onChanged,
  });

  final String title;
  final Future<List<String>?> families;
  final String value;
  final String hint;
  final bool monospace;
  final ValueChanged<String> onChanged;

  @override
  State<_FamilyField> createState() => _FamilyFieldState();
}

class _FamilyFieldState extends State<_FamilyField> {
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
    future: widget.families,
    builder: (context, read) {
      final families = read.connectionState == ConnectionState.done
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
          crossAxisAlignment: CrossAxisAlignment.end,
          spacing: WsMetrics.space1,
          children: [
            menu,
            Text(
              '“$refused” isn’t monospace. Code and terminal need a '
              'fixed-width font, so the current font was kept.',
              textAlign: TextAlign.end,
              style: smallStyle(context.ws.danger),
            ),
          ],
        ),
      );
    },
  );
}

class _Sample extends StatelessWidget {
  const _Sample({required this.look, required this.font});

  final Look look;
  final LookFont font;

  @override
  Widget build(BuildContext context) {
    final pick = look.used(font);
    final families = switch (font) {
      LookFont.prompt => null,
      LookFont.code => look.codeFonts,
      LookFont.terminal => look.terminalFonts,
    };
    return Text(
      switch (font) {
        LookFont.prompt => 'Fix the login page on small screens',
        LookFont.code => 'final total = prices.fold(0, add);',
        LookFont.terminal => r'$ git status --short',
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
