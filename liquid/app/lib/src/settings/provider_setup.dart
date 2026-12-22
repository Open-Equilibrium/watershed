import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../agent/session_menus.dart' show systemOpen;
import '../controls.dart';
import '../copied.dart';
import '../menu.dart';
import '../rust/api/provider_setup.dart';
import '../rust/api/session.dart';
import '../session/backend.dart';
import '../sign_in_page.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'setting_menu.dart';

const _unsafeLink =
    'This sign-in link is not a web address, so it was not opened.';
const _notOpened =
    'Could not open the sign-in page. Copy the link and open it in your '
    'browser.';

class ProviderSetupLines extends StatefulWidget {
  const ProviderSetupLines({
    super.key,
    required this.host,
    required this.status,
    required this.offer,
    required this.place,
    required this.onChanged,
  });

  final HostBackend host;
  final BridgeProviderStatus status;
  final BridgeSetupOffer offer;
  final String place;
  final Future<void> Function() onChanged;

  @override
  State<ProviderSetupLines> createState() => _ProviderSetupLinesState();
}

class _ProviderSetupLinesState extends State<ProviderSetupLines> {
  StreamSubscription<BridgeProviderSetup>? _following;
  BridgeProviderSetup? _setup;
  String? _lost;
  String? _problem;
  String? _method;
  final _pasted = TextEditingController();
  var _asking = false;
  var _finishing = false;

  String get _instance => widget.status.instance;
  String get _name => widget.status.name;
  BridgeSetupOffer get _offer => widget.offer;
  bool get _offered => _offer.canInstall || _offer.canSignIn;

  @override
  void initState() {
    super.initState();
    _follow();
  }

  @override
  void didUpdateWidget(ProviderSetupLines oldWidget) {
    super.didUpdateWidget(oldWidget);
    final offered = oldWidget.offer.canInstall || oldWidget.offer.canSignIn;
    if (!identical(oldWidget.host, widget.host) || offered != _offered) {
      _follow();
    }
  }

  @override
  void dispose() {
    unawaited(_following?.cancel());
    _pasted
      ..clear()
      ..dispose();
    super.dispose();
  }

  void _follow() {
    unawaited(_following?.cancel());
    _following = null;
    _setup = null;
    _lost = null;
    _pasted.clear();
    if (!_offered) return;
    _following = widget.host
        .providerSetup(_instance)
        .listen(
          _shown,
          onError: (Object error) => setState(() => _lost = '$error'),
          onDone: () => setState(() => _lost ??= 'the connection ended'),
          cancelOnError: true,
        );
  }

  void _shown(BridgeProviderSetup setup) {
    final before = _setup;
    final installed =
        setup.install?.phase == BridgeInstallPhase.succeeded &&
        before?.install?.phase != BridgeInstallPhase.succeeded &&
        !_offer.installed;
    final signedIn =
        setup.signIn?.phase == BridgeSignInPhase.succeeded &&
        before?.signIn?.phase != BridgeSignInPhase.succeeded &&
        (before != null || !_offer.signedIn);
    if (_pasteOf(setup) != _pasteOf(before)) _pasted.clear();
    setState(() {
      _setup = setup;
      _lost = null;
      if (before != null && setup != before) _problem = null;
    });
    if (installed || signedIn) unawaited(_finished());
  }

  Future<void> _finished() async {
    _finishing = true;
    try {
      await widget.host.refreshProvider(_instance);
    } on Object catch (error) {
      if (mounted) {
        setState(() => _problem = 'Could not refresh $_name: $error');
      }
    }
    if (mounted) await widget.onChanged();
    if (mounted) setState(() => _finishing = false);
  }

  Future<bool> _ask(String what, Future<void> Function() call) async {
    if (_asking) return false;
    setState(() {
      _asking = true;
      _problem = null;
    });
    String? problem;
    try {
      await call();
    } on Object catch (error) {
      problem = 'Could not $what: $error';
    }
    if (!mounted) return false;
    setState(() {
      _asking = false;
      _problem = problem;
    });
    return problem == null;
  }

