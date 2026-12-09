import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../rust/api/workflows.dart';
import '../session/backend.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

final _script = RegExp(r'\.(ts|mts|js|mjs)$');
final _version = RegExp(r'@\d+$');

class WorkflowDefinitionsView extends StatefulWidget {
  const WorkflowDefinitionsView({
    super.key,
    required this.host,
    required this.file,
    required this.onOpen,
    required this.drafts,
  });

  final HostBackend host;
  final String? file;
  final ValueChanged<String?> onOpen;
  final Map<String, String> drafts;

  @override
  State<WorkflowDefinitionsView> createState() =>
      _WorkflowDefinitionsViewState();
}

class _WorkflowDefinitionsViewState extends State<WorkflowDefinitionsView> {
  BridgeWorkflowDefinitions? _files;
  String? _error;
  int _reads = 0;
  final _name = TextEditingController();
  bool _naming = false;
  ({String? at, bool deleted, List<BridgeWorkflowProblem> problems})? _refusal;

  @override
  void initState() {
    super.initState();
    unawaited(_read());
  }

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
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

  Future<BridgeWorkflowWrite> _save(String name, String source) async {
    final saved = await widget.host.saveWorkflowDefinition(name, source);
    if (saved.changed) unawaited(_read());
    return saved;
  }

  Future<bool> _delete(BridgeWorkflowFile file) async {
    final confirmed =
        await showDialog<bool>(
          context: context,
          builder: (context) => DangerDialog(
            title:
                'Delete ${file.shownName}? The workflows it defines can no longer be started.',
            action: 'Delete file',
            children: const [],
          ),
        ) ??
        false;
    if (!confirmed || !mounted) return false;
    try {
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
            problems: [BridgeWorkflowProblem(message: '$error')],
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
          ? const _Notice('Loading the workflow files…')
          : _Notice('Could not read the workflow files. $_error');
    }
    final refusal = _refusal != null && _refusal!.at == widget.file
        ? _refusal
        : null;
    final between = [
      if (_error case final error?)
        ProblemList(
          title: 'Could not read the workflow files',
          problems: [BridgeWorkflowProblem(message: error)],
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
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          ...between,
          Expanded(
            child: _Editor(
              key: ValueKey(name),
              name: name,
              source: shown?.source ?? '',
              onDisk: shown?.problems ?? const [],
              drafts: widget.drafts,
              onSave: (source) => _save(name, source),
              onDelete: files.single || shown == null
                  ? null
                  : () async {
                      final gone = await _delete(shown);
                      if (gone && mounted) widget.onOpen(null);
                    },
            ),
          ),
        ],
      );
    }
    final ws = context.ws;
    final muted = TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textMuted);
    return ListView(
      padding: const EdgeInsets.all(WsMetrics.space4),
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
                            const SingleActivator(
                              LogicalKeyboardKey.escape,
                            ): () =>
                                setState(() => _naming = false),
                          },
                          child: TextField(
                            key: const ValueKey('workflow file name'),
                            autofocus: true,
                            controller: _name,
                            onSubmitted: (_) => _create(),
                            style: TextStyle(
                              fontSize: WsMetrics.fsCompact,
                              color: ws.text,
                            ),
                            decoration: InputDecoration(
                              isDense: true,
                              hintText: 'release.ts',
                              hintStyle: TextStyle(color: ws.textFaint),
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
        if (files.files.isEmpty)
          const _Notice(
            'No workflows yet. Make the first file here, or ask an agent to write one in that folder.',
          )
        else
          DecoratedBox(
            decoration: BoxDecoration(
              border: Border.all(color: ws.border),
              borderRadius: BorderRadius.circular(WsMetrics.radiusLg),
            ),
            child: Column(
              children: [
                for (final file in files.files)
                  _FileRow(file: file, onTap: () => _open(file.name)),
              ],
            ),
          ),
      ],
    );
  }
}

class _FileRow extends StatelessWidget {
  const _FileRow({required this.file, required this.onTap});

