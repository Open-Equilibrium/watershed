import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../menu.dart';
import '../owned_subtree.dart';
import '../rust/api/details.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/section/section_links.dart';
import 'provider_mark.dart';
import 'usage_credits.dart';
import 'usage_limits.dart';
import 'usage_overview.dart';
import 'usage_providers.dart';
import 'usage_quotas.dart';

const _headlineWidth = 176.0;
const _segmentHeight = 32.0;

String paceTip(UsagePace pace) => switch (pace) {
  UsagePace.ahead => 'Ahead of pace: spending faster than the window elapses',
  UsagePace.on => 'On pace with the window',
  UsagePace.under => 'Under pace: headroom left for the rest of the window',
};

IconData paceIcon(UsagePace pace) => switch (pace) {
  UsagePace.ahead => LucideIcons.trendingUp,
  UsagePace.on => LucideIcons.gauge,
  UsagePace.under => LucideIcons.trendingDown,
};

Color? accountAccent(String? hex) {
  final match = RegExp(r'^#([0-9a-fA-F]{6})$').firstMatch(hex?.trim() ?? '');
  return match == null
      ? null
      : Color(0xFF000000 | int.parse(match.group(1)!, radix: 16));
}

String resetWindowKey(LimitAccount account, int now) {
  final window = collectLimitPools([
    account,
  ], now).expand(displayWindows).firstOrNull;
  return window == null ? '' : '${window.kind}:${window.id}';
}

Future<void> useResetCreditConfirmed(
  BuildContext context,
  CreditUses credits,
  LimitAccount account,
  String window,
  ResetChoice choice,
) async {
  final confirmed = await showOwnedDialog<bool>(
    context: context,
    builder: (context) => ActionDialog(
      title: 'Use a reset credit?',
      actions: [
        Builder(
          builder: (context) => PrimaryButton(
            label: 'Use credit',
            focusable: true,
            onPressed: () => Navigator.of(context).pop(true),
          ),
        ),
      ],
      children: [Text(choice.confirmation, style: DangerDialog.text(context))],
    ),
  );
  if (confirmed != true || !context.mounted) return;
  if (credits.hold(account) != null) return;
  await credits.use(account, window, choice.creditId);
}

class ResetCreditButton extends StatelessWidget {
  const ResetCreditButton({
    super.key,
    required this.choice,
    required this.hold,
    required this.onPressed,
  });

  final ResetChoice choice;
  final CreditHold? hold;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) => SecondaryButton(
    focusable: true,
    label: hold?.using ?? false ? 'Using…' : choice.action,
    onPressed: hold != null ? null : onPressed,
    disabledReason: hold?.reason,
  );
}

class HiddenAddress extends StatefulWidget {
  const HiddenAddress(
    this.address, {
    super.key,
    required this.what,
    required this.noun,
    required this.style,
  });

  final String address;
  final String what;
  final String noun;
  final TextStyle style;

  @override
  State<HiddenAddress> createState() => _HiddenAddressState();
}

class _HiddenAddressState extends State<HiddenAddress> {
  var _revealed = false;

  @override
  Widget build(BuildContext context) => Tooltip(
    message: 'Click to ${_revealed ? 'hide' : 'reveal'} ${widget.noun}',
    child: InkWell(
      onTap: () => setState(() => _revealed = !_revealed),
      child: Semantics(
        button: true,
        label: 'Toggle account ${widget.what} visibility',
        child: Text(_revealed ? widget.address : '•' * 12, style: widget.style),
      ),
    ),
  );
}

String accountInitials(String email) {
  final [local, ...rest] = email.split('@');
  final initials = [
    if (local.isNotEmpty) local[0],
    if (rest.firstOrNull case final domain? when domain.isNotEmpty) domain[0],
  ].join().toUpperCase();
  return initials.isEmpty ? '?' : initials;
}

String _shortName(LimitAccount account) =>
    account.name ??
    switch (account.email) {
      final email? => accountInitials(email),
      null => driverName(account.driver),
    };

