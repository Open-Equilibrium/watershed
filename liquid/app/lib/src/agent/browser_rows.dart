import 'dart:math' as math;

import 'package:flutter/material.dart';

import 'browser_zoom.dart' show zoomPercent;
import '../browser/browser_address.dart';
import '../browser/browser_defaults.dart';
import '../browser/browser_engine.dart';
import '../browser/browser_viewport.dart';
import '../choice_rows.dart';
import '../controls.dart';
import '../menu.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../settings/host_settings_pane.dart';
import '../settings/number_field.dart';
import '../settings/setting_menu.dart';

const _responsive = (width: 1280, height: 800, preset: null, aspectRatio: null);

const browserViewportText = SettingText(
  'Default browser viewport',
  'The size new Browser pages start with. Fill fits the panel; other sizes show the device toolbar.',
);
const browserZoomText = SettingText(
  'Default browser zoom',
  'Page zoom applied to new Browser pages.',
);
const browserAppearanceText = SettingText(
  'Default browser appearance',
  'The color scheme pages are told to prefer. System follows your OS setting.',
);
const searchEngineText = SettingText(
  'Search engine',
  'What the address bar searches when you type something that isn’t a URL.',
);
const customSearchText = SettingText(
  'Custom search URL',
  'Use %s where the search terms go.',
);
const openLinksInText = SettingText(
  'Open links in',
  'Where links in a thread open. Hold ⌘ or Ctrl while clicking a link to open it in your default browser either way.',
);

const browserTexts = [
  browserViewportText,
  browserZoomText,
  browserAppearanceText,
  searchEngineText,
  openLinksInText,
];

SettingRow _menuSetting(
  SettingText text, {
  required String shown,
  required bool isDefault,
  required String resetLabel,
  required VoidCallback onReset,
  required List<MenuEntry> Function(ValueChanged<VoidCallback> choose) entries,
  Widget? below,
}) => SettingRow.text(
  text,
  reset: isDefault
      ? null
      : SettingResetIcon(label: resetLabel, onPressed: onReset),
  control: SettingMenu(
    key: Key(text.title),
    title: text.title,
    shown: shown,
    entries: entries,
  ),
  below: below,
);

