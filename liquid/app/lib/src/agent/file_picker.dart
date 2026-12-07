import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/git.dart';
import '../session/backend.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

const _limit = 50;

class FilePicker extends StatefulWidget {
  const FilePicker({
    super.key,
    required this.git,
    required this.onOpen,
    required this.onClose,
  });

  final GitBackend git;
  final ValueChanged<String> onOpen;
  final VoidCallback onClose;

  @override
  State<FilePicker> createState() => _FilePickerState();
}

class _FilePickerState extends State<FilePicker> {
  final _text = TextEditingController();
  List<BridgePathEntry> _found = const [];
  bool _searching = true;
  int _chosen = 0;
  int _request = 0;

  @override
  void initState() {
    super.initState();
    unawaited(_search(''));
  }

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  Future<void> _search(String query) async {
    final request = ++_request;
    setState(() => _searching = true);
    final List<BridgePathEntry> found;
    try {
      found = await widget.git.searchEntries(query.trim(), _limit);
    } on Object {
      if (mounted && request == _request) {
        setState(() {
          _found = const [];
          _searching = false;
        });
      }
      return;
    }
    if (!mounted || request != _request) return;
    setState(() {
      _found = [
        for (final entry in found)
          if (!entry.directory) entry,
      ];
      _searching = false;
      _chosen = 0;
    });
  }

  Picker get _choices => Picker(
    count: _found.length,
    chosen: _chosen,
    onChoose: (index) => setState(() => _chosen = index),
    onTake: (index) => widget.onOpen(_found[index].path),
    field: _text,
    onEscape: widget.onClose,
  );

  String _message() {
    if (_searching) return 'Searching workspace files…';
    return _text.text.trim().isEmpty ? 'No files found.' : 'No matching files.';
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return LargeDialog(
      onClose: widget.onClose,
      alignment: Alignment.topCenter,
      child: Padding(
        padding: const EdgeInsets.only(top: 96),
        child: Focus(
          onKeyEvent: (node, event) => _choices.key(event),
          child: FloatingPanel(
            key: const Key('file picker panel'),
            width: 560,
            constraints: const BoxConstraints(maxHeight: 520),
            child: Material(
              type: MaterialType.transparency,
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Container(
                    height: 48,
                    padding: const EdgeInsets.symmetric(
                      horizontal: WsMetrics.space3,
                    ),
                    decoration: BoxDecoration(
                      border: Border(bottom: BorderSide(color: ws.border)),
                    ),
                    child: Row(
                      children: [
                        Icon(
                          LucideIcons.search,
                          size: WsMetrics.iconMd,
                          color: ws.textFaint,
                        ),
                        const SizedBox(width: WsMetrics.space3),
                        Expanded(
                          child: TextField(
                            key: const Key('file picker'),
                            controller: _text,
                            autofocus: true,
                            onChanged: _search,
                            style: TextStyle(
                              fontSize: WsMetrics.fsProse,
                              color: ws.text,
                            ),
                            decoration: InputDecoration.collapsed(
                              hintText: 'Search files…',
                              hintStyle: TextStyle(color: ws.textFaint),
                            ),
                          ),
                        ),
                      ],
                    ),
                  ),
                  if (_found.isEmpty)
                    Padding(
                      padding: const EdgeInsets.all(WsMetrics.space4),
                      child: Text(
                        _message(),
                        textAlign: TextAlign.center,
                        style: TextStyle(color: ws.textMuted),
                      ),
                    )
                  else
                    Flexible(
                      child: _choices.menu((index, take) {
                        final path = _found[index].path;
                        final slash = path.lastIndexOf('/');
                        return MenuRow.custom(
                          leading: Icon(
                            LucideIcons.file,
                            size: WsMetrics.iconMd,
                            color: ws.textMuted,
                          ),
                          child: Text(
                            path.substring(slash + 1),
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                          ),
                          trailing: slash < 0
                              ? null
                              : Flexible(
                                  child: Text(
                                    path.substring(0, slash),
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                    style: TextStyle(
                                      fontSize: WsMetrics.fsSmall,
                                      color: ws.textFaint,
                                    ),
                                  ),
                                ),
                          onTap: take,
                        );
                      }, framed: false),
                    ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
