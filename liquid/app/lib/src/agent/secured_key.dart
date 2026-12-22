import 'package:flutter/material.dart';

import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

String secretFileNote({required bool many}) =>
    'Kept out of chat, in ${many ? 'private files' : 'a private file'} '
    'this agent’s commands can read for 24 hours';

class SecuredKeyIcon extends StatelessWidget {
  const SecuredKeyIcon({super.key});

  @override
  Widget build(BuildContext context) => Tooltip(
    message: secretFileNote(many: false),
    child: Icon(
      LucideIcons.lock,
      size: WsMetrics.iconSm,
      color: context.ws.success,
    ),
  );
}

class SecuredKeyChip extends StatelessWidget {
  const SecuredKeyChip(this.name, {super.key});

  final String name;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      constraints: const BoxConstraints(maxWidth: WsMetrics.fsSmall * 16),
      padding: const EdgeInsets.symmetric(
        horizontal: WsMetrics.space3,
        vertical: WsMetrics.space1,
      ),
      decoration: roundedBox(ws.subtle),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        spacing: WsMetrics.space2,
        children: [
          const SecuredKeyIcon(),
          Flexible(
            child: Text(
              name,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: smallStyle(ws.textMuted),
            ),
          ),
        ],
      ),
    );
  }
}
