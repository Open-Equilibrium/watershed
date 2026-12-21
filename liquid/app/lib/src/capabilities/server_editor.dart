import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:intl/intl.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/capabilities_area.dart';
import '../rust/api/thread_tools.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/agent_review.dart' show ReviewFrame;
import 'area_state.dart';
import 'check.dart';
import 'dialog_form.dart';
import 'server_config.dart';
import 'sync_report.dart';
import 'value_chips.dart';
import 'versions.dart';

const _fieldWidth = 500.0;
const _gutter = 24.0;
const _foot =
    'Values stay on each agent host; Liquid shows only where one is set.';

String releasedOn(int ms, DateTime now) {
  final day = DateTime.fromMillisecondsSinceEpoch(ms);
  return (day.year == now.year ? DateFormat.MMMd() : DateFormat.yMMMd()).format(
    day,
  );
}

class ServerEditor extends StatefulWidget {
  const ServerEditor({
    super.key,
    required this.caps,
    required this.server,
    required this.versions,
    required this.checks,
    required this.unkept,
    required this.values,
    required this.json,
  });

  final CapabilitiesState caps;
  final BridgeCapabilityEntry server;
  final ServerVersions versions;
  final CodeChecks checks;
  final ValueListenable<List<BridgeCodeReview>> unkept;
  final ValueListenable<List<HostValueKeys>> values;
  final Widget json;

  @override
  State<ServerEditor> createState() => _ServerEditorState();
}

class _ServerEditorState extends State<ServerEditor> {
  final _target = TextEditingController();
  late final _focus = FocusNode(debugLabel: 'MCP server target')
    ..addListener(_left);
  final _keep = FocusNode(debugLabel: 'Keep the update');
  String? _text;
  String _shown = '';
  bool? _url;
  bool _finding = false;

  CapabilitiesState get _caps => widget.caps;

  String get _id => widget.server.id;

  ServerConfig? get _config => switch (_text) {
    final text? => ServerConfig.read(text),
    null => null,
  };

  @override
  void initState() {
    super.initState();
    unawaited(_read());
  }

  @override
  void didUpdateWidget(ServerEditor old) {
    super.didUpdateWidget(old);
    if (old.server != widget.server) unawaited(_read());
  }

  @override
  void dispose() {
    _commit();
    _focus.dispose();
    _target.dispose();
    _keep.dispose();
    super.dispose();
  }

  Future<void> _read() async {
    final String text;
    try {
      text = await _caps.api.capabilitiesCodeText(code: _id);
    } on Object catch (error) {
      if (mounted) {
        _caps.workspace.report('Liquid could not read this MCP server: $error');
      }
      return;
    }
    if (!mounted || text == _text) return;
    setState(() {
      _text = text;
      _url = null;
      if (_target.text == _shown) _show(_config?.line ?? '');
    });
  }

  void _show(String line) {
    _shown = line;
    _target.text = line;
  }

  void _left() {
    if (!_focus.hasFocus) _commit();
  }

  void _commit() {
    final (text, typed) = (_text, _target.text.trim());
    final config = _config;
    if (text == null || config == null || typed == _shown) return;
    final url = _url ?? config.url;
    if (typed.isEmpty && url != config.url) return;
    _shown = typed;
    final next = url ? withUrl(text, typed) : withCommand(text, typed);
    final first = !config.url && config.empty && !url && typed.isNotEmpty;
    unawaited(_save(next, fix: first));
  }

  Future<bool> _write(String text) => _caps.change(
    () => _caps.api.capabilitiesSetCodeText(code: _id, text: text),
    'save this MCP server',
  );

  Future<void> _save(String text, {bool fix = false}) async {
    if (text == _text) return;
    if (mounted) {
      setState(() {
        _text = text;
        _url = null;
        _finding = fix;
      });
    }
    final saved = await _write(text);
    if (fix && saved) await _fix(text);
    if (mounted) setState(() => _finding = false);
  }

  Future<void> _fix(String text) async {
    final args = await widget.versions.fix(text);
    if (args == null) return;
    final fixed = withArgs(text, args);
    if (fixed == text) return;
    try {
      if (await _caps.api.capabilitiesCodeText(code: _id) != text) return;
    } on Object catch (error) {
      _caps.workspace.report('Liquid could not read this MCP server: $error');
      return;
    }
    if (!mounted) {
      await _caps.api.capabilitiesSetCodeText(code: _id, text: fixed);
    } else if (await _write(fixed)) {
      await _read();
    }
  }

