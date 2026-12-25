import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'host_settings_pane.dart';

const licensesText = SettingText(
  'Licenses',
  'The software and fonts Liquid contains, with their notices.',
);
const _bundled = {
  'BetterOffice': ['office/engine/LICENSE'],
  'Office fonts': ['office/fonts/LICENSE'],
  'T3 Code': ['office/viewer/LICENSE', 'previews/LICENSE'],
  'Excalifont': ['fonts/LICENSE-excalifont'],
  'Ghostty': ['licenses/LICENSE-ghostty'],
  'hexane': ['licenses/LICENSE-hexane'],
  'Liquid Serif': ['fonts/LICENSE-liquid-serif'],
  'Lucide': ['fonts/LICENSE-lucide'],
  'pele': ['licenses/LICENSE-pele'],
  'llama.cpp': ['licenses/LICENSE-llama.cpp'],
  'rough.js': ['licenses/LICENSE-roughjs'],
};

Future<List<(String, List<String>)>> _licenses() async {
  final texts = {
    for (final MapEntry(:key, :value) in _bundled.entries)
      key: [
        for (final asset in value) await rootBundle.loadString('assets/$asset'),
      ],
  };
  await for (final entry in LicenseRegistry.licenses) {
    final text = entry.paragraphs.map((part) => part.text).join('\n\n');
    for (final package in entry.packages) {
      (texts[package] ??= []).add(text);
    }
  }
  final names = texts.keys.toList()
    ..sort((a, b) => a.toLowerCase().compareTo(b.toLowerCase()));
  return [for (final name in names) (name, texts[name]!)];
}

class const LicensesSection({super.key}) extends StatefulWidget {
  @override
  State<LicensesSection> createState() => _LicensesSectionState();
}

class _LicensesSectionState() extends State<LicensesSection> {
  Future<List<(String, List<String>)>>? _shown;
  String? _open;

  Widget _row(String name, List<String> texts) {
    final ws = context.ws;
    final open = _open == name;
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Semantics(
          button: true,
          expanded: open,
          child: InkWell(
            borderRadius: .circular(WsMetrics.radius),
            onTap: () => setState(() => _open = open ? null : name),
            child: Padding(
              padding: const .all(WsMetrics.space2),
              child: Row(
                spacing: WsMetrics.space2,
                children: [
                  Icon(
                    open ? LucideIcons.chevronDown : LucideIcons.chevronRight,
                    size: 14,
                    color: ws.textMuted,
                  ),
                  Expanded(child: Text(name)),
                ],
              ),
            ),
          ),
        ),
        if (open)
          Padding(
            padding: const .fromLTRB(
              WsMetrics.space6,
              WsMetrics.space1,
              WsMetrics.space2,
              WsMetrics.space4,
            ),
            child: SelectableText(
              texts.join('\n\n'),
              style: smallStyle(ws.textMuted),
            ),
          ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final shown = _shown;
    return SettingRow.text(
      licensesText,
      control: SecondaryButton(
        key: const Key('show licenses'),
        label: shown == null ? 'Show' : 'Hide',
        onPressed: () => setState(() {
          _shown = shown == null ? _licenses() : null;
        }),
      ),
      below: shown == null
          ? null
          : FutureBuilder(
              future: shown,
              builder: (context, snapshot) {
                if (snapshot.error case final error?) {
                  return WarningNotice('$error', danger: true);
                }
                return switch (snapshot.data) {
                  final licenses? => Column(
                    children: [
                      for (final (name, texts) in licenses) _row(name, texts),
                    ],
                  ),
                  null => const LoadingRow(),
                };
              },
            ),
    );
  }
}
