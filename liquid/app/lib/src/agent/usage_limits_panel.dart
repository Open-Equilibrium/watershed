import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/details.dart';
import '../rust/api/thread.dart';
import '../rust/api/usage.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/section/section_links.dart';
import 'fill_bar.dart';
import 'usage_credits.dart';
import 'usage_limits.dart';
import 'usage_limits_view.dart';
import 'usage_providers.dart';
import 'usage_sources.dart';

const _maxBodyHeight = 384.0;
const _minHeight = 96.0;
const _labelWidth = 144.0;
const _resetWidth = 128.0;

enum UsageOpen { opened, unavailable, notOffered }

class UsageLimitsPanel extends ChangeNotifier {
  UsageLimitsPanel(this.state)
    : thread = state.thread,
      credits = CreditUses.of(state) {
    _taken = credits.read;
    credits.addListener(_takeRead);
  }

  final SessionState state;
  final ThreadSession thread;
  final CreditUses credits;

  ({HostBackend host, HostLimits limits})? _read;
  ({HostBackend host, Future<HostLimits?> limits})? _pending;
  ({String key, int now})? _opening;
  CreditRead? _taken;
  var _turn = 0;
  var _disposed = false;

  String? get _driver {
    final instance = thread.model.value?.instance;
    return thread.providers.value
        .where((provider) => provider.instance == instance)
        .firstOrNull
        ?.driver;
  }

  HostLimits? get _limits {
    final read = _read;
    return read != null && identical(read.host, thread.viewHost)
        ? read.limits
        : null;
  }

  bool _covers(HostLimits? limits) {
    final driver = _driver;
    return driver != null &&
        (limits?.limits.any((entry) => reportsLimits(entry, driver)) ?? false);
  }

  bool get offered => _covers(_limits);

  String get _key => [
    thread.model.value?.instance,
    thread.turns.value
        .where((turn) => turn.status != BridgeTurnStatus.queued)
        .lastOrNull
        ?.number,
    thread.request.value?.id,
  ].join(':');

  ({LimitsReport report, int now})? get shown {
    final opening = _opening;
    final limits = _limits;
    final driver = _driver;
    if (opening == null || limits == null || driver == null) return null;
    if (opening.key != _key) return null;
    final model = thread.model.value;
    final report = limitsReport(
      limits,
      driver,
      instance: model?.instance,
      model: model?.model,
    );
    return report.accounts.isEmpty && report.unread.isEmpty
        ? null
        : (report: report, now: opening.now);
  }

  void prefetch() {
    if (_limits == null) unawaited(_load());
  }

  Future<HostLimits?> _load() {
    final host = thread.viewHost;
    if (host == null) return Future.value();
    final pending = _pending;
    if (pending != null && identical(pending.host, host)) return pending.limits;
    final limits = _fetch(host);
    _pending = (host: host, limits: limits);
    return limits.whenComplete(() {
      if (identical(_pending?.limits, limits)) _pending = null;
    });
  }

  Future<HostLimits?> _fetch(HostBackend host) async {
    final address = thread.draft ? thread.startHostAddress : thread.address;
    final environment = state.environmentOf(address);
    final turn = ++_turn;
    final started = credits.mark();
    final List<BridgeProviderLimits> answered;
    try {
      answered = await host.usageLimits(fresh: false);
    } on Object {
      return null;
    }
    if (_disposed || turn != _turn) return _limits;
    final limits = (
      host: address,
      environment: environment,
      label: state.hostNameOf(address),
      limits: answered,
    );
    _read = (host: host, limits: limits);
    credits.readSucceeded(address, environment, started);
    notifyListeners();
    return limits;
  }

  Future<UsageOpen> open() async {
    final wasOffered = offered;
    final limits = _driver == null ? null : await _load();
    if (_disposed) return UsageOpen.notOffered;
    if (!_covers(limits)) {
      if (!wasOffered) return UsageOpen.notOffered;
      close();
      state.notify(
        NoticeLevel.info,
        'Usage limits are unavailable for this provider',
      );
      return UsageOpen.unavailable;
    }
    _opening = (key: _key, now: state.clock().millisecondsSinceEpoch);
    notifyListeners();
    return UsageOpen.opened;
  }

  void close() {
    if (_disposed || _opening == null) return;
    _opening = null;
    credits.forgetAnswered();
    notifyListeners();
  }

