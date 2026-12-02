import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'dart:async';

import 'package:liquid/src/agent/skills_offer.dart';
import 'package:liquid/src/agent/status_bar.dart';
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
    'a pending offer is a status notice whose Review opens the dialog',
    (tester) async {
      final state = SessionState(FakeAgentHost());
      addTearDown(state.dispose);
      await offerLiquidSkills(
        state,
        offer: () async => _offer,
        approve: (_) async {},
      );
      expect(
        state.notice.value?.text,
        'Liquid’s agent skills wait for your approval',
      );
      await pumpApp(
        tester,
        Scaffold(
          body: StatusBar(state: state, keys: ''),
        ),
      );
      await tap(tester, find.text('Review'));
      expect(state.skillsOffer.value?.$1, _offer);
    },
  );

  testWidgets('each skill shows the exact SKILL.md that approval installs', (
    tester,
  ) async {
    await pumpApp(
      tester,
      Builder(
        builder: (context) => TextButton(
          onPressed: () => showDialog<void>(
            context: context,
            builder: (_) =>
                SkillsOfferDialog(offer: _offer, approve: () async {}),
          ),
          child: const Text('open'),
        ),
      ),
    );
    await tap(tester, find.text('open'));
    expectNone(find.text('workspace skill content'));
    await tap(tester, find.text('Show SKILL.md').first);
    expectOne(find.text('workspace skill content'));
  });

  testWidgets('the dialog lists the skills, and Approve installs them', (
    tester,
  ) async {
    var approved = 0;
    await pumpApp(
      tester,
      Builder(
        builder: (context) => TextButton(
          onPressed: () => showDialog<void>(
            context: context,
            builder: (_) => SkillsOfferDialog(
              offer: _offer,
              approve: () async => approved++,
            ),
          ),
          child: const Text('open'),
        ),
      ),
    );
    await tap(tester, find.text('open'));
    for (final skill in _offer.skills) {
      expectOne(find.text(skill.name));
      expectOne(find.text(skill.description));
    }
    expectOne(find.text('Not now'));
    await tap(tester, find.text('Approve'));
    expect(approved, 1);
    expectNone(find.text('Approve'));
  });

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

  testWidgets('no offer leaves no notice, and a failed check says so', (
    tester,
  ) async {
    final quiet = SessionState(FakeAgentHost());
    addTearDown(quiet.dispose);
    await offerLiquidSkills(
      quiet,
      offer: () async => null,
      approve: (_) async {},
    );
    expect(quiet.notice.value, isNull);

    final failed = SessionState(FakeAgentHost());
    addTearDown(failed.dispose);
    await offerLiquidSkills(
      failed,
      offer: () async => throw StateError('the service stopped'),
      approve: (_) async {},
    );
    expect(failed.notice.value?.level, NoticeLevel.error);
  });
}
