import 'dart:math' as math;

import 'package:flutter/material.dart';

import 'browser_zoom.dart' show zoomPercent;
import '../browser/browser_address.dart';
import '../browser/browser_defaults.dart';
import '../browser/browser_viewport.dart';
import '../controls.dart';
import '../menu.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../settings/host_settings_pane.dart';
import '../settings/number_field.dart';
import '../settings/setting_list.dart';
import '../settings/setting_menu.dart';
import 'chat_settings.dart';

const _responsive = (width: 1280, height: 800, preset: null, aspectRatio: null);

final browserSettings = <Setting<ChatSettings, ChatSettings>>[
  .of(
    'Default browser viewport',
    'The size new Browser pages start with. Fill fits the panel; other sizes show the device toolbar.',
    read: (chat) => chat.browser.viewport,
    write: (chat, viewport) =>
        _browser(chat, (it) => it.copyWith(viewport: () => viewport)),
    below: (chat, save) => switch (chat.browser.viewport) {
      null => null,
      final viewport => _ViewportSize(
        viewport: viewport,
        onChanged: (next) =>
            save(_browser(chat, (it) => it.copyWith(viewport: () => next))),
      ),
    },
    control: (_, viewport, save) => SettingMenu(
      key: const Key('Default browser viewport'),
      title: 'Default browser viewport',
      shown: viewport == null
          ? 'Fill panel'
          : viewport.preset?.label ?? 'Responsive',
      entries: (choose) => [
        MenuRow(
          label: 'Fill panel',
          checked: viewport == null,
          onTap: () => choose(() => save(null)),
        ),
        MenuRow(
          label: 'Responsive',
          checked: viewport != null && viewport.preset == null,
          onTap: () => choose(
            () => save((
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
              () => save((
                width: preset.width,
                height: preset.height,
                preset: preset,
                aspectRatio: null,
              )),
            ),
          ),
      ],
    ),
  ),
  .menu(
    'Default browser zoom',
    'Page zoom applied to new Browser pages.',
    options: [
      for (final level in browserZoomLevels) (level, zoomPercent(level)),
    ],
    read: (chat) => chat.browser.zoom,
    write: (chat, zoom) => _browser(chat, (it) => it.copyWith(zoom: zoom)),
  ),
  .menu(
    'Default browser appearance',
    'The color scheme pages are told to prefer. System follows your OS setting.',
    options: [for (final look in BrowserAppearance.values) (look, look.label)],
    read: (chat) => chat.browser.appearance,
    write: (chat, look) =>
        _browser(chat, (it) => it.copyWith(appearance: look)),
  ),
  .menu(
    'Search engine',
    'What the address bar searches when you type something that isn’t a URL.',
    options: [for (final engine in SearchEngine.values) (engine, engine.label)],
    read: (chat) => chat.browser.search,
    write: (chat, engine) =>
        _browser(chat, (it) => it.copyWith(search: engine)),
  ),
  .of(
    'Custom search URL',
    'Use %s where the search terms go.',
    shown: (chat) => chat.browser.search == .custom,
    read: (chat) => chat.browser.customSearch,
    write: (chat, address) =>
        _browser(chat, (it) => it.copyWith(customSearch: address)),
    wide: true,
    control: (_, address, save) => CommitTextField(
      key: const Key('custom search URL'),
      value: address,
      hint: 'https://example.com/search?q=%s',
      validate: (text) => isSearchTemplate(text)
          ? null
          : 'Enter an http or https URL containing %s. '
                'Searches use DuckDuckGo until then.',
      onCommit: save,
    ),
  ),
];

ChatSettings _browser(
  ChatSettings chat,
  BrowserDefaults Function(BrowserDefaults browser) edit,
) => chat.copyWith(browser: edit(chat.browser));

class const _ViewportSize({
  required final DeviceViewport viewport,
  required final Future<bool> Function(DeviceViewport?) onChanged,
}) extends StatelessWidget {
  Future<bool> _resize(int width, int height) =>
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