  void clearFor(ThreadSession owner) {
    if (identical(owner, thread)) close();
  }

  void follow() {
    if (_opening case final opening? when opening.key != _key) close();
  }

  void _takeRead() {
    final read = credits.read;
    final held = _read;
    if (read != null && !identical(read, _taken)) {
      _taken = read;
      if (read.limits case final answered?
          when held != null &&
              held.limits.host == read.redeem.host &&
              held.limits.environment == read.redeem.environment) {
        _turn++;
        _read = (
          host: held.host,
          limits: (
            host: held.limits.host,
            environment: held.limits.environment,
            label: held.limits.label,
            limits: answered,
          ),
        );
      }
    }
    notifyListeners();
  }

  @override
  void dispose() {
    close();
    _disposed = true;
    credits.removeListener(_takeRead);
    super.dispose();
  }
}

String _accountLabel(String driver, String? name, String instance) {
  final provider = driverName(driver);
  final given = name?.trim() ?? '';
  final own = given.isNotEmpty
      ? given
      : instance == driver
      ? ''
      : instance;
  return own.isEmpty || own.toLowerCase() == provider.toLowerCase()
      ? provider
      : '$provider · $own';
}

class _AccountName extends StatelessWidget {
  const _AccountName({required this.label, this.plan});

  final String label;
  final String? plan;

  @override
  Widget build(BuildContext context) {
    final style = smallStyle(context.ws.textMuted);
    final suffix = plan == null ? '' : ' · $plan';
    if (!label.contains('@')) {
      return Text(
        '$label$suffix',
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: style,
      );
    }
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        Flexible(
          child: HiddenAddress(
            label,
            what: 'label',
            noun: 'account',
            style: style,
          ),
        ),
        Text(suffix, style: style),
      ],
    );
  }
}

class UsageLimitsBanner extends StatelessWidget {
  const UsageLimitsBanner({super.key, required this.panel, required this.room});

