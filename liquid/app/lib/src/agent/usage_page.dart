import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../listening.dart';
import '../menu.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'host_rows.dart';
import 'page_notice.dart';
import 'usage_access.dart';
import 'usage_credits.dart';
import 'usage_data.dart';
import 'usage_format.dart';
import 'usage_limits.dart';
import 'usage_limits_view.dart';
import 'usage_merge.dart';
import 'usage_model_dialog.dart';
import 'usage_overview.dart';
import 'usage_preferences.dart';
import 'usage_price_dialog.dart';
import 'usage_providers.dart';

const _windowLabels = {
  1: 'Past 24h',
  7: '7 days',
  30: '30 days',
  90: '90 days',
};

const _windowKeys = {
  1: LogicalKeyboardKey.digit1,
  7: LogicalKeyboardKey.digit2,
  30: LogicalKeyboardKey.digit3,
  90: LogicalKeyboardKey.digit4,
};

const _metricKeys = {
  UsageMetric.cost: LogicalKeyboardKey.keyC,
  UsageMetric.tokens: LogicalKeyboardKey.keyT,
  UsageMetric.limits: LogicalKeyboardKey.keyL,
};

class UsagePage extends StatefulWidget {
  const UsagePage({super.key, required this.state, required this.onClose});

  final SessionState state;
  final VoidCallback onClose;

  @override
  State<UsagePage> createState() => _UsagePageState();
}

class _UsagePageState extends State<UsagePage> with Listening {
  final _focus = FocusNode(debugLabel: 'usage page');
  late final _data = UsageData(widget.state);
  late final _credits = CreditUses.of(widget.state);
  late final StreamSubscription<UsageAccessChange> _access;
  CreditRead? _taken;
  Set<String?>? _selected;
  int? _shownDays;
  var _reachable = <HostBackend>{};

  UsagePagePreferences get _preferences => usagePreferences.value;

  bool get _onLimits => _preferences.metric == UsageMetric.limits;

  List<String?> get _hosts => [
    for (final host in _data.hosts)
      if (_selected?.contains(host) ?? true) host,
  ];

  Set<HostBackend> get _connected => {
    for (final host in _data.hosts) ?widget.state.hostOf(host),
  };

  void _hostsChanged() {
    final connected = _connected;
    final joined = connected.difference(_reachable).isNotEmpty;
    _reachable = connected;
    if (joined) _load();
  }

