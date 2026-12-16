import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/media.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'focus_gate.dart';
import 'media_block.dart';

const maxCellFiles = 100;

const _chipGap = WsMetrics.space1;
const _chipPadding = 6.0;
const _chipIcon = 13.0;

IconData _iconOf(BridgeMedia file) =>
    file.mediaType.startsWith('image/') ? LucideIcons.image : LucideIcons.file;

class FileChips extends StatelessWidget {
  const FileChips(this.files, {super.key, this.uploading = const []});

  final List<BridgeMedia> files;
  final List<PendingUpload> uploading;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final style = TextStyle(fontSize: WsMetrics.fsCompact, color: ws.text);
    return LayoutBuilder(
      builder: (context, constraints) {
        double widthOf(BridgeMedia file) {
          final painter = TextPainter(
            text: TextSpan(text: file.name, style: style),
            textDirection: TextDirection.ltr,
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
                Flexible(
                  child: Padding(
                    padding: const EdgeInsets.only(right: _chipGap),
                    child: Container(
                      key: ValueKey('file chip ${file.name}'),
                      constraints: const BoxConstraints(maxWidth: 150),
                      height: 22,
                      padding: const EdgeInsets.symmetric(
                        horizontal: _chipPadding,
                      ),
                      decoration: BoxDecoration(
                        color: ws.subtle,
                        borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
                        border: Border.all(color: ws.border),
                      ),
                      child: Row(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          Icon(
                            _iconOf(file),
                            size: _chipIcon,
                            color: ws.textMuted,
                          ),
                          const SizedBox(width: 4),
                          Flexible(
                            child: Text(
                              file.name,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: style,
                            ),
                          ),
                        ],
                      ),
                    ),
                  ),
                ),
              if (shown < files.length)
                Text(
                  '+${files.length - shown}',
                  style: TextStyle(
                    fontSize: WsMetrics.fsCompact,
                    color: ws.textFaint,
                  ),
                ),
              for (final upload in uploading)
                Flexible(
                  child: Padding(
                    padding: const EdgeInsets.only(right: _chipGap),
                    child: Container(
                      key: ValueKey('file upload ${upload.name}'),
                      constraints: const BoxConstraints(maxWidth: 150),
                      height: 22,
                      padding: const EdgeInsets.symmetric(
                        horizontal: _chipPadding,
                      ),
                      decoration: BoxDecoration(
                        color: ws.subtle,
                        borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
                        border: Border.all(color: ws.border),
                      ),
                      child: Row(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          Flexible(
                            child: Text(
                              upload.name,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: style,
                            ),
                          ),
                          const SizedBox(width: 4),
                          UploadBar(upload, width: 40),
                        ],
                      ),
                    ),
                  ),
                ),
            ],
          ),
        );
      },
    );
  }
}

class FilesPicker extends StatefulWidget {
  const FilesPicker({
    super.key,
    required this.files,
    required this.onSave,
    required this.onRemove,
    required this.onAdd,
    required this.onClose,
    required this.onTab,
    this.request,
    this.onKeys,
  });

  final List<BridgeMedia> files;
  final ValueChanged<BridgeMedia> onSave;
  final ValueChanged<int> onRemove;
  final VoidCallback onAdd;
  final VoidCallback onClose;
  final ValueChanged<bool> onTab;

  final Object? request;
  final void Function(KeyEventResult Function(KeyEvent event)? keys)? onKeys;

  static const _labelHeight = 26.0;
  static const _width = 300.0;

  static double heightFor(int files) =>
      2 * WsMetrics.space1 +
      (files > 0 ? _labelHeight + files * WsMetrics.rowMenu + 9 : 0) +
      WsMetrics.rowMenu;

  @override
  State<FilesPicker> createState() => _FilesPickerState();
}

class _FilesPickerState extends State<FilesPicker> {
  late final _focus = FocusNode(debugLabel: 'Files picker', onKeyEvent: _key);
  var _chosen = 0;

  void _choose(int index) => setState(() => _chosen = index);

  @override
  void initState() {
    super.initState();
    widget.onKeys?.call((event) => _key(_focus, event));
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) focusAfterWait(widget.request, _focus);
    });
  }

  @override
  void dispose() {
    widget.onKeys?.call(null);
    _focus.dispose();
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
    if (event is KeyUpEvent) return KeyEventResult.ignored;
    switch (event.logicalKey) {
      case LogicalKeyboardKey.backspace || LogicalKeyboardKey.delete
          when _chosen < widget.files.length:
        if (event is! KeyRepeatEvent) widget.onRemove(_chosen);
      case LogicalKeyboardKey.tab:
        widget.onTab(HardwareKeyboard.instance.isShiftPressed);
      default:
        return _keys.key(event);
    }
    return KeyEventResult.handled;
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
        padding: const EdgeInsets.all(WsMetrics.space1),
        child: _keys.menu(
          (index, take) => index < files.length
              ? MenuRow.custom(
                  onTap: take,
                  child: Row(
                    spacing: WsMetrics.space2,
                    children: [
                      Icon(
                        _iconOf(files[index]),
                        size: WsMetrics.iconSm,
                        color: ws.textMuted,
                      ),
                      Expanded(
                        child: Text(
                          '${files[index].name} · ${sizeLabel(files[index].size)}',
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            fontSize: WsMetrics.fsUi,
                            color: ws.text,
                          ),
                        ),
                      ),
                    ],
                  ),
                  trailing: index == _chosen
                      ? Row(
                          mainAxisSize: MainAxisSize.min,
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
