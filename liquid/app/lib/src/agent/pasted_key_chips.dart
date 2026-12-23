import 'package:flutter/material.dart';

import '../after_build.dart';
import '../controls.dart';
import '../menu.dart';
import '../pasted_keys/pasted_keys.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'secured_key.dart';

const _width = 320.0;
const _chipWidth = 224.0;

class const SecureKeysButton({
  super.key,
  required final PastedKeys keys,
  required final String draft,
  required final VoidCallback onSecure,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final count = keys.items.length;
    return PrimaryButton(
      label: count == 1 ? 'Secure key' : 'Secure all ($count)',
      onPressed: keys.saving || keys.duplicates(draft).isNotEmpty
          ? null
          : onSecure,
      disabledReason: keys.saving ? 'Securing…' : 'Duplicate key name',
    );
  }
}

class const PastedKeyChips({
  super.key,
  required final PastedKeys keys,
  required final String draft,
  required final ValueChanged<String> onDraft,
  final FocusNode? field,
  final Widget? last,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final duplicates = keys.duplicates(draft);
    return Align(
      alignment: .centerLeft,
      child: Wrap(
        spacing: WsMetrics.space2,
        runSpacing: WsMetrics.space2,
        crossAxisAlignment: .center,
        children: [
          for (final item in keys.items)
            _KeyChip(
              key: ObjectKey(item.id),
              keys: keys,
              item: item,
              duplicate: duplicates.contains(item),
              draft: draft,
              onDraft: onDraft,
              onGone: () => field?.requestFocus(),
            ),
          ?last,
        ],
      ),
    );
  }
}

class const _KeyChip({
  super.key,
  required final PastedKeys keys,
  required final PastedKey item,
  required final bool duplicate,
  required final String draft,
  required final ValueChanged<String> onDraft,
  required final VoidCallback onGone,
}) extends StatefulWidget {
  @override
  State<_KeyChip> createState() => _KeyChipState();
}

class _KeyChipState() extends State<_KeyChip> {
  final _popover = OverlayPortalController();
  final _trigger = FocusNode(debugLabel: 'pasted key');

  @override
  void dispose() {
    _trigger.dispose();
    super.dispose();
  }

  void _close() {
    setState(_popover.hide);
    _trigger.requestFocus();
  }

