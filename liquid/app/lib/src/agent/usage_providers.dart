import 'package:flutter/material.dart';

import '../theme/theme.dart';

const usageProviders = {
  'codex': (label: 'Codex', driver: 'codex', color: null),
  'claude': (label: 'Claude Code', driver: 'claudeAgent', color: 0xFFD97757),
  'grok': (label: 'Grok', driver: 'grok', color: null),
  'cursor': (label: 'Grok Build', driver: 'cursor', color: 0xFF8B8B8B),
  'opencode': (label: 'OpenCode', driver: 'opencode', color: 0xFF5B9BBD),
  'antigravity': (
    label: 'Antigravity',
    driver: 'antigravity',
    color: 0xFF8C7BD1,
  ),
  'pi': (label: 'Pi', driver: 'pi', color: 0xFF4D9F8A),
  'muse': (label: 'Muse Code', driver: 'muse', color: 0xFF0866FF),
};

String providerName(String provider) =>
    usageProviders[provider]?.label ?? provider;

Color providerColor(BuildContext context, String provider) {
  if (usageProviders[provider]?.color case final color?) return Color(color);
  final ws = context.ws;
  return provider == 'grok' ? Color.lerp(ws.text, ws.card, 0.28)! : ws.text;
}

String? providerOfDriver(String driver) => usageProviders.entries
    .where((entry) => entry.value.driver == driver)
    .firstOrNull
    ?.key;

String driverName(String driver) => switch (providerOfDriver(driver)) {
  final provider? => providerName(provider),
  null => driver,
};

Color driverColor(BuildContext context, String driver) =>
    providerColor(context, providerOfDriver(driver) ?? driver);
