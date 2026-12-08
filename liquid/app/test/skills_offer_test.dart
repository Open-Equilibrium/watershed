import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'dart:async';

import 'package:liquid/src/agent/skills_offer.dart';
import 'package:liquid/src/rust/api/skills.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

const _offer = BridgeSkillsOffer(
  number: 7,
  summary: "Add Liquid's agent skills",
  skills: [
    BridgeSkill(
      name: 'liquid-workspace',
      description: "For any work in the person's Liquid Workspace (Pages, text, access, grants).",
      content: 'workspace skill content',
    ),
    BridgeSkill(
      name: 'liquid-tables',
      description: 'For Liquid Tables: fields, formulas, Views, rows.',
      content: 'tables skill content',
    ),
    BridgeSkill(
      name: 'liquid-apps',
      description: 'For building or changing Liquid Apps.',
      content: 'apps skill content',
    ),
  ],
);

void main() {
  testWidgets(
    'Not now hides the skills notice from the status bar and its list',
    (tester) async {
      final state = SessionState(FakeAgentHost());
      addTearDown(state.dispose);
      await offerLiquidSkills(
        state,
        offer: () async => _offer,
        approve: (_) async {},
      );
      state.notice.value!.review!();
      await pumpApp(
        tester,
        Builder(
          builder: (context) => TextButton(
            onPressed: () => unawaited(
              reviewLiquidSkills(context, state, state.skillsOffer.value!),
            ),
            child: const Text('open'),
          ),
        ),
      );
      await tap(tester, find.text('open'));
      await tap(tester, find.text('Not now'));

      expect(state.notice.value, isNull);
      expect(
        state.notices.value.where((notice) => notice.review != null),
        isEmpty,
      );
    },
  );
}