  void _flip() => _popover.isShowing ? _close() : setState(_popover.show);

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final _KeyChip(:keys, :item, :duplicate) = widget;
    final flip = keys.saving ? null : _flip;
    return AnchoredMenu(
      controller: _popover,
      above: true,
      width: _width,
      onTapOutside: (_) => setState(_popover.hide),
      menu: (_) => CallbackShortcuts(
        bindings: {const SingleActivator(.escape): _close},
        child: _KeyDetails(
          keys: keys,
          item: item,
          duplicate: duplicate,
          draft: widget.draft,
          onDraft: widget.onDraft,
          onGone: widget.onGone,
        ),
      ),
      child: Semantics(
        button: true,
        enabled: flip != null,
        expanded: _popover.isShowing,
        label: '${item.name}, pasted key',
        hint: duplicate ? 'Duplicate key name' : null,
        onTap: flip,
        child: ExcludeSemantics(
          child: InkWell(
            focusNode: _trigger,
            borderRadius: .circular(WsMetrics.radius),
            onTap: flip,
            child: Container(
              constraints: const BoxConstraints(maxWidth: _chipWidth),
              height: WsMetrics.heightChip,
              padding: const .symmetric(horizontal: WsMetrics.space3),
              decoration: roundedBox(
                duplicate ? ws.warningSubtle : null,
                border: duplicate ? ws.warningBorder : ws.rimChip,
              ),
              child: Row(
                mainAxisSize: .min,
                spacing: WsMetrics.space2,
                children: [
                  Icon(
                    duplicate
                        ? LucideIcons.triangleAlert
                        : LucideIcons.keyRound,
                    size: WsMetrics.iconSm,
                    color: ws.warning,
                  ),
                  Flexible(
                    child: Text(
                      item.name,
                      maxLines: 1,
                      overflow: .ellipsis,
                      style: compactStyle(ws.text),
                    ),
                  ),
                  Icon(
                    LucideIcons.chevronDown,
                    size: WsMetrics.iconSm,
                    color: ws.textMuted,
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

class const _KeyDetails({
  required final PastedKeys keys,
  required final PastedKey item,
  required final bool duplicate,
  required final String draft,
  required final ValueChanged<String> onDraft,
  required final VoidCallback onGone,
}) extends StatefulWidget {
  @override
  State<_KeyDetails> createState() => _KeyDetailsState();
}

class _KeyDetailsState() extends State<_KeyDetails> {
  late final _name = TextEditingController(text: widget.item.name);
  final _nameFocus = FocusNode(debugLabel: 'key name');
  var _shown = false;
  var _confirming = false;

  PastedKeys get _keys => widget.keys;
  PastedKey get _item => widget.item;

  @override
  void initState() {
    super.initState();
    afterBuild(_nameFocus.requestFocus);
  }

  @override
  void dispose() {
    _nameFocus.dispose();
    _name.dispose();
    super.dispose();
  }

  bool get _renames => _keys.canRename(_item, _name.text, widget.draft);

  void _rename() {
    if (_renames) setState(() => _keys.rename(_item, _name.text));
  }

  void _remove() {
    _keys.removeAll([_item]);
    widget.onGone();
  }

  void _pasteAsIs() {
    _remove();
    widget.onDraft(withAppended(widget.draft, _item.text));
  }

  void _replaceExisting() {
    final draft = _keys.replaceExisting(_item, widget.draft);
    if (draft != widget.draft) widget.onDraft(draft);
  }

  @override
  Widget build(BuildContext context) => FloatingPanel(
    width: _width,
    padding: const .all(WsMetrics.space4),
    child: SingleChildScrollView(
      child: Column(
        mainAxisSize: .min,
        crossAxisAlignment: .stretch,
        spacing: WsMetrics.space3,
        children: _confirming ? _confirm(context) : _details(context),
      ),
    ),
  );

  List<Widget> _confirm(BuildContext context) => [
    Text(
      'The full key will appear in your draft and chat history if you send it.',
      style: smallStyle(context.ws.text),
    ),
    Row(
      mainAxisAlignment: .end,
      spacing: WsMetrics.space2,
      children: [
        GhostButton(
          label: 'Cancel',
          onPressed: () => setState(() => _confirming = false),
        ),
        DangerButton(label: 'Paste as is', onPressed: _pasteAsIs),
      ],
    ),
  ];

  List<Widget> _details(BuildContext context) {
    final ws = context.ws;
    return [
      Row(
        spacing: WsMetrics.space2,
        children: [
          Expanded(
            child: CallbackShortcuts(
              bindings: {const SingleActivator(.enter): _rename},
              child: Semantics(
                label: 'Key name',
                child: TextField(
                  key: const Key('key name'),
                  controller: _name,
                  focusNode: _nameFocus,
                  autocorrect: false,
                  enableSuggestions: false,
                  style: monoStyle(context),
                  decoration: const InputDecoration(isDense: true),
                  onChanged: (_) => setState(() {}),
                ),
              ),
            ),
          ),
          if (_name.text != _item.name)
            SecondaryButton(
              label: 'Rename',
              onPressed: _renames ? _rename : null,
              disabledReason:
                  'Use letters, digits and _, and a name no other '
                  'key has',
            ),
        ],
      ),
      Row(
        spacing: WsMetrics.space2,
        children: [
          Expanded(
            child: ExcludeSemantics(
              child: Text(
                _shown ? _item.value : '•••• •••• ${_item.ending}',
                style: monoStyle(context),
              ),
            ),
          ),
          Semantics(
            toggled: _shown,
            child: LiquidIconButton(
              icon: _shown ? LucideIcons.eyeOff : LucideIcons.eye,
              tooltip: 'Show ${_item.name}',
              onPressed: () => setState(() => _shown = !_shown),
            ),
          ),
        ],
      ),
      if (widget.duplicate)
        Row(
          spacing: WsMetrics.space2,
          children: [
            Expanded(
              child: Text(
                'Duplicate key name',
                style: smallStyle(ws.warning, WsMetrics.fwMedium),
              ),
            ),
            SecondaryButton(
              label: 'Replace existing',
              onPressed: _replaceExisting,
            ),
          ],
        ),
      Text(secretFileNote(many: false), style: smallStyle(ws.textMuted)),
      Row(
        mainAxisAlignment: .spaceBetween,
        children: [
          SecondaryButton(
            label: 'Remove',
            color: ws.danger,
            onPressed: _remove,
          ),
          SecondaryButton(
            label: 'Paste as is',
            onPressed: () => setState(() => _confirming = true),
          ),
        ],
      ),
    ];
  }
}
