import 'dart:async';

import 'package:flutter/material.dart';

import '../confirm.dart';
import '../controls.dart';
import '../editing/line_field.dart';
import '../editing/line_look.dart';
import '../highlight.dart';
import '../line_colours.dart';
import '../pasted_keys/name_text.dart';
import '../rust/api/workflows.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/backend.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/text_figures.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'file_editor.dart' show lineNumber;
import 'page_notice.dart';
import '../owns.dart';
import '../waits.dart';

final _script = RegExp(r'\.(ts|mts|js|mjs)$');
final _version = RegExp(r'@\d+$');

class const WorkflowDefinitionsView({
  super.key,
  required final HostBackend host,
  required final String? file,
  required final ValueChanged<String?> onOpen,
  required final Map<String, ({String text, String? baseline})> drafts,
}) extends StatefulWidget {
  @override
  State<WorkflowDefinitionsView> createState() =>
      _WorkflowDefinitionsViewState();
}

class _WorkflowDefinitionsViewState()
    extends State<WorkflowDefinitionsView>
    with Owns {
  BridgeWorkflowDefinitions? _files;
  String? _error;
  int _reads = 0;
  late final _name = own(TextEditingController());
  bool _naming = false;
  ({String? at, bool deleted, List<WorkflowProblem> problems})? _refusal;

  @override
  void initState() {
    super.initState();
    unawaited(_read());
  }

  Future<void> _read() async {
    final read = ++_reads;
    try {
      final files = await widget.host.workflowDefinitions();
      if (!mounted || read != _reads) return;
      setState(() {
        _files = files;
        _error = null;
      });
    } on Object catch (error) {
      if (!mounted || read != _reads) return;
      setState(() => _error = '$error');
    }
  }

  Future<String?> _readAgain(String name) async {
    final files = await widget.host.workflowDefinitions();
    _reads++;
    if (mounted) setState(() => _files = files);
    return files.files.where((file) => file.name == name).firstOrNull?.source;
  }

  void _open(String? file) {
    setState(() => _refusal = null);
    widget.onOpen(file);
  }

  void _create() {
    final wanted = _name.text.trim();
    if (wanted.isEmpty) return;
    setState(() => _naming = false);
    _open(_script.hasMatch(wanted) ? wanted : '$wanted.ts');
  }

  Future<WorkflowWrite> _save(String name, String source) async {
    final saved = await widget.host.saveWorkflowDefinition(name, source);
    if (saved.changed) unawaited(_read());
    return saved;
  }

  Future<bool> _delete(
    BridgeWorkflowFile file,
    Future<bool> Function() asRead,
  ) async {
    final confirmed = await confirmDanger(
      context,
      cancelFirst: true,
      title:
          'Delete ${file.shownName}? The workflows it defines can no longer be started.',
      action: 'Delete file',
    );
    if (!confirmed || !mounted) return false;
    try {
      if (!await asRead()) return false;
      final deleted = await widget.host.deleteWorkflowDefinition(file.name);
      if (!mounted) return false;
      setState(
        () => _refusal = deleted.problems.isEmpty
            ? null
            : (
                at: deleted.changed ? null : file.name,
                deleted: deleted.changed,
                problems: deleted.problems,
              ),
      );
      if (deleted.changed) {
        widget.drafts.remove(file.name);
        unawaited(_read());
      }
      return deleted.changed;
    } on Object catch (error) {
      if (mounted) {
        setState(
          () => _refusal = (
            at: file.name,
            deleted: false,
            problems: [WorkflowProblem(message: '$error')],
          ),
        );
      }
      return false;
    }
  }

  @override
  Widget build(BuildContext context) {
    final files = _files;
    if (files == null) {
      return _error == null
          ? const PageNotice('Loading the workflow files…', align: .center)
          : PageNotice(
              'Could not read the workflow files. $_error',
              align: .center,
            );
    }
    final refusal = _refusal != null && _refusal!.at == widget.file
        ? _refusal
        : null;
    final between = [
      if (_error case final error?)
        ProblemList(
          title: 'Could not read the workflow files',
          problems: [WorkflowProblem(message: error)],
        ),
      if (refusal != null)
        ProblemList(
          title: refusal.deleted
              ? 'Deleted, but what runs has not caught up yet.'
              : 'Not deleted. Nothing changed on the server.',
          problems: refusal.problems,
        )
      else if (files.problems.isNotEmpty)
        ProblemList(
          title:
              'These files do not fit together. What ran before keeps running.',
          problems: files.problems,
        ),
    ];
    if (widget.file case final name?) {
      final shown = files.files.where((file) => file.name == name).firstOrNull;
      return Column(
        crossAxisAlignment: .stretch,
        children: [
          ...between,
          Expanded(
            child: _Editor(
              key: ValueKey(name),
              name: name,
              source: shown?.source,
              onDisk: shown?.problems ?? const [],
              drafts: widget.drafts,
              onRead: () => _readAgain(name),
              onSave: (source) => _save(name, source),
              onClose: () => widget.onOpen(null),
              onDelete: files.single || shown == null
                  ? null
                  : (asRead) async {
                      final gone = await _delete(shown, asRead);
                      if (gone && mounted) widget.onOpen(null);
                    },
            ),
          ),
        ],
      );
    }
    final ws = context.ws;
    final muted = smallStyle(ws.textMuted);
    final listed = {for (final file in files.files) file.name: file};
    final names = {...listed.keys, ...widget.drafts.keys};
    return ListView(
      padding: const .all(WsMetrics.space4),
      children: [
        ...between,
        Row(
          spacing: WsMetrics.space3,
          children: [
            Expanded(
              child: Text(
                'Every file in ${files.directory} defines workflows. A change to one is picked up without a restart.',
                style: muted,
              ),
            ),
            if (!files.single)
              if (_naming)
                SizedBox(
                  width: 260,
                  child: Row(
                    spacing: WsMetrics.space1,
                    children: [
                      Expanded(
                        child: CallbackShortcuts(
                          bindings: {
                            const SingleActivator(.escape): () =>
                                setState(() => _naming = false),
                          },
                          child: NameText(
                            field: const ValueKey('workflow file name'),
                            autofocus: true,
                            controller: _name,
                            onSubmitted: (_) => _create(),
                            style: compactStyle(ws.text),
                            decoration: InputDecoration(
                              isDense: true,
                              hintText: 'release.ts',
                              border: const OutlineInputBorder(),
                            ),
                          ),
                        ),
                      ),
                      SecondaryButton(label: 'Create', onPressed: _create),
                    ],
                  ),
                )
              else
                SecondaryButton(
                  label: 'New file',
                  icon: LucideIcons.plus,
                  onPressed: () => setState(() {
                    _name.clear();
                    _naming = true;
                  }),
                ),
          ],
        ),
        const SizedBox(height: WsMetrics.space3),
        if (names.isEmpty)
          const PageNotice(
            'No workflows yet. Make the first file here, or ask an agent to write one in that folder.',
            align: .center,
          )
        else
          DecoratedBox(
            decoration: roundedBox(null, border: ws.border),
            child: Column(
              children: [
                for (final name in names)
                  _FileRow(
                    name: name,
                    file: listed[name],
                    unsaved: widget.drafts.containsKey(name),
                    onTap: () => _open(name),
                  ),
              ],
            ),
          ),
      ],
    );
  }
}

