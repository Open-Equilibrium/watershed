import 'package:flutter/material.dart';

import '../theme/tokens.g.dart';
import 'usage_page.dart';

const _usageKeys = {'claudeAgent': 'claude'};

String providerInitials(String name) {
  final words = name
      .replaceAllMapped(RegExp(r'([a-z])([A-Z])'), (m) => '${m[1]} ${m[2]}')
      .split(RegExp(r'[^A-Za-z0-9]+'))
      .where((word) => word.isNotEmpty)
      .toList();
  if (words.isEmpty) return '';
  if (words.length == 1) {
    return words.single
        .substring(0, words.single.length.clamp(0, 2))
        .toUpperCase();
  }
  return '${words[0][0]}${words[1][0]}'.toUpperCase();
}

class ProviderMark extends StatelessWidget {
  const ProviderMark({
    super.key,
    required this.instance,
    required this.name,
    this.size = WsMetrics.iconMd,
  });

  final String instance;
  final String name;
  final double size;

  @override
  Widget build(BuildContext context) {
    final tint = providerColor(context, _usageKeys[instance] ?? instance);
    final on = tint.computeLuminance() > 0.4 ? Colors.black : Colors.white;
    return Semantics(
      label: name,
      child: ExcludeSemantics(
        child: Container(
          width: size,
          height: size,
          alignment: Alignment.center,
          decoration: BoxDecoration(color: tint, shape: BoxShape.circle),
          child: Text(
            providerInitials(name),
            maxLines: 1,
            style: TextStyle(
              color: on,
              fontSize: size * 0.45,
              height: 1,
              fontWeight: WsMetrics.fwSemibold,
            ),
          ),
        ),
      ),
    );
  }
}
