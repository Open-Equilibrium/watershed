import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../controls.dart';
import '../owns.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../rust/api/media.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'cell_values.dart';
import 'media_block.dart';
import 'table_data.dart';
import 'workspace_state.dart';

const maxCellFiles = 100;

extension CellFiles on TableData {
  static bool _same(BridgeMedia a, BridgeMedia b) =>
      a.attachment == b.attachment && a.name == b.name;

  Future<BridgeRow?> _takes(String row, String field, int more) async {
    try {
      final asked = query(.rows, block: block, row: row);
      final held = (await read(asked)).rows.firstOrNull;
      if (held == null) {
        throw 'Liquid did not add the files, as their row went; add them again.';
      }
      if ((shown(held, field)?.files.length ?? 0) + more > maxCellFiles) {
        throw 'A cell holds at most $maxCellFiles files.';
      }
      return held;
    } on Object catch (problem) {
      views.state.report('$problem');
      return null;
    }
  }

  Future<void> addFiles(String row, String field, List<MediaSource> sources) {
    final state = views.state;
    Future<void> copy() async {
      if (sources.isEmpty) return;
      if (await _takes(row, field, sources.length) == null) return;
      final uploads = [
        for (final MediaSource(:name, :size) in sources)
          PendingUpload(name, size, null),
      ];
      final files = await state.pendingValues.uploading(
        (table: block, row: row),
        field,
        uploads,
        () => attachAll(
          state,
          sources,
          (at, written) => uploads[at].written.value = written,
        ),
      );
      if (files.isEmpty) return;
      final held = await _takes(row, field, files.length);
      if (held == null) return;
      changeCell(
        row,
        field,
        filesValue([...?shown(held, field)?.files, ...files]),
        add: filesValue(files),
      ).ignore();
    }

    return state.track(state.pendingValues.copyInTurn(block, copy));
  }

  void removeFile(String row, String field, List<BridgeMedia> files, int at) {
    final file = files[at];
    final equalBefore = files
        .take(at)
        .where((held) => _same(held, file))
        .length;
    final left = [...files]..removeAt(at);
    changeCell(
      row,
      field,
      left.isEmpty ? null : filesValue(left),
      remove: filesValue([file]),
      equalBefore: equalBefore,
    ).ignore();
  }
}

const _chipGap = WsMetrics.space1;
const _chipPadding = 6.0;
const _chipIcon = 13.0;

IconData _iconOf(BridgeMedia file) =>
    file.mediaType.startsWith('image/') ? LucideIcons.image : LucideIcons.file;

class const FileChips(
  final List<BridgeMedia> files, {
  super.key,
  final List<PendingUpload> uploading = const [],
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final style = compactStyle(ws.text);
    Widget chip(
      String key,
      String name, {
      IconData? icon,
      PendingUpload? upload,
    }) => Flexible(
      child: Padding(
        padding: const .only(right: _chipGap),
        child: Container(
          key: ValueKey('$key $name'),
          constraints: const BoxConstraints(maxWidth: 150),
          height: 22,
          padding: const .symmetric(horizontal: _chipPadding),
          decoration: roundedBox(ws.subtle, border: ws.border),
          child: Row(
            mainAxisSize: .min,
            children: [
              if (icon != null) ...[
                Icon(icon, size: _chipIcon, color: ws.textMuted),
                const SizedBox(width: 4),
              ],
              Flexible(child: OneLine(name, style)),
              if (upload != null) ...[
                const SizedBox(width: 4),
                UploadBar(upload, width: 40),
              ],
            ],
          ),
        ),
      ),
    );

    return LayoutBuilder(
      builder: (context, constraints) {
        double widthOf(BridgeMedia file) {
          final painter = TextPainter(
            text: TextSpan(text: file.name, style: style),
            textDirection: .ltr,
            maxLines: 1,
          )..layout(maxWidth: 150);
          final width = painter.width;
          painter.dispose();
          return 2 * _chipPadding + _chipIcon + 4 + width + _chipGap;
        }

        const more = 28.0;
        var used = 0.0;
        var shown = 0;
        for (final (index, file) in files.indexed) {
          final width = widthOf(file);
          final rest = index == files.length - 1 ? 0 : more;
          if (shown > 0 && used + width + rest > constraints.maxWidth) break;
          used += width;
          shown++;
        }
        return ClipRect(
          child: Row(
            children: [
              for (final file in files.take(shown))
                chip('file chip', file.name, icon: _iconOf(file)),
              if (shown < files.length)
                Text(
                  '+${files.length - shown}',
                  style: compactStyle(ws.textFaint),
                ),
              for (final upload in uploading)
                chip('file upload', upload.name, upload: upload),
            ],
          ),
        );
      },
    );
  }
}