String? _until(int? at, int now, String prefix) {
  if (at == null) return null;
  if (at <= now) return 'resets now';
  if (at - now < 60000) return 'Resets momentarily';
  return '$prefix ${countdown(at - now)}';
}

String _credits(int count) =>
    '$count reset ${count == 1 ? 'credit' : 'credits'} banked';

class UsageLimitsView extends StatefulWidget {
  const UsageLimitsView({
    super.key,
    required this.hosts,
    required this.failures,
    required this.now,
    required this.credits,
  });

  final List<HostLimits> hosts;
  final List<String> failures;
  final int now;
  final CreditUses credits;

  @override
  State<UsageLimitsView> createState() => _UsageLimitsViewState();
}

class _UsageLimitsViewState extends State<UsageLimitsView> {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = smallStyle(ws.textMuted);
    final pools = collectLimitPools(
      collectLimitAccounts(widget.hosts),
      widget.now,
    );
    final notices = limitNotices(widget.hosts);
    final links = externalUsageLinks(widget.hosts);
    final quotas = quotaSources(widget.hosts);
    final unplaced = [
      for (final link in links)
        if (!pools.any((pool) => pool.driver == link.driver)) link,
    ];
    return ListView(
      padding: const EdgeInsets.fromLTRB(
        WsMetrics.space4,
        0,
        WsMetrics.space4,
        WsMetrics.space4,
      ),
      children: [
        if (pools.isEmpty && notices.isEmpty && links.isEmpty && quotas.isEmpty)
          Text(
            'No provider on the selected agent hosts reports subscription '
            'limits.',
            style: muted,
          ),
        for (final pool in pools) _pool(context, pool, links),
        for (final source in quotas) _quotas(context, source),
        for (final link in unplaced) _external(context, link),
        if (notices.isNotEmpty) _notices(context, notices, ws.warning),
        if (widget.failures.isNotEmpty)
          _notices(context, widget.failures, ws.danger),
      ],
    );
  }

  Widget _notices(BuildContext context, List<String> notices, Color tone) =>
      Padding(
        padding: const EdgeInsets.only(bottom: WsMetrics.space4),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: WsMetrics.space2,
          children: [
            Icon(
              LucideIcons.triangleAlert,
              size: WsMetrics.iconSm,
              color: tone,
            ),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                spacing: WsMetrics.space1,
                children: [
                  for (final notice in notices)
                    Text(notice, style: smallStyle(context.ws.text)),
                ],
              ),
            ),
          ],
        ),
      );

  Widget _quotas(BuildContext context, QuotaSource source) {
    final ws = context.ws;
    final muted = smallStyle(ws.textMuted);
    return Container(
      key: ValueKey('quota:${source.key}'),
      margin: const EdgeInsets.only(bottom: WsMetrics.space4),
      padding: const EdgeInsets.all(WsMetrics.space4),
      decoration: roundedBox(null, border: ws.border),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: WsMetrics.space3,
        children: [
          Text(source.label, style: compactStyle(ws.text, WsMetrics.fwMedium)),
          for (final account in source.accounts)
            Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              spacing: WsMetrics.space1,
              children: [
                Text(account.provider, style: smallStyle(ws.text)),
                for (final window in account.limits.windows)
                  MergeSemantics(
                    child: Row(
                      spacing: WsMetrics.space3,
                      children: [
                        Expanded(child: Text(window.label, style: muted)),
                        Text(
                          [
                            '${shownUsage(remainingOf(window))}% '
                                '$shownUsageWord',
                            ?resetsIn(resetOf(window), widget.now),
                          ].join(' · '),
                          style: muted,
                        ),
                      ],
                    ),
                  ),
              ],
            ),
        ],
      ),
    );
  }

  Widget _pool(BuildContext context, LimitPool pool, List<ExternalLink> links) {
    final ws = context.ws;
    final name = driverName(pool.driver);
    return Padding(
      padding: const EdgeInsets.only(bottom: WsMetrics.space6),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: WsMetrics.space3,
        children: [
          Row(
            spacing: WsMetrics.space2,
            children: [
              ProviderMark(instance: pool.driver, name: name),
              Text(name, style: compactStyle(ws.text, WsMetrics.fwMedium)),
              for (final link in links)
                if (link.driver == pool.driver)
                  MenuButton<void>(
                    icon: LucideIcons.info,
                    tooltip: link.label,
                    width: 300,
                    entries: (_) => [
                      _popup(
                        Padding(
                          padding: const EdgeInsets.all(WsMetrics.space2),
                          child: _externalBody(context, link),
                        ),
                      ),
                    ],
                  ),
            ],
          ),
          for (final window in displayWindows(pool))
            _window(context, pool, window),
        ],
      ),
    );
  }

  Widget _window(BuildContext context, LimitPool pool, PoolWindow window) {
    final ws = context.ws;
    final cursor = cursorWindow(window, pool);
    final label = cursor == null ? window.label : cursor.label;
    final refill = window.resets
        .where((reset) => reset.at > widget.now && reset.restores > 0)
        .firstOrNull;
    final headline = Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: WsMetrics.space1,
      children: [
        if (label != null)
          Text(label, style: compactStyle(ws.text, WsMetrics.fwMedium)),
        Row(
          spacing: WsMetrics.space2,
          children: [
            Text(
              '${shownUsage(window.remainingPercent)}%',
              style: headingStyle(28, 34, ws.text),
            ),
            Text(shownUsageWord, style: smallStyle(ws.textMuted)),
            if (window.pace case final pace?)
              Tooltip(
                message: paceTip(pace),
                child: Icon(
                  paceIcon(pace),
                  size: WsMetrics.iconSm,
                  color: ws.textMuted,
                ),
              ),
          ],
        ),
        if (refill != null && window.columns.length > 1)
          Text(
            '↻ +${refill.restores}% in ${countdown(refill.at - widget.now)}',
            style: smallStyle(ws.textMuted),
          ),
      ],
    );
    final key = '${window.kind}:${window.id}';
    final bar = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: WsMetrics.space1,
      children: [
        Row(
          spacing: WsMetrics.space1,
          children: [
            for (final (account, member) in window.columns)
              Expanded(
                child: member == null
                    ? _missing(context, window, account)
                    : _segment(context, window, key, account, member),
              ),
          ],
        ),
        for (final (account, _) in window.columns)
          if (widget.credits.status(account, key) case final status?)
            Text(
              '${_shortName(account)}: $status',
              style: smallStyle(ws.textMuted),
            ),
      ],
    );
    return Container(
      key: ValueKey('${pool.driver}:$key'),
      padding: const EdgeInsets.all(WsMetrics.space4),
      decoration: roundedBox(null, border: ws.border),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: WsMetrics.space3,
        children: [
          LayoutBuilder(
            builder: (context, constraints) => constraints.maxWidth < 520
                ? Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    spacing: WsMetrics.space3,
                    children: [headline, bar],
                  )
                : Row(
                    spacing: WsMetrics.space6,
                    children: [
                      SizedBox(width: _headlineWidth, child: headline),
                      Expanded(child: bar),
                    ],
                  ),
          ),
          if (cursor?.description case final description?)
            Text(description, style: smallStyle(ws.textMuted)),
        ],
      ),
    );
  }

  Widget _missing(
    BuildContext context,
    PoolWindow window,
    LimitAccount account,
  ) {
    final ws = context.ws;
    if (window.kind != 'monthly' || !account.zeroSpendCap) {
      return const SizedBox(height: _segmentHeight);
    }
    return Container(
      height: _segmentHeight,
      alignment: Alignment.center,
      decoration: roundedBox(null, border: ws.border),
      child: Text(
        '${_shortName(account)} \$0 cap',
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: smallStyle(ws.textMuted),
      ),
    );
  }

  Widget _segment(
    BuildContext context,
    PoolWindow window,
    String key,
    LimitAccount account,
    PoolMember member,
  ) {
    final ws = context.ws;
    final now = widget.now;
    final remaining = remainingOf(member.window);
    final shown = shownUsage(remaining);
    final timeLeft = timeLeftPercent(member.window, now);
    final reset = window.resets
        .where((reset) => reset.member.account == account)
        .firstOrNull;
    final at = resetOf(member.window);
    final credits = account.credits?.available ?? 0;
    final name = _shortName(account);
    final several = window.columns.length > 1;
    final refill = remaining < 100 && reset != null && member.refill > 0
        ? math.min(100.0 - remaining, member.refill)
        : 0.0;
    final color =
        accountAccent(account.accentColor) ??
        driverColor(context, account.driver);
    final label = [
      '$name: $shown% $shownUsageWord',
      ?_until(at, now, 'resets in'),
      if (timeLeft != null) '$timeLeft% of the window left',
      if (credits > 0) _credits(credits),
    ].join(', ');
    final text = smallStyle(ws.text, WsMetrics.fwMedium);
    final resets = _until(at, now, '↻');
    final segment = Container(
      height: _segmentHeight,
      clipBehavior: Clip.antiAlias,
      decoration: roundedBox(ws.surface),
      child: CustomPaint(
        painter: _SegmentPainter(
          shown: shown / 100,
          refill: refill / 100,
          used: usageShownAsUsed,
          tick: timeLeft == null ? null : shownUsage(timeLeft) / 100,
          fill: color,
          mark: ws.text,
        ),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
          child: Row(
            spacing: WsMetrics.space2,
            children: [
              Expanded(
                child: Text.rich(
                  TextSpan(text: several ? '$name $shown%' : '', style: text),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                ),
              ),
              if (resets != null)
                Flexible(
                  child: Text(
                    resets,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: smallStyle(ws.textMuted),
                  ),
                ),
              if (credits > 0) ...[
                Icon(LucideIcons.ticket, size: 12, color: ws.text),
                Text('$credits', style: text),
              ],
            ],
          ),
        ),
      ),
    );
    Future<void> open(BuildContext context) async {
      final box = context.findRenderObject()! as RenderBox;
      final below = box.localToGlobal(
        Offset(0, box.size.height + WsMetrics.space1),
        ancestor: Navigator.of(context).context.findRenderObject(),
      );
      final choice = await showContextMenu<ResetChoice>(
        context,
        below,
        (choose) => [
          _popup(
            _SegmentDetails(
              account: account,
              window: member.window,
              restores: reset?.restores ?? 0,
              now: now,
              hold: widget.credits.hold(account),
              choose: choose,
            ),
          ),
        ],
        width: 300,
      );
      if (choice != null && mounted) {
        await useResetCreditConfirmed(
          this.context,
          widget.credits,
          account,
          key,
          choice,
        );
      }
    }

    return Builder(
      builder: (context) => ChromeButton(
        label: label,
        tooltip: label,
        onPressed: () => unawaited(open(context)),
        builder: (context, _, focused) => FocusRing(
          shown: focused,
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(WsMetrics.radius),
          ),
          child: segment,
        ),
      ),
    );
  }

  MenuWidget _popup(Widget child) =>
      MenuWidget(Shortcuts(shortcuts: activateKeys, child: child));

  Widget _externalBody(BuildContext context, ExternalLink link) {
    final ws = context.ws;
    final message = link.url == chatgptUsageUrl
        ? 'Liquid cannot show limits for ChatGPT connections. View your usage '
              'in ChatGPT, or use a Codex CLI subscription login to see limits '
              'here.'
        : link.message;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: WsMetrics.space1,
      children: [
        if (message != null) Text(message, style: smallStyle(ws.text)),
        Text(link.accounts.join(', '), style: smallStyle(ws.textMuted)),
        GhostButton(
          label: 'Manage usage',
          icon: LucideIcons.externalLink,
          focusable: true,
          onPressed: () => unawaited(Links.browse(link.url)),
        ),
      ],
    );
  }

  Widget _external(BuildContext context, ExternalLink link) {
    final ws = context.ws;
    return Container(
      margin: const EdgeInsets.only(bottom: WsMetrics.space4),
      padding: const EdgeInsets.all(WsMetrics.space4),
      decoration: roundedBox(null, border: ws.border),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: WsMetrics.space1,
        children: [
          Text(link.label, style: compactStyle(ws.text, WsMetrics.fwMedium)),
          _externalBody(context, link),
        ],
      ),
    );
  }
}

