import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:intl/intl.dart';

import '../controls.dart';
import '../dialog_form.dart';
import '../workspace/choice_anchor.dart';
import '../workspace/pending_values.dart';
import '../pasted_keys/key_pastes.dart';
import '../rust/api/capabilities_area.dart';
import '../rust/api/thread_tools.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/agent_review.dart' show ReviewFrame;
import 'area_state.dart';
import 'check.dart';
import 'server_config.dart';
import 'sync_report.dart';
import 'value_chips.dart';
import 'value_slots.dart';
import 'versions.dart';
import '../owns.dart';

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

class const ServerEditor({
  super.key,
  required final CapabilitiesState caps,
  required final BridgeCapabilityEntry server,
  required final ServerVersions versions,
  required final CodeChecks checks,
  required final ValueListenable<List<BridgeCodeReview>> unkept,
  required final ValueListenable<List<HostValueKeys>> values,
  required final Widget json,
}) extends StatefulWidget {
  @override
  State<ServerEditor> createState() => _ServerEditorState();
}

class _ServerEditorState() extends State<ServerEditor> with Owns {
  late final _target = own(TextEditingController());
  late final _focus = own(
    FocusNode(debugLabel: 'MCP server target')..addListener(_left),
  );
  late final _keep = own(FocusNode(debugLabel: 'Keep the update'));
  String? _text;
  String _shown = '';
  bool? _url;
  bool _finding = false;
  bool _closing = false;
  String? _base;
  Future<void> _writing = Future.value();

  late final _caps = widget.caps;

  late final _id = widget.server.id;

  late final _pending = _caps.workspace.pendingValues;
  late final _place = draftAt(_id, field: 'server');

  ServerConfig? get _config => switch (_text) {
    final text? => ServerConfig.read(text),
    null => null,
  };

  @override
  void initState() {
    super.initState();
    listen(widget.checks.opened, _openRequested);
    unawaited(_read());
  }

  @override
  void didUpdateWidget(ServerEditor old) {
    super.didUpdateWidget(old);
    if (old.server != widget.server) unawaited(_read());
  }

  @override
  void dispose() {
    _closing = true;
    if (!_pending.drafts.any(
      (d) => d.place == _place && d.text == _target.text.trim(),
    )) {
      _commit();
    }
    super.dispose();
  }