  final UsageLimitsPanel panel;
  final double room;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: panel,
    builder: (context, _) {
      final shown = panel.shown;
      if (shown == null) return const SizedBox.shrink();
      final ws = context.ws;
      final (:accounts, :unread) = shown.report;
      final count = accounts.length + unread.length;
      final summary = count > 1
          ? _AccountName(label: plural(count, 'account'))
          : accounts.isNotEmpty
          ? _nameOf(accounts.single)
          : _unreadName(unread.single);
      return ConstrainedBox(
        constraints: BoxConstraints(maxHeight: math.max(_minHeight, room)),
        child: Container(
          margin: const EdgeInsets.only(bottom: WsMetrics.space2),
          padding: const EdgeInsets.all(WsMetrics.space3),
          decoration: roundedBox(ws.card, border: ws.border),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: WsMetrics.space2,
            children: [
              Row(
                spacing: WsMetrics.space2,
                children: [
                  Icon(LucideIcons.gauge, size: 16, color: ws.textFaint),
                  Text(
                    'Usage limits',
                    style: compactStyle(ws.text, FontWeight.w600),
                  ),
                  Expanded(
                    child: Align(
                      alignment: Alignment.centerLeft,
                      child: summary,
                    ),
                  ),
                  LiquidIconButton(
                    icon: LucideIcons.x,
                    tooltip: 'Dismiss usage limits',
                    onPressed: panel.close,
                  ),
                ],
              ),
              Flexible(
                child: ConstrainedBox(
                  constraints: BoxConstraints(
                    maxHeight: math.min(
                      _maxBodyHeight,
                      MediaQuery.sizeOf(context).height * 0.4,
                    ),
                  ),
                  child: SingleChildScrollView(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      spacing: WsMetrics.space3,
                      children: [
                        for (final account in accounts)
                          _account(
                            context,
                            account,
                            shown.now,
                            several: count > 1,
                          ),
                        for (final entry in unread)
                          _unread(context, entry, several: count > 1),
                      ],
                    ),
                  ),
                ),
              ),
            ],
          ),
        ),
      );
    },
  );

  Widget _nameOf(LimitAccount account) => _AccountName(
    label: switch (account.sourceLabel) {
      final source? => '$source · ${account.name ?? account.email}',
      null => _accountLabel(
        account.driver,
        account.name,
        account.redeem.source == null ? account.redeem.instance : '',
      ),
    },
    plan: account.plan,
  );

  Widget _unreadName(BridgeProviderLimits entry) => _AccountName(
    label: entry.source != null
        ? hubAccountLabel(entry)
        : _accountLabel(
            entry.account?.driver ?? entry.provider,
            entry.account?.name,
            entry.account?.instance ?? entry.provider,
          ),
    plan: entry.account?.plan,
  );

  Widget _manage(String url) => GhostButton(
    label: 'Manage usage',
    icon: LucideIcons.externalLink,
    focusable: true,
    onPressed: () => unawaited(Links.browse(url)),
  );

  Widget _unread(
    BuildContext context,
    BridgeProviderLimits entry, {
    required bool several,
  }) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    spacing: WsMetrics.space1,
    children: [
      if (several) _unreadName(entry),
      Text(entry.limits.notice!, style: smallStyle(context.ws.textMuted)),
      if (entry.account?.external_ case final external?) _manage(external.url),
    ],
  );

  Widget _account(
    BuildContext context,
    LimitAccount account,
    int now, {
    required bool several,
  }) {
    final ws = context.ws;
    final credits = account.credits;
    final status = panel.credits.status(account);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: WsMetrics.space1,
      children: [
        if (several) _nameOf(account),
        if (account.windows.isEmpty)
          Text('No limits reported.', style: smallStyle(ws.textMuted)),
        for (final window in account.windows)
          _window(context, account, window, now),
        if (account.usageUrl case final url?)
          Align(alignment: Alignment.centerLeft, child: _manage(url)),
        if (credits != null && (credits.available > 0 || status != null))
          for (final choice in account.choices(now))
            Wrap(
              spacing: WsMetrics.space3,
              runSpacing: WsMetrics.space1,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                Text(choice.summary, style: smallStyle(ws.textMuted)),
                if (choice.available > 0)
                  ResetCreditButton(
                    choice: choice,
                    hold: panel.credits.hold(account),
                    onPressed: () => unawaited(
                      useResetCreditConfirmed(
                        context,
                        panel.credits,
                        account,
                        resetWindowKey(account, now),
                        choice,
                      ),
                    ),
                  ),
              ],
            ),
        if (status != null) Text(status, style: smallStyle(ws.text)),
      ],
    );
  }

  Widget _window(
    BuildContext context,
    LimitAccount account,
    BridgeUsageWindow window,
    int now,
  ) {
    final ws = context.ws;
    final muted = smallStyle(ws.textMuted);
    final shown = shownUsage(remainingOf(window));
    final timeLeft = timeLeftPercent(window, now);
    final pace = paceOfWindow(window, now);
    final at = resetOf(window);
    final resets = resetsIn(at, now);
    final paced = timeLeft == null
        ? ''
        : ', ${shownUsage(timeLeft)}% $shownUsageWord at even pace';
    return Row(
      spacing: WsMetrics.space3,
      children: [
        SizedBox(
          width: _labelWidth,
          child: Row(
            spacing: WsMetrics.space2,
            children: [
              Expanded(
                child: Text(
                  window.label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: muted,
                ),
              ),
              Text(
                '$shown% $shownUsageWord',
                style: smallStyle(ws.text, WsMetrics.fwMedium),
              ),
            ],
          ),
        ),
        Expanded(
          child: Tooltip(
            message: [
              '$shown% $shownUsageWord$paced',
              if (at != null) 'Resets ${formatClockMs(at)} · $resets',
            ].join('\n'),
            child: Semantics(
              label: [
                '${window.label}: $shown% $shownUsageWord$paced',
                ?resets,
              ].join(', '),
              child: FillBar(
                fraction: shown / 100,
                tick: timeLeft == null ? null : shownUsage(timeLeft) / 100,
                track: ws.borderStrong,
                fill:
                    accountAccent(account.accentColor) ??
                    driverColor(context, account.driver),
                mark: ws.text,
              ),
            ),
          ),
        ),
        SizedBox(
          width: _resetWidth,
          child: Row(
            mainAxisAlignment: MainAxisAlignment.end,
            spacing: WsMetrics.space1,
            children: [
              if (pace != null)
                Tooltip(
                  message: paceTip(pace),
                  child: Icon(
                    paceIcon(pace),
                    size: WsMetrics.iconSm,
                    color: ws.textMuted,
                  ),
                ),
              Flexible(
                child: Text(
                  resets ?? '',
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: muted,
                ),
              ),
            ],
          ),
        ),
      ],
    );
  }
}