  Future<void> _signOut() async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => DangerDialog(
        title: 'Sign out of $_name on ${widget.place}?',
        action: 'Sign out',
        children: [
          for (final text in [
            'This stops running threads that share this sign-in. Thread '
                'history is kept.',
            'Anything else on ${widget.place} that uses this sign-in, such as '
                'the provider’s own command, is signed out too.',
          ])
            Text(text, style: DangerDialog.text(context)),
        ],
      ),
    );
    if (confirmed != true || !mounted) return;
    final done = await _ask(
      'sign out of $_name',
      () => widget.host.signOut(_instance),
    );
    if (done) await _finished();
  }

  Future<bool> _accept(BridgeSignInStep step) async {
    final flow = _setup?.signIn?.flow;
    final id = step.id;
    if (!step.consent || flow == null || id == null) return true;
    return _ask(
      'continue the sign-in',
      () => widget.host.acceptSignIn(_instance, flow, id),
    );
  }

  Future<void> _open(String url, [BridgeSignInStep? step]) async {
    if (Uri.tryParse(url)?.isScheme('https') != true) {
      setState(() => _problem = _unsafeLink);
      return;
    }
    if (step != null && !await _accept(step)) return;
    var opened = false;
    try {
      opened = (await systemOpen(url)).exitCode == 0;
    } on ProcessException catch (_) {}
    if (!mounted) return;
    setState(
      () => _problem = opened
          ? null
          : step == null
          ? 'Could not open $url.'
          : _notOpened,
    );
  }

  Future<void> _finish(String flow) async {
    final pasted = _pasted.text.trim();
    if (_asking || pasted.isEmpty) return;
    _pasted.clear();
    await _ask(
      'finish the sign-in',
      () => widget.host.finishSignIn(_instance, flow, pasted),
    );
  }

  Future<void> _copyLink(String url, BridgeSignInStep step) async {
    await Clipboard.setData(ClipboardData(text: url));
    await _accept(step);
  }

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    spacing: WsMetrics.space2,
    children: [
      if (_lost case final lost?)
        WarningNotice(
          'Could not follow the setup of $_name: $lost',
          danger: true,
          actions: [
            SecondaryButton(
              label: 'Retry',
              focusable: true,
              onPressed: () => setState(_follow),
            ),
          ],
        )
      else if (!_offer.installed)
        ..._installation(_setup?.install)
      else
        ..._account(_setup?.signIn),
      if (_problem case final problem?) WarningNotice(problem, danger: true),
    ],
  );

  List<Widget> _installation(BridgeProviderInstall? install) {
    final phase = switch (install?.phase) {
      null => BridgeInstallPhase.idle,
      BridgeInstallPhase.succeeded when !_finishing => BridgeInstallPhase.idle,
      final phase => phase,
    };
    final running = switch (phase) {
      BridgeInstallPhase.downloading ||
      BridgeInstallPhase.extracting ||
      BridgeInstallPhase.verifying => true,
      _ => false,
    };
    final offered = _offer.canInstall;
    final operation = install?.operation;
    return [
      _SetupLine(
        title: 'Installation',
        text: offered || running
            ? switch (phase) {
                BridgeInstallPhase.downloading => _downloading(install!),
                BridgeInstallPhase.extracting => 'Extracting $_name.',
                BridgeInstallPhase.verifying => 'Checking $_name.',
                BridgeInstallPhase.succeeded => 'Installed.',
                _ => 'Not installed.',
              }
            : 'Automatic installation unavailable. Install $_name on '
                  '${widget.place} or use another agent host.',
        actions: [
          if (running && operation != null)
            SecondaryButton(
              focusable: true,
              label: 'Cancel installation',
              semanticsLabel: 'Cancel installation of $_name',
              onPressed: _asking
                  ? null
                  : () => unawaited(
                      _ask(
                        'cancel the installation',
                        () => widget.host.cancelInstall(_instance, operation),
                      ),
                    ),
              disabledReason: _waiting,
            ),
          if (offered && !running && phase != BridgeInstallPhase.succeeded)
            SecondaryButton(
              focusable: true,
              label: switch (phase) {
                BridgeInstallPhase.failed ||
                BridgeInstallPhase.cancelled => 'Retry installation',
                _ => 'Install $_name',
              },
              semanticsLabel: 'Install $_name on ${widget.place}',
              onPressed: _asking || install == null
                  ? null
                  : () => unawaited(
                      _ask(
                        'install $_name',
                        () => widget.host.installProvider(_instance),
                      ),
                    ),
              disabledReason: _waiting,
            ),
          if (!offered) ..._docs(),
        ],
      ),
      if (offered && phase != BridgeInstallPhase.succeeded)
        _OnHost(
          lead: _offer.installCommand == null
              ? 'T3 Code downloads $_name to ${widget.place}.'
              : 'Runs on ${widget.place}:',
          command: _offer.installCommand,
          onError: _copyFailed,
        ),
      if (install?.message case final message?
          when phase == BridgeInstallPhase.failed)
        WarningNotice(message, danger: true),
    ];
  }

  List<Widget> _account(BridgeProviderSignIn? signIn) {
    final phase = signIn?.phase ?? BridgeSignInPhase.idle;
    final active = switch (phase) {
      BridgeSignInPhase.starting ||
      BridgeSignInPhase.waiting ||
      BridgeSignInPhase.verifying => true,
      _ => false,
    };
    final flow = signIn?.flow;
    final step = active ? signIn?.step : null;
    final signedIn =
        _offer.signedIn ||
        (phase == BridgeSignInPhase.succeeded &&
            _offer.missing != BridgeSetupNeed.signIn);
    final outside = !active && !signedIn && !_offer.canSignIn;
    final methods = signIn?.methods ?? const <BridgeSignInMethod>[];
    final method = methods.where((known) => known.id == _method).firstOrNull;
    return [
      _SetupLine(
        title: 'Account',
        text: switch (phase) {
          BridgeSignInPhase.starting => signIn?.message ?? 'Starting sign-in…',
          BridgeSignInPhase.verifying => 'Checking your account…',
          BridgeSignInPhase.waiting when flow == null =>
            signIn?.message ?? 'Sign-in is in progress in another client.',
          BridgeSignInPhase.waiting => switch (step?.kind) {
            BridgeSignInStepKind.typed || BridgeSignInStepKind.unsafeLink =>
              'This sign-in cannot finish in Liquid.',
            _ => 'Finish signing in in your browser.',
          },
          _ when signedIn => 'Signed in.',
          _ when outside =>
            'No in-app sign-in advertised. Follow the provider’s docs to '
                'finish setup.',
          _ => 'Sign in on ${widget.place}.',
        },
        actions: [
          if (!active && _offer.canSignIn && methods.length > 1)
            SettingMenu(
              title: 'Sign-in method',
              shown: method?.name ?? 'Provider default',
              disabledReason: _asking ? _waiting : null,
              entries: (choose) => [
                MenuRow(
                  label: 'Provider default',
                  checked: method == null,
                  onTap: () => choose(() => setState(() => _method = null)),
                ),
                for (final known in methods)
                  MenuRow(
                    label: known.name,
                    description: known.description,
                    checked: known.id == method?.id,
                    onTap: () =>
                        choose(() => setState(() => _method = known.id)),
                  ),
              ],
            ),
          if (active && flow != null)
            SecondaryButton(
              focusable: true,
              label: 'Cancel',
              semanticsLabel: 'Cancel sign-in',
              onPressed: _asking
                  ? null
                  : () => unawaited(
                      _ask(
                        'cancel the sign-in',
                        () => widget.host.cancelSignIn(_instance, flow),
                      ),
                    ),
              disabledReason: _waiting,
            ),
          if (!active && _offer.canSignIn)
            SecondaryButton(
              focusable: true,
              label: signedIn
                  ? 'Change account'
                  : phase == BridgeSignInPhase.failed ||
                        phase == BridgeSignInPhase.cancelled
                  ? 'Retry sign-in'
                  : 'Sign in',
              semanticsLabel: signedIn
                  ? 'Change the $_name account on ${widget.place}'
                  : 'Sign in to $_name on ${widget.place}',
              onPressed: _asking || signIn == null || !widget.status.enabled
                  ? null
                  : () => unawaited(
                      _ask(
                        'sign in to $_name',
                        () => widget.host.startSignIn(_instance, method?.id),
                      ),
                    ),
              disabledReason: widget.status.enabled
                  ? _waiting
                  : 'Switch $_name on first',
            ),
          if (!active && signedIn && _offer.canSignOut)
            SecondaryButton(
              focusable: true,
              label: 'Sign out',
              semanticsLabel: 'Sign out of $_name on ${widget.place}',
              onPressed: _asking || signIn == null || !widget.status.enabled
                  ? null
                  : () => unawaited(_signOut()),
              disabledReason: widget.status.enabled
                  ? _waiting
                  : 'Switch $_name on first',
            ),
          if (outside) ..._docs(),
        ],
      ),
      if (step != null) ..._step(step, flow),
      if (signIn?.message case final message?
          when phase == BridgeSignInPhase.failed)
        WarningNotice(message, danger: true),
    ];
  }

  List<Widget> _step(BridgeSignInStep step, String? flow) {
    if (step.kind == BridgeSignInStepKind.unsafeLink) {
      return const [WarningNotice(_unsafeLink, danger: true)];
    }
    if (step.kind == BridgeSignInStepKind.typed) {
      return [
        _OnHost(
          lead:
              'This sign-in asks for a password or key, which Liquid has no '
              'field for. Sign in on ${widget.place} instead'
              '${_offer.signInCommand == null ? '.' : ' with:'}',
          command: _offer.signInCommand,
          onError: _copyFailed,
        ),
      ];
    }
    final url = step.url;
    return [
      if (step.code case final code?)
        _OnHost(
          lead: 'Enter this code in your browser:',
          command: code,
          copyLabel: 'Copy code',
          onError: _copyFailed,
        ),
      if (url != null)
        SignInPage(
          url: url,
          open: 'Open browser',
          onOpen: _asking ? null : () => unawaited(_open(url, step)),
          copy: () => _copyLink(url, step),
          onError: _copyFailed,
          disabledReason: _waiting,
        ),
      if ((step.paste, flow) case (final paste?, final flow?))
        _pasteBack(paste, flow),
    ];
  }

  Widget _pasteBack(BridgePastedBack paste, String flow) => Row(
    crossAxisAlignment: CrossAxisAlignment.start,
    spacing: WsMetrics.space3,
    children: [
      Expanded(
        child: PastedBackField(
          label: switch (paste) {
            BridgePastedBack.code => 'Paste the code',
            BridgePastedBack.address =>
              'If the final localhost page does not load, paste its full '
                  'URL here.',
          },
          controller: _pasted,
          code: paste == BridgePastedBack.code,
          onSubmitted: () => unawaited(_finish(flow)),
        ),
      ),
      ValueListenableBuilder(
        valueListenable: _pasted,
        builder: (context, pasted, _) => SecondaryButton(
          focusable: true,
          label: 'Continue',
          semanticsLabel: 'Continue the sign-in',
          onPressed: _asking || pasted.text.trim().isEmpty
              ? null
              : () => unawaited(_finish(flow)),
          disabledReason: _asking ? _waiting : 'Paste it first',
        ),
      ),
    ],
  );

  List<Widget> _docs() => [
    if (_offer.docs case final docs?)
      SecondaryButton(
        focusable: true,
        label: 'Open docs',
        semanticsLabel: 'Open the $_name docs',
        onPressed: () => unawaited(_open(docs)),
      ),
  ];

  void _copyFailed(String problem) => setState(() => _problem = problem);
}