class const FilesPicker({
  super.key,
  required final List<BridgeMedia> files,
  required final ValueChanged<BridgeMedia> onSave,
  required final ValueChanged<int> onRemove,
  required final VoidCallback onAdd,
  required final VoidCallback onClose,
  required final ValueChanged<bool> onTab,
  final void Function(KeyEventResult Function(KeyEvent event)? keys)? onKeys,
}) extends StatefulWidget {
  static const _labelHeight = 26.0;
  static const _width = 300.0;

  static double heightFor(int files) =>
      2 * WsMetrics.space1 +
      (files > 0 ? _labelHeight + files * WsMetrics.rowMenu + 9 : 0) +
      WsMetrics.rowMenu;

  @override
  State<FilesPicker> createState() => _FilesPickerState();
}

class _FilesPickerState() extends State<FilesPicker> with Owns {
  late final _focus = own(
    FocusNode(debugLabel: 'Files picker', onKeyEvent: _key),
  );
  var _chosen = 0;

  void _choose(int index) => setState(() => _chosen = index);

  @override
  void initState() {
    super.initState();
    widget.onKeys?.call((event) => _key(_focus, event));
    afterBuild(_focus.requestFocus);
  }

  @override
  void dispose() {
    widget.onKeys?.call(null);
    super.dispose();
  }

  int get _count => widget.files.length + 1;

  void _take(int index) {
    if (index < widget.files.length) {
      widget.onSave(widget.files[index]);
    } else {
      widget.onAdd();
    }
  }

  Picker get _keys => Picker(
    count: _count,
    chosen: _chosen,
    onChoose: _choose,
    onTake: _take,
    before: {
      if (widget.files.isNotEmpty) ...{
        0: MenuHeading(
          widget.files.length == 1 ? '1 file' : '${widget.files.length} files',
        ),
        widget.files.length: const MenuDivider(),
      },
    },
    onEscape: widget.onClose,
  );

  KeyEventResult _key(FocusNode _, KeyEvent event) {
    if (event is KeyUpEvent) return .ignored;
    switch (event.logicalKey) {
      case .backspace || .delete when _chosen < widget.files.length:
        if (event is! KeyRepeatEvent) widget.onRemove(_chosen);
      case .tab:
        widget.onTab(HardwareKeyboard.instance.isShiftPressed);
      default:
        return _keys.key(event);
    }
    return .handled;
  }

  @override
  void didUpdateWidget(FilesPicker old) {
    super.didUpdateWidget(old);
    if (_chosen >= _count) _chosen = _count - 1;
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final files = widget.files;
    return Focus(
      focusNode: _focus,
      child: FloatingPanel(
        key: const Key('files picker'),
        width: FilesPicker._width,
        padding: const .all(WsMetrics.space1),
        child: _keys.menu(
          (index, take) => index < files.length
              ? .custom(
                  label:
                      '${files[index].name} · ${sizeLabel(files[index].size)}',
                  onTap: take,
                  child: Row(
                    spacing: WsMetrics.space2,
                    children: [
                      SmallIcon(_iconOf(files[index]), ws.textMuted),
                      Expanded(
                        child: OneLine(
                          '${files[index].name} · ${sizeLabel(files[index].size)}',
                          uiStyle(ws.text),
                        ),
                      ),
                    ],
                  ),
                  trailing: index == _chosen
                      ? Row(
                          mainAxisSize: .min,
                          children: [
                            LiquidIconButton(
                              key: ValueKey('file save ${files[index].name}'),
                              icon: LucideIcons.download,
                              tooltip: 'Save as…',
                              onPressed: () => widget.onSave(files[index]),
                            ),
                            LiquidIconButton(
                              key: ValueKey('file remove ${files[index].name}'),
                              icon: LucideIcons.x,
                              tooltip: 'Remove',
                              onPressed: () => widget.onRemove(index),
                            ),
                          ],
                        )
                      : null,
                )
              : MenuRow(
                  key: const Key('add files'),
                  icon: LucideIcons.plus,
                  label: 'Add files…',
                  onTap: take,
                ),
        ),
      ),
    );
  }
}
