import 'package:flutter/material.dart';

import '../controls.dart';
import '../diff/diff_model.dart';
import '../rust/api/git.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/markdown_view.dart';

const guidePollEvery = Duration(seconds: 5);
const guideGiveUpAfter = Duration(seconds: 60);
const guideWatchLimit = Duration(minutes: 30);
const _excerptMax = 40;

const _attention = {
  'tradeoff': 'A tradeoff to weigh',
  'contract': 'A contract to check',
  'product': 'A product call',
  'risk': 'A risk to judge',
  'accessibility': 'An accessibility call',
};

class PullRequestGuide extends StatefulWidget {
  const PullRequestGuide({
    super.key,
    required this.guide,
    required this.files,
    required this.onWrite,
    required this.onOpenCode,
  });

  final BridgeReviewGuide? guide;
  final List<BridgePullRequestFile>? files;
  final VoidCallback onWrite;
  final ValueChanged<String?> onOpenCode;

  @override
  State<PullRequestGuide> createState() => _PullRequestGuideState();
}

class _PullRequestGuideState extends State<PullRequestGuide> {
  var _stop = 0;
  var _details = false;

  Widget _technical(String? detail, TextStyle muted) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      if (detail != null && detail.isNotEmpty)
        GhostButton(
          label: 'Technical details',
          onPressed: () => setState(() => _details = !_details),
        ),
      if (_details && detail != null) SelectableText(detail, style: muted),
    ],
  );

  Widget _empty(
    String title,
    String text, {
    (String, VoidCallback)? action,
    String? detail,
  }) {
    final ws = context.ws;
    final muted = TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textMuted);
    return Center(
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: readingWidth),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          spacing: WsMetrics.space2,
          children: [
            Text(
              title,
              style: TextStyle(
                fontSize: WsMetrics.fsCompact,
                fontWeight: WsMetrics.fwMedium,
                color: ws.text,
              ),
            ),
            if (text.isNotEmpty)
              Text(text, textAlign: TextAlign.center, style: muted),
            if (action case (final label, final run))
              SecondaryButton(label: label, onPressed: run),
            _technical(detail, muted),
          ],
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final state = widget.guide;
    final guide = state?.guide;
    final run = state?.run;
    final running = run != null && !run.failed;
    final failed =
        run != null && run.failed && run.headSha == state?.currentHeadSha;
    final files = widget.files;
    if (guide == null) {
      if (files != null && files.isEmpty) {
        return _empty(
          'No review guide yet',
          'This change has no files to tour.',
        );
      }
      if (running) {
        return _empty(
          'Writing a review guide',
          'An agent is reading the change. A large one takes a few minutes.',
        );
      }
      if (failed) {
        return _empty(
          'Could not write a review guide',
          '',
          action: ('Try again', widget.onWrite),
          detail: run.detail,
        );
      }
      return _empty(
        'No review guide yet',
        'A guide is a tour of the change: stops through the code in reading '
            'order, with the calls only a maintainer can make.',
        action: ('Write guide', widget.onWrite),
      );
    }
    if (guide.stops.isEmpty) {
      return _empty('No review guide yet', 'This change has no files to tour.');
    }
    final ws = context.ws;
    final muted = TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textMuted);
    final current = state?.currentHeadSha;
    final stale = current != null && current != guide.headSha;
    final index = _stop.clamp(0, guide.stops.length - 1);
    final stop = guide.stops[index];
    final next = index + 1 < guide.stops.length ? guide.stops[index + 1] : null;
    void go(int to) => setState(() => _stop = to);
    return SingleChildScrollView(
      padding: const EdgeInsets.only(bottom: WsMetrics.space4),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: WsMetrics.space3,
        children: [
          if (running)
            Text(
              'Rewriting this guide. You will be told when the new one is '
              'ready.',
              style: muted,
            )
          else if (failed)
            _Banner(
              text: 'Could not rewrite this guide.',
              onRewrite: widget.onWrite,
              details: _technical(run.detail, muted),
            )
          else if (stale)
            _Banner(
              text: 'Written before the latest push.',
              onRewrite: widget.onWrite,
            ),
          if (files == null)
            Text(
              'The diff could not be loaded, so excerpts are missing.',
              style: muted,
            ),
          Row(
            spacing: WsMetrics.space2,
            children: [
              Text('Review tour', style: muted),
              Text('Stop ${index + 1}', style: muted),
              const Spacer(),
              if (index > 0)
                LiquidIconButton(
                  icon: LucideIcons.chevronLeft,
                  tooltip: 'Previous stop',
                  onPressed: () => go(index - 1),
                ),
              if (next != null)
                LiquidIconButton(
                  icon: LucideIcons.chevronRight,
                  tooltip: 'Next stop',
                  onPressed: () => go(index + 1),
                ),
            ],
          ),
          Text(
            stop.title,
            style: TextStyle(
              fontSize: WsMetrics.fsCompact,
              fontWeight: WsMetrics.fwMedium,
              color: ws.text,
            ),
          ),
          MarkdownView(text: stop.summary, chat: true),
          if (stop.attentionKind case final kind?)
            Container(
              padding: const EdgeInsets.all(WsMetrics.space2),
              decoration: BoxDecoration(
                color: ws.warningSubtle,
                borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
              ),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                spacing: WsMetrics.space1,
                children: [
                  Text(
                    _attention[kind] ?? 'Look closely',
                    style: muted.copyWith(fontWeight: WsMetrics.fwMedium),
                  ),
                  if (stop.attentionNote case final note?)
                    MarkdownView(text: note, chat: true),
                ],
              ),
            ),
          if (files != null)
            for (final excerpt in stop.excerpts)
              _Excerpt(
                excerpt: excerpt,
                file: files
                    .where((file) => file.key == excerpt.key)
                    .firstOrNull,
                onOpenCode: widget.onOpenCode,
              ),
          if (stop.notes.isNotEmpty) ...[
            _Heading('Notes on this stop'),
            for (final note in stop.notes)
              Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    '${note.path}:${note.line} · ${note.title}',
                    style: muted,
                  ),
                  MarkdownView(text: note.body, chat: true),
                ],
              ),
          ],
          if (stop.files.isNotEmpty) ...[
            _Heading('Files in this stop'),
            for (final file in stop.files)
              Text(
                file.note == null ? file.path : '${file.path} · ${file.note}',
                style: muted,
              ),
          ],
          if (stop.questions.isNotEmpty) ...[
            _Heading('Questions to consider'),
            for (final question in stop.questions)
              MarkdownView(text: question, chat: true),
          ],
          Align(
            alignment: Alignment.centerLeft,
            child: next == null
                ? PrimaryButton(
                    label: 'Finish review',
                    onPressed: () => widget.onOpenCode(null),
                  )
                : SecondaryButton(
                    label: 'Next: ${next.title}',
                    icon: LucideIcons.arrowRight,
                    onPressed: () => go(index + 1),
                  ),
          ),
        ],
      ),
    );
  }
}