  void _connect(bool url) {
    final config = _config;
    if (config == null || (_url ?? config.url) == url) return;
    setState(() {
      _url = url == config.url ? null : url;
      _show(url == config.url ? config.line : '');
    });
    _focus.requestFocus();
  }

  Future<void> _keepUpdate(BridgeServerVersion found, String latest) async {
    final (text, config) = (_text, _config);
    if (text == null || config == null) return;
    final args = withVersion(config.args, found.package, found.current, latest);
    if (args == null) {
      _caps.workspace.report('Liquid did not find ${found.current} here.');
      return;
    }
    if (await _write(withArgs(text, args))) await _read();
  }

  Future<void> _skip(String version) => _caps.change(
    () => _caps.api.capabilitiesSkipVersion(server: _id, version: version),
    'skip this version',
  );

  Future<void> _addKey(ValueSection section) async {
    final text = _text;
    if (text == null) return;
    final env = section == ValueSection.env;
    final held = {
      for (final slot in valueSlots(text))
        if (slot.section == section) slot.key,
    };
    final name = await nameAsked(
      context,
      title: env ? 'Add a variable' : 'Add a header',
      action: 'Add',
      hint: 'Set its value on each agent host.',
      problem: (typed) => held.contains(typed)
          ? 'This server already has $typed.'
          : typed.contains(RegExp(r'[\s="]'))
          ? 'A name has no spaces, quotes or =.'
          : null,
    );
    if (name != null && mounted) {
      await _save(withValue(_text ?? text, section, name));
    }
  }

  bool get _asJson =>
      _caps.asJson.value == _id ||
      _config == null ||
      widget.checks.errorsOf(_id).isNotEmpty ||
      widget.unkept.value.any((review) => review.code == _id);

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([
      _caps.asJson,
      widget.checks,
      widget.unkept,
      widget.values,
      widget.versions,
    ]),
    builder: (context, _) {
      if (_text == null) return const LoadingRow();
      if (_asJson) {
        if (_caps.asJson.value != _id) {
          WidgetsBinding.instance.addPostFrameCallback((_) {
            if (mounted && _asJson) _caps.asJson.value = _id;
          });
        }
        return widget.json;
      }
      return _form(context, _config!);
    },
  );

  Widget _form(BuildContext context, ServerConfig config) {
    final url = _url ?? config.url;
    final found = widget.versions.of(widget.server);
    final update = url || _url != null
        ? null
        : widget.versions.updateOf(widget.server);
    final section = url ? ValueSection.headers : ValueSection.env;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        const _Heading('Connects by'),
        Segments<bool>(
          options: const [(false, 'Command'), (true, 'URL')],
          selected: url,
          onSelect: _connect,
        ),
        const SizedBox(height: 10),
        if (update != null)
          _Proposed(config: config, found: found!, latest: update)
        else
          _TargetField(
            controller: _target,
            focus: _focus,
            url: url,
            onDone: _commit,
          ),
        const SizedBox(height: 10),
        if (update != null)
          _Update(
            found: found!,
            latest: update,
            keepFocus: _keep,
            keep: () => unawaited(_keepUpdate(found, update)),
            revert: () => unawaited(_skip(update)),
          )
        else
          _VersionLine(
            text: url
                ? 'The server’s operator sets its version.'
                : _finding
                ? 'Finding the current version…'
                : switch (widget.server.fixedVersion) {
                    final fixed? when _url == null =>
                      'Fixed at $fixed. This does not fix the packages it '
                          'depends on.',
                    _ => 'No fixed version',
                  },
            problem: url ? null : found?.error,
          ),
        const SizedBox(height: WsMetrics.space2),
        _Heading(url ? 'Headers' : 'Environment'),
        for (final slot in valueSlots(_text!))
          if (slot.section == section && _url == null)
            _ValueRow(
              server: serverName(widget.server.name),
              slot: slot,
              hosts: widget.values.value,
            ),
        const SizedBox(height: WsMetrics.space2),
        const _Caption(_foot),
        if (_url == null)
          Padding(
            padding: const EdgeInsets.only(top: WsMetrics.space2),
            child: Transform.translate(
              offset: const Offset(-buttonPadding, 0),
              child: GhostButton(
                icon: LucideIcons.plus,
                label: url ? 'Add header…' : 'Add variable…',
                onPressed: () => unawaited(_addKey(section)),
              ),
            ),
          ),
      ],
    );
  }
}

