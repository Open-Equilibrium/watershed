import 'package:flutter/material.dart';

import '../rust/api/git.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'candidate_picker.dart';
import 'failures.dart';
import 'pull_request_checks.dart';
import 'pull_request_review.dart';

const _reviewerWords = (
  open: 'Request a review',
  disabled: 'Asking someone to review needs write access on this repository',
  search: 'Search people with access',
  empty: 'Nobody else has access to this repository.',
  noMatch: 'Nobody with access matches that.',
  unread: 'The people with access could not be read.',
  checked: 'Already asked',
  truncated:
      'This repository has more people with access than are listed here. Ask '
      'for the rest on the host.',
  searching:
      'This repository has more people with access than are listed here. '
      'Search to find them.',
  searched:
      'More people match than the host returned. Keep typing to narrow it '
      'down.',
  searchFailed: _searchFailed,
);

String _searchFailed(Object error) =>
    'Only the people already listed are matched: the host search failed. '
    '$error';

const _labelWords = (
  open: 'Change labels',
  disabled: 'Changing labels needs triage access on this repository',
  search: 'Search labels',
  empty: 'This repository has no labels.',
  noMatch: 'No label matches that.',
  unread: 'The labels could not be read.',
  checked: 'Applied',
  truncated:
      'This repository has more labels than are listed here. Apply the rest '
      'on the host.',
  searching: '',
  searched: '',
  searchFailed: _searchFailed,
);

Color? labelColor(String? hex) {
  final digits = hex?.replaceFirst('#', '');
  final value = digits?.length == 6 ? int.tryParse(digits!, radix: 16) : null;
  return value == null ? null : Color(0xff000000 | value);
}

class PullRequestPeople extends StatelessWidget {
  const PullRequestPeople({
    super.key,
    required this.state,
    required this.git,
    required this.detail,
    required this.activity,
    required this.onChanged,
  });

  final SessionState state;
  final GitBackend git;
  final BridgePullRequestDetail detail;
  final BridgePullRequestActivity? activity;
  final Future<void> Function() onChanged;

  String _names(List<Candidate> people) =>
      people.map((person) => person.label).join(', ');

  Future<CandidateRead> _reviewers([String? query]) async {
    final read = await git.reviewerCandidates(detail.number, query: query);
    return (
      truncated: read.truncated,
      candidates: [
        for (final candidate in read.candidates)
          (
            key: '${candidate.reviewer.kind}:${candidate.reviewer.id}',
            label: candidate.login,
            detail: candidate.name == candidate.login ? null : candidate.name,
            note: candidate.reviewer.kind == 'team' ? 'team' : null,
            swatch: null,
            on: candidate.requested,
          ),
      ],
    );
  }

  Future<void> _request(List<Candidate> people, {required bool asked}) async {
    if (people.isEmpty) return;
    await state.reported(
      asked
          ? 'Could not ask ${_names(people)} for a review'
          : 'Could not take back the review request to ${_names(people)}',
      () => git.requestReviewers(detail.number, [
        for (final person in people)
          BridgeReviewer(
            kind: person.key.substring(0, person.key.indexOf(':')),
            id: person.key.substring(person.key.indexOf(':') + 1),
          ),
      ], requested: asked),
    );
  }

  Future<CandidateRead> _labels() async {
    final read = await git.labelCandidates(detail.number);
    return (
      truncated: read.truncated,
      candidates: [
        for (final label in read.candidates)
          (
            key: label.name,
            label: label.shown,
            detail: label.description,
            note: null,
            swatch: labelColor(label.color),
            on: label.applied,
          ),
      ],
    );
  }