  Future<void> _read() async {
    await _writing;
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
      final dirty = _target.text != _shown;
      final url = _config?.url;
      _text = text;
      if (dirty && (url != _config?.url || _url != null)) {
        _url ??= url;
        return;
      }
      _base = text;
      _url = null;
      if (dirty) return;
      _show(_config?.line ?? '');
      final draft = _pending.drafts.where((d) => d.place == _place).firstOrNull;
      if (draft != null) {
        final (base, url) = draft.from as (String, bool);
        _base = base;
        _url = url == _config?.url ? null : url;
        _target.text = draft.text;
      }
    });
  }

  void _show(String line) {
    _shown = line;
    _target.text = line;
  }

  void _left() {
    if (!_focus.hasFocus) _commit();
  }

  void _openRequested() {
    if (widget.checks.opened.value?.$1 == _id && !_asJson) {
      _focus.requestFocus();
    }
  }

  void _clearDraft() => _pending.drafts.removeWhere((d) => d.place == _place);

  void _commit() {
    final (text, typed) = (_text, _target.text.trim());
    final config = _config;
    if (text == null || config == null) return;
    if (typed == _shown) {
      _clearDraft();
      return;
    }
    final url = _url ?? config.url;
    if (typed.isEmpty && url != config.url) return;
    final next = url ? withUrl(text, typed) : withCommand(text, typed);
    final first = config.empty && !url && typed.isNotEmpty;
    unawaited(_save(next, shown: typed, fix: first));
  }

  Future<bool> _write(String text) {
    final written = _writing.then(
      (_) => _caps.change(
        () => _caps.api.capabilitiesSetCodeText(
          code: _id,
          text: text,
          basedOn: _base,
        ),
        'save this MCP server',
      ),
    );
    _writing = written.then((saved) {
      if (saved) _base = text;
    });
    return written;
  }

  Future<void> _save(String text, {String? shown, bool fix = false}) async {
    final before = (text: _text, shown: _shown, url: _url);
    final from = (_base!, _url ?? _config!.url);
    _shown = shown ?? _shown;
    if (text == _text) {
      _clearDraft();
      return;
    }
    if (!_closing) {
      setState(() {
        _text = text;
        _url = null;
        _finding = fix;
      });
    }
    final versions = widget.versions;
    final saved = await _write(text);
    if (shown != null) {
      _clearDraft();
      if (!saved) {
        _pending.keep(
          UnsentText(_place, shown, from: from)
            ..refusal = 'Liquid did not save this MCP server.',
        );
      }
    }
    if (fix && saved) await _fix(text, versions);
    if (!mounted) return;
    setState(() {
      _finding = false;
      if (saved || _text != text) return;
      _text = before.text;
      _shown = before.shown;
      _url = before.url;
    });
  }

  Future<bool> _current(String text) async {
    try {
      return await _caps.api.capabilitiesCodeText(code: _id) == text;
    } on Object catch (error) {
      _caps.workspace.report('Liquid could not read this MCP server: $error');
      return false;
    }
  }

  Future<void> _fix(String text, ServerVersions versions) async {
    final args = await versions.fix(text);
    if (args == null) return;
    final fixed = withArgs(text, args);
    if (fixed == text || !await _current(text)) return;
    if (!mounted) {
      await _caps.api.capabilitiesSetCodeText(
        code: _id,
        text: fixed,
        basedOn: text,
      );
    } else if (await _write(fixed)) {
      await _read();
    }
  }

  void _connect(bool url) {
    final config = _config;
    if (config == null || (_url ?? config.url) == url) return;
    setState(() {
      _clearDraft();
      _base = _text;
      _url = url == config.url ? null : url;
      _show(url == config.url ? config.line : '');
    });
    _focus.requestFocus();
  }

  Future<void> _keepUpdate(String text, List<String> args) async {
    if (await _current(text) && mounted && _text == text) {
      await _write(withArgs(text, args));
    }
    if (mounted) await _read();
  }

  Future<void> _skip(String version) => _caps.change(
    () => _caps.api.capabilitiesSkipVersion(server: _id, version: version),
    'skip this version',
  );

  Future<void> _addKey(ValueSection section) async {
    final text = _text;
    if (text == null) return;
    final env = section == .env;
    final held = {
      for (final slot in valueSlots(text))
        if (slot.section == section) slot.key,
    };
    final name = await askText(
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

  bool get _asJson {
    final config = _config;
    return _caps.asJson.value == _id ||
        config == null ||
        !config.empty && widget.checks.errorsIn(_id, _text!).isNotEmpty ||
        widget.unkept.value.any((review) => review.code == _id);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: .merge([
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
    final text = _text!;
    final version = widget.versions.of(widget.server, config);
    final found = version?.found;
    final update = url || _url != null ? null : version?.args;
    final section = url ? ValueSection.headers : ValueSection.env;
    return Column(
      crossAxisAlignment: .start,
      children: [
        const _Heading('Connects by'),
        Segments<bool>(
          options: const [(false, 'Command'), (true, 'URL')],
          selected: url,
          onSelect: _connect,
        ),
        const SizedBox(height: 10),
        if (update != null)
          _Proposed(
            line: config.commandLine(update),
            package: found!.package,
            latest: found.latest!,
          )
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
            latest: found.latest!,
            keepFocus: _keep,
            keep: () => unawaited(_keepUpdate(text, update)),
            revert: () => unawaited(_skip(found.latest!)),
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
        Text(_foot, style: captionStyle(context.ws.textFaint)),
        if (_url == null)
          Padding(
            padding: const .only(top: WsMetrics.space2),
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

class const _Heading(final String text) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Padding(
    padding: const .symmetric(vertical: WsMetrics.space3),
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

class const _Box({required final Widget child}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ConstrainedBox(
    constraints: const BoxConstraints(maxWidth: _fieldWidth),
    child: Container(
      width: .infinity,
      constraints: const BoxConstraints(minHeight: WsMetrics.rowMenu),
      padding: const .symmetric(horizontal: 10, vertical: 6),
      decoration: roundedBox(context.ws.recess),
      child: child,
    ),
  );
}

class const _TargetField({
  required final TextEditingController controller,
  required final FocusNode focus,
  required final bool url,
  required final VoidCallback onDone,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final mono = codeStyle(context);
    return ListenableBuilder(
      listenable: focus,
      builder: (context, child) => FocusRing(
        shown: focus.hasFocus,
        shape: RoundedRectangleBorder(
          borderRadius: .circular(WsMetrics.radius),
        ),
        child: child!,
      ),
      child: _Box(
        child: Semantics(
          label: url ? 'URL' : 'Command',
          child: WithoutKeys(
            builder: (keys) => TextField(
              key: const Key('server target'),
              controller: controller,
              focusNode: focus,
              maxLines: null,
              keyboardType: .text,
              textInputAction: .done,
              inputFormatters: [
                keys,
                FilteringTextInputFormatter.singleLineFormatter,
              ],
              contextMenuBuilder: keys.menu,
              onSubmitted: (_) => onDone(),
              onTapOutside: (_) => focus.unfocus(),
              style: mono.copyWith(color: ws.text),
              decoration: .collapsed(
                hintText: url
                    ? 'https://mcp.example.com/'
                    : 'npx -y package-name',
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class const _Proposed({
  required final String package,
  required final String line,
  required final String latest,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final mono = codeStyle(context).copyWith(color: ws.text);
    final at = line.indexOf(latest, line.indexOf(package) + package.length);
    return Stack(
      clipBehavior: .none,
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
                          decoration: .underline,
                          decorationColor: ws.text,
                        ),
                      ),
                      TextSpan(text: line.substring(at + latest.length)),
                    ],
            ),
            style: mono,
          ),
        ),
      ],
    );
  }
}

class const _Update({
  required final BridgeServerVersion found,
  required final String latest,
  required final FocusNode keepFocus,
  required final VoidCallback keep,
  required final VoidCallback revert,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final released = switch (found.releasedMs) {
      final ms? => ', released ${releasedOn(ms, .now())}',
      null => '',
    };
    return Wrap(
      spacing: WsMetrics.space3,
      runSpacing: WsMetrics.space3,
      crossAxisAlignment: .center,
      children: [
        Semantics(
          container: true,
          explicitChildNodes: true,
          label: 'Review update 1 of 1',
          child: CallbackShortcuts(
            bindings: {const SingleActivator(.backspace): revert},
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

class const _VersionLine({
  required final String text,
  final String? problem,
  final String problemText = 'Couldn’t check',
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Wrap(
    spacing: WsMetrics.space2,
    children: [
      Text(text, style: captionStyle(context.ws.textFaint)),
      if (problem case final problem?)
        Tooltip(
          message: problem,
          child: Focus(
            child: Text(
              problemText,
              key: const Key('version not checked'),
              style: captionStyle(context.ws.warning),
            ),
          ),
        ),
    ],
  );
}

class const _ValueRow({
  required final String server,
  required final ValueSlot slot,
  required final List<HostValueKeys> hosts,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final key = slot.key;
    final known = hosts.isNotEmpty;
    final status = chipStatus(
      hosts,
      server: server,
      section: slot.section,
      key: key,
    );
    final name = Text(key, style: codeStyle(context).copyWith(color: ws.text));
    final state = Text(
      known ? status.tooltip : 'No agent host answers yet',
      style: uiStyle(known && status.warning ? ws.warning : ws.textMuted),
    );
    return Container(
      key: Key('value $key'),
      constraints: const BoxConstraints(minHeight: 40),
      decoration: ruledBox(ws),
      child: Row(
        children: [
          Expanded(
            child: LayoutBuilder(
              builder: (context, room) => room.maxWidth < 420
                  ? Padding(
                      padding: const .symmetric(vertical: 6),
                      child: Column(
                        crossAxisAlignment: .start,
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
          QueryAnchor(
            height: null,
            end: true,
            menu: (_) => NotSetPopup(
              keyName: key,
              set: known && !status.opens,
              lacking: status.notSet ? null : listed(status.unset),
              command: setCommand(server, slot.section, key),
            ),
            anchor: (toggle, _) => Semantics(
              label: 'Change $key',
              excludeSemantics: true,
              button: true,
              onTap: toggle,
              child: Transform.translate(
                offset: const Offset(buttonPadding, 0),
                child: GhostButton(label: 'Change…', onPressed: toggle),
              ),
            ),
          ),
        ],
      ),
    );
  }
}