class const _FileRow({
  required final String name,
  required final BridgeWorkflowFile? file,
  required final bool unsaved,
  required final VoidCallback onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Material(
      type: .transparency,
      child: InkButton(
        onTap: onTap,
        hoverColor: ws.hover,
        child: Padding(
          padding: const .symmetric(
            horizontal: WsMetrics.space3,
            vertical: WsMetrics.space2,
          ),
          child: Row(
            spacing: WsMetrics.space3,
            children: [
              Icon(LucideIcons.filePlus, size: 16, color: ws.textMuted),
              Expanded(
                child: Column(
                  crossAxisAlignment: .start,
                  children: [
                    Text(
                      file?.shownName ?? name,
                      overflow: .ellipsis,
                      style: compactStyle(ws.text).mono,
                    ),
                    if (file case final file?)
                      Text(
                        file.workflows.isEmpty
                            ? 'Defines no workflows'
                            : file.workflows
                                  .map((tag) => tag.replaceFirst(_version, ''))
                                  .join(', '),
                        overflow: .ellipsis,
                        style: smallStyle(ws.textMuted),
                      ),
                  ],
                ),
              ),
              if (unsaved) Text('Unsaved', style: smallStyle(ws.textMuted)),
              if (file?.problems.isNotEmpty ?? false)
                Text(
                  'Does not load',
                  style: smallStyle(ws.danger, WsMetrics.fwMedium),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

class const _Editor({
  super.key,
  required final String name,
  required final String? source,
  required final List<WorkflowProblem> onDisk,
  required final Future<String?> Function() onRead,
  required final Future<WorkflowWrite> Function(String source) onSave,
  required final VoidCallback onClose,
  required final Future<void> Function(Future<bool> Function() asRead)?
  onDelete,
  required final Map<String, ({String text, String? baseline})> drafts,
}) extends StatefulWidget {
  @override
  State<_Editor> createState() => _EditorState();
}

class _EditorState() extends State<_Editor> with Waits, Owns {
  late final _draft =
      widget.drafts[widget.name] ??
      (text: widget.source ?? '', baseline: widget.source);
  late final _text = own(TextEditingController(text: _draft.text));
  late final _colours = LineColours(languageOf(widget.name));
  late final _focus = own(FocusNode(debugLabel: 'Workflow source'));
  late String? _baseline = _draft.baseline;
  late bool _dirty = _text.text != (_baseline ?? '');
  ({String? source})? _found;
  bool _deleting = false;
  bool _savedOnce = false;
  bool _written = false;
  List<WorkflowProblem> _problems = const [];

  @override
  void initState() {
    super.initState();
    _text.addListener(_changed);
  }

  void _changed() {
    final dirty = _text.text != (_baseline ?? '');
    if (dirty) {
      widget.drafts[widget.name] = (text: _text.text, baseline: _baseline);
    } else {
      widget.drafts.remove(widget.name);
    }
    if (dirty != _dirty) setState(() => _dirty = dirty);
  }

  Future<bool> _asRead() async {
    final source = await widget.onRead();
    final same = source == _baseline || source == _text.text;
    if (mounted) {
      setState(() {
        _found = same ? null : (source: source);
        _problems = const [];
      });
    }
    return same;
  }

  void _settle(String? source, {required bool mine}) {
    setState(() {
      _found = null;
      _savedOnce = false;
      _baseline = source;
    });
    if (!mine) _text.text = source ?? '';
    _changed();
    if (!mine && source == null) widget.onClose();
  }

  Future<void> _save() async {
    if (!_dirty || _deleting) return;
    final edited = _text.text;
    await waitFor(() async {
      if (!await _asRead()) return;
      final saved = await widget.onSave(edited);
      if (!mounted) return;
      setState(() {
        _problems = saved.problems;
        _written = saved.changed;
        if (saved.changed) {
          _baseline = edited;
          _savedOnce = true;
        }
      });
      _changed();
    });
  }

  Future<void> _delete() async {
    final delete = widget.onDelete;
    if (delete == null || waiting || _deleting) return;
    setState(() => _deleting = true);
    await delete(_asRead);
    if (mounted) setState(() => _deleting = false);
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final status = waiting
        ? 'Checking…'
        : _dirty
        ? 'Unsaved changes'
        : _savedOnce && _problems.isEmpty
        ? 'Saved and running'
        : null;
    return CallbackShortcuts(
      bindings: {
        withLead(.keyS): _save,
        const SingleActivator(.keyS, control: true): _save,
      },
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          Padding(
            padding: const .symmetric(
              horizontal: WsMetrics.space4,
              vertical: WsMetrics.space2,
            ),
            child: Row(
              spacing: WsMetrics.space2,
              children: [
                const Spacer(),
                if (status != null)
                  Text(status, style: smallStyle(ws.textMuted)),
                if (widget.onDelete != null)
                  SecondaryButton(
                    label: 'Delete',
                    onPressed: waiting || _deleting ? null : _delete,
                    disabledReason: 'Wait until this file is saved or deleted',
                  ),
                PrimaryButton(
                  label: 'Save',
                  onPressed: !_dirty || waiting || _deleting ? null : _save,
                  disabledReason: _dirty
                      ? 'Wait until this file is saved or deleted'
                      : 'Nothing changed since the last save',
                ),
              ],
            ),
          ),
          if (widget.onDisk.isNotEmpty && _problems.isEmpty)
            ProblemList(
              title: 'The file on disk does not load. The last version that did keeps running.',
              problems: widget.onDisk,
            ),
          if (_problems.isNotEmpty)
            ProblemList(
              title: _written
                  ? 'Saved, but it does not run yet.'
                  : 'Not saved. Nothing changed on the server.',
              problems: _problems,
            ),
          if (problem case final failure?)
            ProblemList(
              title: 'Could not save',
              problems: [WorkflowProblem(message: failure)],
            ),
          if (_found case (:final source)?)
            ProblemList(
              title:
                  'The file ${source == null ? 'was deleted' : 'changed'} on disk since you opened it. Nothing was written, and your text is still here.',
              problems: const [],
              actions: [
                SecondaryButton(
                  label: 'Keep mine',
                  onPressed: () => _settle(source, mine: true),
                ),
                SecondaryButton(
                  label: source == null ? 'Discard mine' : 'Show new version',
                  onPressed: () => _settle(source, mine: false),
                ),
              ],
            ),
          Expanded(
            child: LineField(
              key: const ValueKey('workflow source'),
              controller: _text,
              focusNode: _focus,
              style: monoStyle(context),
              height: .fill,
              onLines: _colours.follow,
              look: (line, lines) =>
                  LineLook(pieces: _colours.pieces(context, lines, line)),
              gutter: lineNumber,
            ),
          ),
        ],
      ),
    );
  }
}

class const ProblemList({
  super.key,
  required final String title,
  required final List<WorkflowProblem> problems,
  final List<Widget> actions = const [],
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final style = smallStyle(ws.text);
    return Container(
      margin: const .symmetric(
        horizontal: WsMetrics.space4,
        vertical: WsMetrics.space2,
      ),
      padding: const .all(WsMetrics.space3),
      decoration: roundedBox(ws.dangerSubtle),
      child: Column(
        crossAxisAlignment: .start,
        spacing: WsMetrics.space1,
        children: [
          Text(title, style: style.copyWith(fontWeight: WsMetrics.fwMedium)),
          for (final problem in problems)
            Text(
              problem.line == null
                  ? problem.message
                  : 'Line ${problem.line}: ${problem.message}',
              style: style,
            ),
          if (actions.isNotEmpty)
            Wrap(spacing: WsMetrics.space2, children: actions),
        ],
      ),
    );
  }
}