class _Banner extends StatelessWidget {
  const _Banner({required this.text, required this.onRewrite, this.details});

  final String text;
  final VoidCallback onRewrite;
  final Widget? details;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      padding: const EdgeInsets.all(WsMetrics.space2),
      decoration: BoxDecoration(
        color: ws.subtle,
        border: Border.all(color: ws.border),
        borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              Expanded(
                child: Text(
                  text,
                  style: TextStyle(fontSize: WsMetrics.fsSmall, color: ws.text),
                ),
              ),
              GhostButton(label: 'Rewrite', onPressed: onRewrite),
            ],
          ),
          ?details,
        ],
      ),
    );
  }
}

class _Heading extends StatelessWidget {
  const _Heading(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Text(
    text,
    style: TextStyle(
      fontSize: WsMetrics.fsSmall,
      fontWeight: WsMetrics.fwMedium,
      color: context.ws.textMuted,
    ),
  );
}

class _Excerpt extends StatelessWidget {
  const _Excerpt({
    required this.excerpt,
    required this.file,
    required this.onOpenCode,
  });

  final BridgeGuideExcerpt excerpt;
  final BridgePullRequestFile? file;
  final ValueChanged<String?> onOpenCode;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textMuted);
    final mono = monoStyle(context).copyWith(fontSize: WsMetrics.fsSmall);
    final old = excerpt.side == 'old';
    final lines = [
      for (final line in parsePatch(file?.patch ?? ''))
        if (line.kind != DiffKind.hunk)
          if ((old ? line.oldNumber : line.newNumber) case final number?)
            if (number >= excerpt.start && number <= excerpt.end) line,
    ];
    final shown = lines.take(_excerptMax).toList();
    return Container(
      decoration: BoxDecoration(
        border: Border.all(color: ws.border),
        borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
      ),
      padding: const EdgeInsets.all(WsMetrics.space2),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: WsMetrics.space1,
        children: [
          if (excerpt.caption.isNotEmpty)
            Text(
              excerpt.caption,
              style: TextStyle(fontSize: WsMetrics.fsSmall, color: ws.text),
            ),
          Row(
            children: [
              Expanded(child: Text(excerpt.path, style: mono)),
              GhostButton(
                label: 'Open in Code',
                onPressed: () => onOpenCode(excerpt.path),
              ),
            ],
          ),
          if (file == null)
            Text('This file is not in the loaded diff.', style: muted)
          else ...[
            for (final line in shown)
              Container(
                color: switch (line.kind) {
                  DiffKind.added => ws.diffAdd,
                  DiffKind.removed => ws.diffDel,
                  _ => null,
                },
                child: Text(line.text, style: mono),
              ),
            if (lines.length > shown.length)
              Text(
                'showing ${shown.length} of ${lines.length} diff lines',
                style: muted,
              ),
          ],
        ],
      ),
    );
  }
}