class _SegmentPainter extends CustomPainter {
  _SegmentPainter({
    required this.shown,
    required this.refill,
    required this.used,
    required this.tick,
    required this.fill,
    required this.mark,
  });

  final double shown;
  final double refill;
  final bool used;
  final double? tick;
  final Color fill;
  final Color mark;

  @override
  void paint(Canvas canvas, Size size) {
    final filled = size.width * shown.clamp(0, 1);
    canvas.drawRect(
      Rect.fromLTWH(0, 0, filled, size.height),
      Paint()..color = fill.withValues(alpha: 0.35),
    );
    final hatch = size.width * refill.clamp(0, 1);
    if (hatch > 0) {
      final right = used ? filled : size.width;
      final area = Rect.fromLTRB(
        math.max(0, right - hatch),
        0,
        right,
        size.height,
      );
      canvas
        ..save()
        ..clipRect(area);
      final line = Paint()
        ..color = fill.withValues(alpha: 0.4)
        ..strokeWidth = 1;
      for (var x = area.left - size.height; x < area.right; x += 6) {
        canvas.drawLine(
          Offset(x, size.height),
          Offset(x + size.height, 0),
          line,
        );
      }
      canvas.restore();
    }
    if (tick case final tick?) {
      final at = (size.width * tick).clamp(1.0, math.max(1.0, size.width - 1));
      canvas.drawRect(
        Rect.fromLTWH(at - 1, 2, 2, size.height - 4),
        Paint()..color = mark,
      );
    }
  }