  @override
  void initState() {
    super.initState();
    _reachable = _connected;
    listen(widget.state.hostProblems, _hostsChanged);
    _taken = _credits.read;
    listen(_credits, _takeRead);
    _access = widget.state.usageAccessChanges.listen(
      (change) => _accessAnswered([change]),
    );
    _load();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _focus.requestFocus();
    });
  }

  @override
  void dispose() {
    unawaited(_access.cancel());
    _credits.forgetAnswered();
    _focus.dispose();
    _data.dispose();
    super.dispose();
  }

  void _takeRead() {
    if (_credits.read case final read? when !identical(read, _taken)) {
      _taken = read;
      _data.take(read);
    }
  }

  void _load({bool refresh = false, bool missing = false}) {
    if (_onLimits) {
      unawaited(_data.loadLimits(_hosts, fresh: refresh));
      if (refresh) return;
    }
    unawaited(
      _data.load(_preferences.days, refresh: refresh, missing: missing),
    );
  }

  void _accessAnswered(Iterable<UsageAccessChange> saved) {
    if (!mounted) return;
    _data.accessAnswered(saved);
    unawaited(_data.load(_preferences.days));
    unawaited(_data.loadLimits(_hosts, fresh: true));
  }

  void _change({UsageMetric? metric, int? days, Set<String>? hidden}) {
    final before = (_onLimits, _preferences.days);
    setState(() {
      unawaited(
        usagePreferences.change(metric: metric, days: days, hidden: hidden),
      );
    });
    if (before != (_onLimits, _preferences.days)) {
      _load(missing: before.$2 == _preferences.days);
    }
  }

  void _select(Set<String?>? hosts) {
    setState(() => _selected = hosts);
    if (_onLimits) _load(missing: true);
  }

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent) return KeyEventResult.ignored;
    for (final MapEntry(:key, :value) in _metricKeys.entries) {
      if (event.logicalKey == value) {
        _change(metric: key);
        return KeyEventResult.handled;
      }
    }
    final keyboard = HardwareKeyboard.instance;
    if (!_onLimits && keyboard.isMetaPressed && keyboard.isShiftPressed) {
      for (final MapEntry(:key, :value) in _windowKeys.entries) {
        if (event.logicalKey == value) {
          _change(days: key);
          return KeyEventResult.handled;
        }
      }
    }
    return KeyEventResult.ignored;
  }

  @override
  Widget build(BuildContext context) => Focus(
    focusNode: _focus,
    onKeyEvent: _key,
    child: ColoredBox(
      color: context.ws.card,
      child: ListenableBuilder(
        listenable: Listenable.merge([
          _data,
          _credits,
          widget.state.hostProblems,
        ]),
        builder: _page,
      ),
    ),
  );

  Widget _page(BuildContext context, Widget? _) {
    final ws = context.ws;
    final hosts = _hosts;
    final days = _preferences.days;
    if (_data.answered(hosts, days)) _shownDays = days;
    final shownDays = _data.answered(hosts, days) ? days : _shownDays ?? days;
    final merged = mergeUsage(
      _data.summaries(hosts, shownDays),
      hidden: _preferences.hidden,
    );
    final period = _data.period(shownDays);
    final busy = _onLimits
        ? _data.loadingLimits
        : hosts.any((host) => _data.loading(host, days));
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Container(
          height: 38,
          padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space4),
          decoration: ruledBox(ws),
          child: Row(
            spacing: WsMetrics.space2,
            children: [
              Text(
                'Usage',
                style: TextStyle(
                  fontWeight: WsMetrics.fwMedium,
                  color: ws.text,
                ),
              ),
              Text('/', style: smallStyle(ws.textFaint)),
              Flexible(child: _hostFilter(context, merged, shownDays)),
              Text('/', style: smallStyle(ws.textFaint)),
              Flexible(child: _providerFilter(context)),
              Expanded(
                child: _onLimits || period == null
                    ? const SizedBox.shrink()
                    : Text(
                        period.sinceTime != null && period.untilTime != null
                            ? '${formatUsageMoment(period.sinceTime!)} to '
                                  '${formatUsageMoment(period.untilTime!)}'
                            : '${formatDayShort(period.sinceDay)} to '
                                  '${formatDayShort(period.untilDay)}',
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: smallStyle(ws.textMuted),
                      ),
              ),
              LiquidIconButton(
                icon: LucideIcons.refreshCw,
                tooltip: _onLimits ? 'Refresh limits' : 'Refresh usage',
                onPressed: busy ? null : () => _load(refresh: true),
                disabledReason: busy ? 'Reading…' : null,
              ),
              LiquidIconButton(
                icon: LucideIcons.x,
                tooltip: 'Close',
                onPressed: widget.onClose,
              ),
            ],
          ),
        ),
        Padding(
          padding: const EdgeInsets.all(WsMetrics.space4),
          child: Wrap(
            spacing: WsMetrics.space2,
            runSpacing: WsMetrics.space2,
            children: [
              Segments<UsageMetric>(
                options: const [
                  (UsageMetric.cost, 'Cost'),
                  (UsageMetric.tokens, 'Tokens'),
                  (UsageMetric.limits, 'Limits'),
                ],
                selected: _preferences.metric,
                onSelect: (metric) => _change(metric: metric),
              ),
              if (!_onLimits)
                Segments<int>(
                  options: [
                    for (final MapEntry(:key, :value) in _windowLabels.entries)
                      (key, value),
                  ],
                  selected: days,
                  onSelect: (days) => _change(days: days),
                ),
            ],
          ),
        ),
        Expanded(child: _body(context, hosts, merged, shownDays)),
      ],
    );
  }

  Widget _body(
    BuildContext context,
    List<String?> hosts,
    MergedUsage merged,
    int days,
  ) {
    final kind = _onLimits ? 'limits' : 'usage';
    if (hosts.isEmpty) {
      return PageNotice(
        _data.hosts.isEmpty
            ? 'Connect an agent host to see $kind.'
            : 'Select an agent host to see $kind.',
      );
    }
    final prompts = _data.accessPrompts(hosts);
    if (prompts.isNotEmpty) {
      return UsageAccessQuestion(
        state: widget.state,
        prompts: prompts,
        onSaved: (saved) => _accessAnswered(saved.map(usageAccessChange)),
      );
    }
    String named(String? host, String error) =>
        hosts.length > 1 ? '${_data.label(host)}: $error' : error;
    if (_onLimits) {
      final limits = _data.limits(hosts);
      final failures = [
        for (final host in hosts)
          if (_data.limitError(host) case final error?)
            named(host, 'Could not read limits. $error'),
        ..._data.accessProblems(hosts),
      ];
      if (limits.isEmpty) {
        return _data.limitsAnswered(hosts)
            ? PageNotice(failures.join('\n'), align: TextAlign.center)
            : const PageNotice('Loading…');
      }
      return UsageLimitsView(
        hosts: _visible(limits),
        failures: failures,
        now: _data.limitsReadAt == 0
            ? DateTime.now().millisecondsSinceEpoch
            : _data.limitsReadAt,
        credits: _credits,
      );
    }
    final period = _data.period(days);
    if (period == null || !_data.answered(hosts, days)) {
      return const PageNotice('Loading…');
    }
    if (_data.summaries(hosts, days).isEmpty) {
      return PageNotice(
        [
          for (final host in hosts)
            named(host, 'Could not read usage. ${_data.error(host, days)}'),
        ].join('\n'),
        align: TextAlign.center,
      );
    }
    final summaries = _data.summaries(hosts, days);
    final hidden = _preferences.hidden;
    return UsageOverview(
      merged: merged,
      period: period,
      metric: _preferences.metric,
      dimmed:
          days != _preferences.days ||
          hosts.any((host) => _data.loading(host, days)),
      sourceMessages: [
        ..._data.accessProblems(hosts),
        ...usageSourceMessages([
          for (final host in summaries)
            for (final source in host.summary.sources)
              if (!hidden.contains(source.provider)) source,
        ]),
      ],
      pricing: summaries
          .map((host) => host.summary)
          .where((summary) => summary.pricingSource != null)
          .firstOrNull,
      chatgptSharing:
          !hidden.contains('codex') &&
          summaries.any((host) => host.summary.chatgptSharing),
      onModel: (model) => unawaited(_openModel(model, days)),
    );
  }

  List<HostLimits> _visible(List<HostLimits> hosts) => [
    for (final host in hosts)
      (
        host: host.host,
        environment: host.environment,
        label: host.label,
        limits: [
          for (final entry in host.limits)
            if (!_preferences.hidden.contains(
              providerOfDriver(entry.account?.driver ?? ''),
            ))
              entry,
        ],
      ),
  ];

  Future<void> _openModel(ModelUsage model, int days) async {
    final period = _data.period(days);
    if (period == null) return;
    final price = await showUsageModel(
      context,
      model: model,
      metric: _preferences.metric,
      period: period,
      usage: mergeUsage(
        _data.summaries(_hosts, days),
        keep: (bucket) =>
            bucket.provider == model.provider && bucket.model == model.model,
      ),
      share: model.costUnknown
          ? null
          : mergeUsage(
              _data.summaries(_hosts, days),
              hidden: _preferences.hidden,
            ).costShare(model),
    );
    if (price && mounted) await _openPrices(model.model);
  }

  Future<void> _openPrices([String? model]) async {
    final changed = await showUsagePrices(
      context,
      data: _data,
      selected: _selected,
      days: _preferences.days,
      model: model,
    );
    if (changed && mounted) {
      unawaited(_data.load(_preferences.days, refresh: true));
    }
  }

  Widget _trigger(String label, VoidCallback? open) => GhostButton(
    label: label,
    icon: LucideIcons.chevronDown,
    onPressed: open ?? () {},
    focusable: true,
  );

  final _hostOrder = HostOrder();

  Widget _hostFilter(BuildContext context, MergedUsage merged, int days) {
    final ws = context.ws;
    final hosts = _data.hosts;
    final selected = _hosts;
    final label = _selected == null
        ? 'All agent hosts'
        : selected.length == 1
        ? _data.label(selected.single)
        : '${selected.length} agent hosts';
    final failed =
        !_onLimits && selected.any((host) => _data.error(host, days) != null);
    return Row(
      mainAxisSize: MainAxisSize.min,
      spacing: WsMetrics.space1,
      children: [
        Flexible(
          child: MenuButton<void>(
            listenable: Listenable.merge([_data, _data.state.hostPins]),
            onOpen: () => _hostOrder.hold(_data.state),
            onClose: _hostOrder.release,
            width: 280,
            trigger: (open) => _trigger(label, open),
            entries: (_) => _hostEntries(hosts, merged, days),
          ),
        ),
        if (failed)
          Tooltip(
            message: 'Some agent hosts could not report usage',
            child: Icon(
              LucideIcons.triangleAlert,
              size: WsMetrics.iconSm,
              color: ws.warning,
            ),
          ),
      ],
    );
  }

  List<MenuEntry> _hostEntries(
    List<String?> hosts,
    MergedUsage merged,
    int days,
  ) {
    final selected = _hosts.toSet();
    String status(String? host) => switch (_data.scan(host, days)) {
      UsageScan.unavailable => 'Unavailable',
      UsageScan.scanning => 'Scanning…',
      UsageScan.refreshing => 'Refreshing…',
      UsageScan.updating => _updating(host, days),
      UsageScan.ready => 'Ready',
    };
    final problems = [
      if (!_onLimits)
        for (final host in selected)
          if (_data.error(host, days) case final error?)
            '${_data.label(host)}: $error',
      if (!_onLimits && merged.duplicateSources.isNotEmpty)
        'Counted once across agent hosts sharing a transcript directory: '
            '${merged.duplicateSources.join(', ')}',
    ];
    return [
      MenuRow(
        label: 'All agent hosts',
        checked: _selected == null,
        onTap: () => _select(_selected == null ? {} : null),
      ),
      ...hostRows(
        _data.state,
        _hostOrder,
        (host, pin) => MenuRow(
          label: _data.label(host),
          detail: _onLimits ? null : status(host),
          checked: selected.contains(host),
          pin: pin,
          onTap: () {
            final next = {...selected};
            if (!next.remove(host)) next.add(host);
            _select(next.length == hosts.length ? null : next);
          },
        ),
      ),
      if (!_onLimits &&
          selected.any((host) => _data.scan(host, days) == UsageScan.scanning))
        const MenuHeading(
          'Totals are partial while selected agent hosts scan.',
        ),
      for (final problem in problems) MenuRow(label: problem, wrap: true),
      const MenuDivider(),
      MenuRow(label: 'Model prices', onTap: () => unawaited(_openPrices())),
    ];
  }

  String _updating(String? host, int days) {
    final providers = {
      for (final source in _data.summary(host, days)?.sources ?? const [])
        if (source.refreshing) source.provider,
    };
    return providers.length == 1
        ? 'Updating ${providerName(providers.single)}…'
        : 'Updating ${providers.length} providers…';
  }

  Widget _providerFilter(BuildContext context) {
    final hidden = _preferences.hidden;
    final shown = [
      for (final provider in usageProviders.keys)
        if (!hidden.contains(provider)) provider,
    ];
    final label = hidden.isEmpty
        ? 'All providers'
        : shown.isEmpty
        ? 'No providers'
        : shown.length == 1
        ? providerName(shown.single)
        : '${shown.length} providers';
    return MenuButton<void>(
      listenable: _data,
      trigger: (open) => _trigger(label, open),
      entries: (_) {
        final hidden = _preferences.hidden;
        return [
          MenuRow(
            label: 'All providers',
            checked: hidden.isEmpty,
            onTap: () =>
                _change(hidden: hidden.isEmpty ? {...usageProviders.keys} : {}),
          ),
          for (final provider in usageProviders.keys)
            MenuRow(
              label: providerName(provider),
              checked: !hidden.contains(provider),
              onTap: () {
                final next = {...hidden};
                if (!next.remove(provider)) next.add(provider);
                _change(hidden: next);
              },
            ),
        ];
      },
    );
  }
}