  Future<void> _label(List<Candidate> labels, {required bool applied}) async {
    if (labels.isEmpty) return;
    await state.reported(
      applied
          ? 'Could not put ${_names(labels)} on'
          : 'Could not take ${_names(labels)} off',
      () => git.setPullRequestLabels(detail.number, [
        for (final label in labels) label.key,
      ], applied: applied),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final may = detail.may;
    final muted = smallStyle(ws.textMuted);
    final outcomes = latestReviewOutcomes(activity?.events ?? const []);
    final answered = {for (final entry in outcomes) entry.login?.toLowerCase()};
    final waiting = [
      for (final login in detail.reviewers ?? const <String>[])
        if (!answered.contains(login.toLowerCase())) login,
    ];
    final labels = detail.labels ?? const <BridgePullRequestLabel>[];
    final decision = detail.reviewDecision;
    Widget row(String name, List<Widget> children) => Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        SizedBox(
          width: 88,
          child: Padding(
            padding: const EdgeInsets.symmetric(vertical: WsMetrics.space1),
            child: Text(name, style: muted),
          ),
        ),
        Expanded(
          child: Wrap(
            spacing: WsMetrics.space2,
            runSpacing: WsMetrics.space1,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: children,
          ),
        ),
      ],
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: WsMetrics.space1,
      children: [
        if (detail.reviewers != null || may.requestReviewers != null)
          row('Reviewers', [
            if (outcomes.isEmpty && waiting.isEmpty && decision == null)
              Text('None', style: muted),
            for (final entry in outcomes) _Reviewer(entry: entry),
            for (final login in waiting)
              Tooltip(
                message: '$login was asked for a review',
                child: Text(login, style: smallStyle(ws.text)),
              ),
            if (decision != null)
              Text(reviewDecisionLabel(decision), style: muted),
            if (may.requestReviewers case final allowed?)
              CandidatePicker(
                key: const Key('reviewers'),
                icon: LucideIcons.userPlus,
                words: _reviewerWords,
                enabled: allowed,
                read: _reviewers,
                search: may.searchReviewers ? _reviewers : null,
                save: (add, remove) async {
                  await _request(remove, asked: false);
                  await _request(add, asked: true);
                  await onChanged();
                },
              ),
          ]),
        if (labels.isNotEmpty || may.label != null)
          row('Labels', [
            if (labels.isEmpty) Text('None', style: muted),
            for (final label in labels) _Label(label: label),
            if (may.label case final allowed?)
              CandidatePicker(
                key: const Key('labels'),
                icon: LucideIcons.tag,
                words: _labelWords,
                enabled: allowed,
                read: _labels,
                save: (add, remove) async {
                  await _label(add, applied: true);
                  await _label(remove, applied: false);
                  await onChanged();
                },
              ),
          ]),
      ],
    );
  }
}

class _Reviewer extends StatelessWidget {
  const _Reviewer({required this.entry});

  final ReviewerOutcome entry;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final approved = entry.outcome == ReviewOutcome.approved;
    final (icon, tone) = approved
        ? (LucideIcons.check, ws.success)
        : (LucideIcons.x, ws.danger);
    final name = entry.login ?? 'ghost';
    final said = approved ? 'approved' : 'requested changes';
    return Tooltip(
      message: entry.stale
          ? '$name $said before the latest commit'
          : '$name $said',
      child: Opacity(
        opacity: entry.stale ? 0.6 : 1,
        child: Row(
          mainAxisSize: MainAxisSize.min,
          spacing: WsMetrics.space1,
          children: [
            Text(name, style: smallStyle(ws.text)),
            Icon(icon, size: WsMetrics.iconSm, color: tone),
          ],
        ),
      ),
    );
  }
}

class _Label extends StatelessWidget {
  const _Label({required this.label});

  final BridgePullRequestLabel label;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      constraints: const BoxConstraints(maxWidth: 192),
      padding: const EdgeInsets.symmetric(
        horizontal: WsMetrics.space2,
        vertical: 2,
      ),
      decoration: roundedBox(ws.subtle),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        spacing: WsMetrics.space1,
        children: [
          if (labelColor(label.color) case final color?)
            Container(
              width: 8,
              height: 8,
              decoration: BoxDecoration(color: color, shape: BoxShape.circle),
            ),
          Flexible(
            child: Text(
              label.name,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: smallStyle(ws.text),
            ),
          ),
        ],
      ),
    );
  }
}
