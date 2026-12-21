import 'package:flutter/material.dart';

import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class MenuTrigger extends StatelessWidget {
  const MenuTrigger(this.label, {super.key, this.weight});

  final String label;
  final FontWeight? weight;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      height: 28,
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
      decoration: roundedBox(null, border: ws.borderStrong),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Flexible(
            child: Text(
              label,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: Theme.of(context).textTheme.labelMedium
                  ?.copyWith(fontWeight: weight),
            ),
          ),
          const SizedBox(width: WsMetrics.space2),
          Icon(LucideIcons.chevronDown, size: 13, color: ws.textFaint),
        ],
      ),
    );
  }
}