class _Heading extends StatelessWidget {
  const _Heading(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(
      top: WsMetrics.space3,
      bottom: WsMetrics.space3,
    ),
    child: Semantics(
      header: true,
      child: Text(
        text,
        style: TextStyle(
          fontSize: WsMetrics.fsH3,
          height: WsMetrics.lhH3 / WsMetrics.fsH3,
          fontWeight: WsMetrics.fwSemibold,
          color: context.ws.text,
        ),
      ),
    ),
  );
}

class _Caption extends StatelessWidget {
  const _Caption(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Text(
    text,
    style: TextStyle(
      fontSize: WsMetrics.fsSmall,
      height: WsMetrics.lhSmall / WsMetrics.fsSmall,
      color: context.ws.textFaint,
    ),
  );
}

class _Box extends StatelessWidget {
  const _Box({required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) => ConstrainedBox(
    constraints: const BoxConstraints(maxWidth: _fieldWidth),
    child: Container(
      width: double.infinity,
      constraints: const BoxConstraints(minHeight: WsMetrics.rowMenu),
      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
      decoration: BoxDecoration(
        color: context.ws.recess,
        borderRadius: BorderRadius.circular(WsMetrics.radius),
      ),
      child: child,
    ),
  );
}

class _TargetField extends StatelessWidget {
  const _TargetField({
    required this.controller,
    required this.focus,
    required this.url,
    required this.onDone,
  });

  final TextEditingController controller;
  final FocusNode focus;
  final bool url;
  final VoidCallback onDone;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final mono = codeStyle(context);
    return ListenableBuilder(
      listenable: focus,
      builder: (context, child) => FocusRing(
        shown: focus.hasFocus,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(WsMetrics.radius),
        ),
        child: child!,
      ),
      child: _Box(
        child: Semantics(
          label: url ? 'URL' : 'Command',
          child: TextField(
            key: const Key('server target'),
            controller: controller,
            focusNode: focus,
            maxLines: null,
            keyboardType: TextInputType.text,
            textInputAction: TextInputAction.done,
            inputFormatters: [FilteringTextInputFormatter.singleLineFormatter],
            onSubmitted: (_) => onDone(),
            onTapOutside: (_) => focus.unfocus(),
            style: mono.copyWith(color: ws.text),
            decoration: InputDecoration.collapsed(
              hintText: url
                  ? 'https://mcp.example.com/'
                  : 'npx -y package-name',
              hintStyle: mono.copyWith(color: ws.textFaint),
            ),
          ),
        ),
      ),
    );
  }
}

class _Proposed extends StatelessWidget {
  const _Proposed({
    required this.config,
    required this.found,
    required this.latest,
  });

  final ServerConfig config;
  final BridgeServerVersion found;
  final String latest;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final mono = codeStyle(context).copyWith(color: ws.text);
    final line = config.line;
    final at = line.lastIndexOf(found.current);
    return Stack(
      clipBehavior: Clip.none,
      children: [
        PositionedDirectional(
          start: -_gutter,
          top: 6,
          child: ExcludeSemantics(
            child: Text(
              '1',
              style: mono.copyWith(fontWeight: WsMetrics.fwSemibold),
            ),
          ),
        ),
        _Box(
          child: SelectableText.rich(
            key: const Key('server update'),
            TextSpan(
              children: at < 0
                  ? [TextSpan(text: line)]
                  : [
                      TextSpan(text: line.substring(0, at)),
                      TextSpan(
                        text: latest,
                        style: TextStyle(
                          decoration: TextDecoration.underline,
                          decorationColor: ws.text,
                        ),
                      ),
                      TextSpan(text: line.substring(at + found.current.length)),
                    ],
            ),
            style: mono,
          ),
        ),
      ],
    );
  }
}

class _Update extends StatelessWidget {
  const _Update({
    required this.found,
    required this.latest,
    required this.keepFocus,
    required this.keep,
    required this.revert,
  });

  final BridgeServerVersion found;
  final String latest;
  final FocusNode keepFocus;
  final VoidCallback keep;
  final VoidCallback revert;

