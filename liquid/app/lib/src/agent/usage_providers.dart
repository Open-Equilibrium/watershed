import 'package:flutter/material.dart';

import '../rust/api/usage.dart';
import '../theme/theme.dart';

const _colors = {
  'claude': 0xFFD97757,
  'cursor': 0xFF8B8B8B,
  'opencode': 0xFF5B9BBD,
  'antigravity': 0xFF8C7BD1,
  'pi': 0xFF4D9F8A,
  'muse': 0xFF0866FF,
};

final usageProviders = {
  for (final provider in providersWithUsage()) provider.key: provider,
};

String providerName(String provider) =>
    usageProviders[provider]?.name ?? provider;

Color providerColor(BuildContext context, String provider) {
  if (_colors[provider] case final color?) return Color(color);
  final ws = context.ws;
  return provider == 'grok' ? Color.lerp(ws.text, ws.card, 0.28)! : ws.text;
}

String? providerOfDriver(String driver) => usageProviders.values
    .where((provider) => provider.driver == driver)
    .firstOrNull
    ?.key;

String driverName(String driver) => switch (providerOfDriver(driver)) {
  final provider? => providerName(provider),
  null => driver,
};

Color driverColor(BuildContext context, String driver) =>
    providerColor(context, providerOfDriver(driver) ?? driver);
