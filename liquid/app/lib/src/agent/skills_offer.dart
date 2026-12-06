import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/skills.dart';
import '../session/session_state.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

Future<void> offerLiquidSkills(
  SessionState state, {
  required Future<BridgeSkillsOffer?> Function() offer,
  required Future<void> Function(BridgeSkillsOffer offer) approve,
}) async {
  final BridgeSkillsOffer shown;
  try {
    shown = await offer() ?? (throw const _NoOffer());
  } on _NoOffer {
    return;
  } on Object catch (error) {
    state.notify(
      NoticeLevel.error,
      'Could not check Liquid’s agent skills: $error',
    );
    return;
  }
  Future<void> install() async {
    try {
      await approve(shown);
      state.notify(NoticeLevel.info, 'Liquid’s agent skills are installed.');
    } on Object catch (error) {
      state.notify(
        NoticeLevel.error,
        'Liquid’s agent skills were not installed, so nothing changed: $error',
      );
    }
  }

  state.notify(
    NoticeLevel.warning,
    'Liquid’s agent skills wait for your approval',
    review: () => state.skillsOffer.value = (shown, install),
  );
}

class _NoOffer implements Exception {
  const _NoOffer();
}

Future<void> reviewLiquidSkills(
  BuildContext context,
  SessionState state,
  SkillsOffer shown,
) async {
  final approved = await showDialog<bool>(
    context: context,
    builder: (_) => SkillsOfferDialog(offer: shown.$1, approve: shown.$2),
  );
  if (approved != true) state.hideSkillsNotice();
}

class SkillsOfferDialog extends StatelessWidget {
  const SkillsOfferDialog({
    super.key,
    required this.offer,
    required this.approve,
  });

  final BridgeSkillsOffer offer;
  final Future<void> Function() approve;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return ActionDialog(
      title: offer.summary,
      dismiss: 'Not now',
      cancelled: false,
      actions: [
        PrimaryButton(
          label: 'Approve',
          onPressed: () async {
            final navigator = Navigator.of(context);
            await approve();
            navigator.pop(true);
          },
        ),
      ],
      children: [
        Text(
          'Agents in your threads use these skills to work in your Workspace with liq.',
          style: DangerDialog.text(context),
        ),
        for (final skill in offer.skills)
          Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            spacing: WsMetrics.space2,
            children: [
              Text(skill.name, style: monoStyle(context)),
              Text(skill.description, style: DangerDialog.text(context)),
              ExpansionTile(
                shape: const Border(),
                collapsedShape: const Border(),
                tilePadding: EdgeInsets.zero,
                childrenPadding: const EdgeInsets.only(
                  bottom: WsMetrics.space2,
                ),
                iconColor: ws.textMuted,
                collapsedIconColor: ws.textMuted,
                title: Text(
                  'Show SKILL.md',
                  style: monoStyle(context).copyWith(color: ws.textMuted),
                ),
                children: [Text(skill.content, style: monoStyle(context))],
              ),
            ],
          ),
      ],
    );
  }
}