  @override
  Widget build(BuildContext context) {
    final released = switch (found.releasedMs) {
      final ms? => ', released ${releasedOn(ms, DateTime.now())}',
      null => '',
    };
    return Wrap(
      spacing: WsMetrics.space3,
      runSpacing: WsMetrics.space3,
      crossAxisAlignment: WrapCrossAlignment.center,
      children: [
        Semantics(
          container: true,
          explicitChildNodes: true,
          label: 'Review update 1 of 1',
          child: CallbackShortcuts(
            bindings: {
              const SingleActivator(LogicalKeyboardKey.backspace): revert,
            },
            child: ReviewFrame(
              title: 'Update',
              what: '${found.package} $latest',
              at: 1,
              count: 1,
              keepFocus: keepFocus,
              keep: keep,
              revert: revert,
            ),
          ),
        ),
        _VersionLine(
          text:
              '${found.current} → $latest$released. Hosts stay on '
              '${found.current} until you keep it.',
          problem: found.error,
          problemText: 'Last check failed',
        ),
      ],
    );
  }
}

class _VersionLine extends StatelessWidget {
  const _VersionLine({
    required this.text,
    this.problem,
    this.problemText = 'Couldn’t check',
  });

  final String text;
  final String? problem;
  final String problemText;

  @override
  Widget build(BuildContext context) => Wrap(
    spacing: WsMetrics.space2,
    children: [
      _Caption(text),
      if (problem case final problem?)
        Tooltip(
          message: problem,
          child: Focus(
            child: Text(
              problemText,
              key: const Key('version not checked'),
              style: TextStyle(
                fontSize: WsMetrics.fsSmall,
                height: WsMetrics.lhSmall / WsMetrics.fsSmall,
                color: context.ws.warning,
              ),
            ),
          ),
        ),
    ],
  );
}

class _ValueRow extends StatefulWidget {
  const _ValueRow({
    required this.server,
    required this.slot,
    required this.hosts,
  });

  final String server;
  final ValueSlot slot;
  final List<HostValueKeys> hosts;

  @override
  State<_ValueRow> createState() => _ValueRowState();
}

class _ValueRowState extends State<_ValueRow> {
  final _popup = OverlayPortalController();
  final _copy = FocusNode(debugLabel: 'Copy command');
  final _button = FocusNode(debugLabel: 'Change the value');

  @override
  void dispose() {
    _copy.dispose();
    _button.dispose();
    super.dispose();
  }

  void _open() {
    setState(_popup.show);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _copy.requestFocus();
    });
  }

  void _close() {
    if (!_popup.isShowing) return;
    setState(_popup.hide);
    _button.requestFocus();
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final key = widget.slot.key;
    final known = widget.hosts.isNotEmpty;
    final status = chipStatus(
      widget.hosts,
      server: widget.server,
      section: widget.slot.section,
      key: key,
    );
    final name = Text(key, style: codeStyle(context).copyWith(color: ws.text));
    final state = Text(
      known ? status.tooltip : 'No agent host answers yet',
      style: TextStyle(
        fontSize: WsMetrics.fsUi,
        color: known && status.warning ? ws.warning : ws.textMuted,
      ),
    );
    return Container(
      key: Key('value $key'),
      constraints: const BoxConstraints(minHeight: 40),
      decoration: BoxDecoration(
        border: Border(bottom: BorderSide(color: ws.border)),
      ),
      child: Row(
        children: [
          Expanded(
            child: LayoutBuilder(
              builder: (context, room) => room.maxWidth < 420
                  ? Padding(
                      padding: const EdgeInsets.symmetric(vertical: 6),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [name, state],
                      ),
                    )
                  : Row(
                      spacing: WsMetrics.space4,
                      children: [
                        SizedBox(width: 200, child: name),
                        Expanded(child: state),
                      ],
                    ),
            ),
          ),
          AnchoredMenu(
            controller: _popup,
            end: true,
            onTapOutside: (_) => _close(),
            menu: (context) => CallbackShortcuts(
              bindings: {
                const SingleActivator(LogicalKeyboardKey.escape): _close,
              },
              child: NotSetPopup(
                keyName: key,
                set: known && !status.opens,
                lacking: status.notSet ? null : listed(status.unset),
                command: setCommand(widget.server, widget.slot.section, key),
                copyFocus: _copy,
              ),
            ),
            child: Semantics(
              label: 'Change $key',
              excludeSemantics: true,
              button: true,
              onTap: _open,
              child: Transform.translate(
                offset: const Offset(buttonPadding, 0),
                child: GhostButton(
                  label: 'Change…',
                  focusNode: _button,
                  onPressed: _open,
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}