  final BridgeWorkflowFile file;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Material(
      type: MaterialType.transparency,
      child: InkWell(
        onTap: onTap,
        hoverColor: ws.hover,
        child: Padding(
          padding: const EdgeInsets.symmetric(
            horizontal: WsMetrics.space3,
            vertical: WsMetrics.space2,
          ),
          child: Row(
            spacing: WsMetrics.space3,
            children: [
              Icon(LucideIcons.filePlus, size: 16, color: ws.textMuted),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      file.shownName,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        fontFamily: WsMetrics.fontMono.first,
                        fontFamilyFallback: WsMetrics.fontMono,
                        fontSize: WsMetrics.fsCompact,
                        color: ws.text,
                      ),
                    ),
                    Text(
                      file.workflows.isEmpty
                          ? 'Defines no workflows'
                          : file.workflows
                                .map((tag) => tag.replaceFirst(_version, ''))
                                .join(', '),
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        fontSize: WsMetrics.fsSmall,
                        color: ws.textMuted,
                      ),
                    ),
                  ],
                ),
              ),
              if (file.problems.isNotEmpty)
                Text(
                  'Does not load',
                  style: TextStyle(
                    fontSize: WsMetrics.fsSmall,
                    fontWeight: WsMetrics.fwMedium,
                    color: ws.danger,
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

class _Editor extends StatefulWidget {
  const _Editor({
    super.key,
    required this.name,
    required this.source,
    required this.onDisk,
    required this.onSave,
    required this.onDelete,
    required this.drafts,
  });

  final Map<String, String> drafts;
  final String name;
  final String source;
  final List<BridgeWorkflowProblem> onDisk;
  final Future<BridgeWorkflowWrite> Function(String source) onSave;
  final Future<void> Function()? onDelete;

  @override
  State<_Editor> createState() => _EditorState();
}

class _EditorState extends State<_Editor> {
  late final _text = TextEditingController(
    text: widget.drafts[widget.name] ?? widget.source,
  );
  late String _baseline = widget.source;
  bool _saving = false;
  bool _deleting = false;
  bool _savedOnce = false;
  bool _written = false;
  List<BridgeWorkflowProblem> _problems = const [];
  String? _failure;

  @override
  void initState() {
    super.initState();
    _text.addListener(_changed);
  }

  void _changed() {
    setState(() {});
    _keepDraft();
  }

  void _keepDraft() {
    if (_dirty) {
      widget.drafts[widget.name] = _text.text;
    } else {
      widget.drafts.remove(widget.name);
    }
  }

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  bool get _dirty => _text.text != _baseline;

  Future<void> _save() async {
    if (!_dirty || _saving || _deleting) return;
    final edited = _text.text;
    setState(() {
      _saving = true;
      _failure = null;
    });
    try {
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
      _keepDraft();
    } on Object catch (error) {
      if (mounted) setState(() => _failure = '$error');
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  Future<void> _delete() async {
    final delete = widget.onDelete;
    if (delete == null || _saving || _deleting) return;
    setState(() => _deleting = true);
    await delete();
    if (mounted) setState(() => _deleting = false);
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final status = _saving
        ? 'Checking…'
        : _dirty
        ? 'Unsaved changes'
        : _savedOnce && _problems.isEmpty
        ? 'Saved and running'
        : null;
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.keyS, meta: true): _save,
        const SingleActivator(LogicalKeyboardKey.keyS, control: true): _save,
      },
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.symmetric(
              horizontal: WsMetrics.space4,
              vertical: WsMetrics.space2,
            ),
            child: Row(
              spacing: WsMetrics.space2,
              children: [
                const Spacer(),
                if (status != null)
                  Text(
                    status,
                    style: TextStyle(
                      fontSize: WsMetrics.fsSmall,
                      color: ws.textMuted,
                    ),
                  ),
                if (widget.onDelete != null)
                  SecondaryButton(
                    label: 'Delete',
                    onPressed: _saving || _deleting ? null : _delete,
                    disabledReason: 'Wait until this file is saved or deleted',
                  ),
                PrimaryButton(
                  label: 'Save',
                  onPressed: !_dirty || _saving || _deleting ? null : _save,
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
          if (_failure case final failure?)
            ProblemList(
              title: 'Could not save',
              problems: [BridgeWorkflowProblem(message: failure)],
            ),
          Expanded(
            child: Padding(
              padding: const EdgeInsets.all(WsMetrics.space4),
              child: TextField(
                key: const ValueKey('workflow source'),
                controller: _text,
                expands: true,
                maxLines: null,
                textAlignVertical: TextAlignVertical.top,
                style: TextStyle(
                  fontFamily: WsMetrics.fontMono.first,
                  fontFamilyFallback: WsMetrics.fontMono,
                  fontSize: WsMetrics.fsMono,
                  color: ws.text,
                ),
                decoration: const InputDecoration(border: OutlineInputBorder()),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class ProblemList extends StatelessWidget {
  const ProblemList({super.key, required this.title, required this.problems});

  final String title;
  final List<BridgeWorkflowProblem> problems;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final style = TextStyle(fontSize: WsMetrics.fsSmall, color: ws.text);
    return Container(
      margin: const EdgeInsets.symmetric(
        horizontal: WsMetrics.space4,
        vertical: WsMetrics.space2,
      ),
      padding: const EdgeInsets.all(WsMetrics.space3),
      decoration: BoxDecoration(
        color: ws.dangerSubtle,
        borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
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
        ],
      ),
    );
  }
}

class _Notice extends StatelessWidget {
  const _Notice(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Center(
    child: Padding(
      padding: const EdgeInsets.all(WsMetrics.space4),
      child: Text(
        text,
        textAlign: TextAlign.center,
        style: TextStyle(color: context.ws.textMuted),
      ),
    ),
  );
}