List<Widget> browserRows(
  BrowserDefaults value,
  ValueChanged<BrowserDefaults> onChanged,
) {
  void resize(DeviceViewport? viewport) =>
      onChanged(value.copyWith(viewport: () => viewport));
  final viewport = value.viewport;
  return [
    _menuSetting(
      browserViewportText,
      shown: viewport == null
          ? 'Fill panel'
          : viewport.preset?.label ?? 'Responsive',
      isDefault: viewport == null,
      resetLabel: 'Reset default browser viewport to default',
      onReset: () => resize(null),
      entries: (choose) => [
        MenuRow(
          label: 'Fill panel',
          checked: viewport == null,
          onTap: () => choose(() => resize(null)),
        ),
        MenuRow(
          label: 'Responsive',
          checked: viewport != null && viewport.preset == null,
          onTap: () => choose(
            () => resize((
              width: viewport?.width ?? _responsive.width,
              height: viewport?.height ?? _responsive.height,
              preset: null,
              aspectRatio: null,
            )),
          ),
        ),
        const MenuHeading('Standard'),
        for (final preset in devicePresets)
          MenuRow(
            label: preset.label,
            detail: preset.detail,
            checked: viewport?.preset == preset,
            onTap: () => choose(
              () => resize((
                width: preset.width,
                height: preset.height,
                preset: preset,
                aspectRatio: null,
              )),
            ),
          ),
      ],
      below: viewport == null
          ? null
          : _ViewportSize(viewport: viewport, onChanged: resize),
    ),
    _menuSetting(
      browserZoomText,
      shown: zoomPercent(value.zoom),
      isDefault: value.zoom == 1,
      resetLabel: 'Reset default browser zoom to default',
      onReset: () => onChanged(value.copyWith(zoom: 1)),
      entries: (choose) => choiceRows(
        [for (final level in browserZoomLevels) (level, zoomPercent(level))],
        value.zoom,
        (level) => choose(() => onChanged(value.copyWith(zoom: level))),
      ),
    ),
    _menuSetting(
      browserAppearanceText,
      shown: value.appearance.label,
      isDefault: value.appearance == BrowserAppearance.system,
      resetLabel: 'Reset default browser appearance to default',
      onReset: () =>
          onChanged(value.copyWith(appearance: BrowserAppearance.system)),
      entries: (choose) => choiceRows(
        [for (final look in BrowserAppearance.values) (look, look.label)],
        value.appearance,
        (look) => choose(() => onChanged(value.copyWith(appearance: look))),
      ),
    ),
    _menuSetting(
      searchEngineText,
      shown: value.search.label,
      isDefault:
          value.search == SearchEngine.duckduckgo && value.customSearch.isEmpty,
      resetLabel: 'Reset search engine to default',
      onReset: () => onChanged(
        value.copyWith(search: SearchEngine.duckduckgo, customSearch: ''),
      ),
      entries: (choose) => choiceRows(
        [for (final engine in SearchEngine.values) (engine, engine.label)],
        value.search,
        (engine) => choose(() => onChanged(value.copyWith(search: engine))),
      ),
    ),
    if (value.search == SearchEngine.custom)
      SettingRow.text(
        customSearchText,
        below: CommitTextField(
          key: const Key('custom search URL'),
          value: value.customSearch,
          hint: 'https://example.com/search?q=%s',
          validate: (text) => isSearchTemplate(text)
              ? null
              : 'Enter an http or https URL containing %s. '
                    'Searches use DuckDuckGo until then.',
          onCommit: (text) => onChanged(value.copyWith(customSearch: text)),
        ),
      ),
    SettingRow.text(
      openLinksInText,
      reset: value.openLinksInApp
          ? SettingResetIcon(
              label: 'Reset link target to default',
              onPressed: () => onChanged(value.copyWith(openLinksInApp: false)),
            )
          : null,
      below: Segments(
        dense: true,
        options: const [(false, 'Your default browser'), (true, 'Liquid')],
        selected: value.openLinksInApp,
        onSelect: (inApp) => onChanged(value.copyWith(openLinksInApp: inApp)),
      ),
    ),
  ];
}

class _ViewportSize extends StatelessWidget {
  const _ViewportSize({required this.viewport, required this.onChanged});

  final DeviceViewport viewport;
  final ValueChanged<DeviceViewport?> onChanged;

  void _resize(int width, int height) =>
      onChanged(withSize(viewport, width, height));

  int _most(int other) =>
      math.min(deviceViewportMax, deviceViewportMaxArea ~/ other);

  @override
  Widget build(BuildContext context) => Row(
    spacing: WsMetrics.space2,
    children: [
      Semantics(
        label: 'Default viewport width',
        child: NumberField(
          key: const Key('default viewport width'),
          value: viewport.width,
          min: deviceViewportMin,
          max: _most(viewport.height),
          onCommit: (width) => _resize(width, viewport.height),
        ),
      ),
      Text('×', style: smallStyle(context.ws.textMuted)),
      Semantics(
        label: 'Default viewport height',
        child: NumberField(
          key: const Key('default viewport height'),
          value: viewport.height,
          min: deviceViewportMin,
          max: _most(viewport.width),
          onCommit: (height) => _resize(viewport.width, height),
        ),
      ),
      LiquidIconButton(
        icon: LucideIcons.rotateCw,
        tooltip: viewport.height >= viewport.width
            ? 'Rotate to landscape'
            : 'Rotate to portrait',
        onPressed: () => onChanged((
          width: viewport.height,
          height: viewport.width,
          preset: viewport.preset,
          aspectRatio: null,
        )),
      ),
    ],
  );
}