const _waiting = 'Wait until the agent host answers';

(String?, String?, BridgePastedBack?) _pasteOf(BridgeProviderSetup? setup) {
  final signIn = setup?.signIn;
  return (signIn?.flow, signIn?.step?.id, signIn?.step?.paste);
}

String _downloading(BridgeProviderInstall install) {
  String megabytes(int bytes) => '${(bytes / 1000000).toStringAsFixed(1)} MB';
  final done = megabytes(install.downloadedBytes);
  return switch (install.totalBytes) {
    final total? => 'Downloading $done of ${megabytes(total)}.',
    null => 'Downloading $done.',
  };
}

class _SetupLine extends StatelessWidget {
  const _SetupLine({
    required this.title,
    required this.text,
    required this.actions,
  });

  final String title;
  final String text;
  final List<Widget> actions;

  @override
  Widget build(BuildContext context) => Row(
    spacing: WsMetrics.space3,
    children: [
      Expanded(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(title),
            Semantics(
              liveRegion: true,
              child: Text(text, style: smallStyle(context.ws.textMuted)),
            ),
          ],
        ),
      ),
      ...actions,
    ],
  );
}

class _OnHost extends StatelessWidget {
  const _OnHost({
    required this.lead,
    required this.command,
    required this.onError,
    this.copyLabel = 'Copy command',
  });

  final String lead;
  final String? command;
  final String copyLabel;
  final ValueChanged<String> onError;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      Text(lead, style: smallStyle(context.ws.textMuted)),
      if (command case final command?)
        Row(
          spacing: WsMetrics.space2,
          children: [
            Flexible(child: SelectableText(command, style: monoStyle(context))),
            CopyButton(
              label: copyLabel,
              copy: () => Clipboard.setData(ClipboardData(text: command)),
              onError: onError,
            ),
          ],
        ),
    ],
  );
}