  @override
  bool shouldRepaint(_SegmentPainter old) =>
      old.shown != shown ||
      old.refill != refill ||
      old.used != used ||
      old.tick != tick ||
      old.fill != fill ||
      old.mark != mark;
}

class _SegmentDetails extends StatelessWidget {
  const _SegmentDetails({
    required this.account,
    required this.window,
    required this.restores,
    required this.now,
    required this.hold,
    required this.choose,
  });

  final LimitAccount account;
  final BridgeUsageWindow window;
  final int restores;
  final int now;
  final CreditHold? hold;
  final ValueChanged<ResetChoice> choose;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = smallStyle(ws.textMuted);
    final text = smallStyle(ws.text);
    final at = resetOf(window);
    final timeLeft = timeLeftPercent(window, now);
    final shown = shownUsage(remainingOf(window));
    final choices = (account.credits?.available ?? 0) == 0
        ? const <ResetChoice>[]
        : account.choices(now, compact: true);
    Widget row(String label, String value) => Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: WsMetrics.space3,
      children: [
        SizedBox(width: 72, child: Text(label, style: muted)),
        Expanded(child: Text(value, style: text)),
      ],
    );
    return Padding(
      padding: const EdgeInsets.all(WsMetrics.space3),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: WsMetrics.space2,
        children: [
          Text(account.title, style: compactStyle(ws.text, WsMetrics.fwMedium)),
          if (account.email case final email?)
            HiddenAddress(email, what: 'email', noun: 'email', style: muted),
          const Divider(height: 1),
          if (account.plan case final plan?) row('Plan', plan),
          if (account.hosts.isNotEmpty)
            row('Signed in', account.hosts.join(', '))
          else if (account.sourceLabel case final via?)
            row('Via', via),
          row(usageShownAsUsed ? 'Used' : 'Left', '$shown%'),
          if (at != null)
            row(
              'Resets',
              [formatClockMs(at), ?_until(at, now, 'in')].join(' · '),
            ),
          if (timeLeft != null)
            row('Even pace', '${shownUsage(timeLeft)}% $shownUsageWord by now'),
          if (restores > 0) row('Restores', '+$restores% of pool'),
          if (choices.isNotEmpty) const Divider(height: 1),
          for (final choice in choices)
            Row(
              spacing: WsMetrics.space2,
              children: [
                Expanded(child: Text(choice.summary, style: muted)),
                if (choice.available > 0)
                  ResetCreditButton(
                    choice: choice,
                    hold: hold,
                    onPressed: () => choose(choice),
                  ),
              ],
            ),
        ],
      ),
    );
  }
}
