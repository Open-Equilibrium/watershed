import 'package:flutter/material.dart';

import '../controls.dart';
import '../diff/diff_settings.dart';
import '../session/turn_scope.dart';
import '../session/session_state.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../shortcuts/keymap.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/workspace_state.dart';
import 'instruction_list.dart';
import 'narrow_window.dart';
import 'right_panel.dart';
import 'session_card.dart';
import 'session_card_layout.dart';
import 'session_card_settings.dart';

class CardVisibility() extends ChangeNotifier {
  bool _inline = true;
  bool _popover = false;
  bool _beside = true;
  bool _notifyQueued = false;
  bool _disposed = false;

  final FocusNode card = FocusNode(
    debugLabel: 'session card',
    canRequestFocus: false,
    skipTraversal: true,
  );

  bool get beside => _beside;

  bool get shown => _beside ? _inline : _popover;

  void focusFirstControl() {
    card.traversalDescendants
        .where((node) => node.canRequestFocus)
        .firstOrNull
        ?.requestFocus();
  }

  void toggle() {
    if (_beside) {
      _inline = !_inline;
    } else {
      _popover = !_popover;
    }
    notifyListeners();
  }

  void closePopover() {
    if (!_popover) return;
    _popover = false;
    notifyListeners();
  }

  void place(bool beside) {
    if (beside == _beside) return;
    _beside = beside;
    if (beside) _popover = false;
    if (_notifyQueued) return;
    _notifyQueued = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _notifyQueued = false;
      if (!_disposed) notifyListeners();
    });
  }

  @override
  void dispose() {
    _disposed = true;
    card.dispose();
    super.dispose();
  }
}

class const SessionCardArea({
  super.key,
  required final SessionState state,
  required final SessionCardSettingsController settings,
  required final CardVisibility visibility,
  required final DiffSettingsController diffSettings,
  required final double viewportWidth,
  required final ValueChanged<DiffScope> onChanges,
  required final ValueChanged<ProjectScript> onRunScript,
  required final VoidCallback onPullRequest,
  required final VoidCallback onDismiss,
  required final bool panelOver,
  required final VoidCallback onPanelDismiss,
  required final Widget child,
  final WorkspaceState? workspace,
  final SourceOpener? sourceOpener,
  final Widget? panel,
  final bool maximized = false,
}) extends StatelessWidget {
  bool get _over => panel != null && !maximized && panelOver;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: .merge([visibility, diffSettings]),
    builder: (context, _) => CustomMultiChildLayout(
      key: const Key('chat-column'),
      delegate: _CardArea(
        shown: visibility.shown,
        hasPanel: panel != null,
        maximized: maximized,
        over: _over,
        panelWidth: diffSettings.value.width,
        viewportWidth: viewportWidth,
        visibility: visibility,
        widest: context.look.chatWidth.width,
      ),
      children: [
        LayoutId(
          id: _Area.chat,
          child: Covered(covered: maximized || _over, child: child),
        ),
        if (visibility.shown && !maximized)
          LayoutId(id: _Area.card, child: _card()),
        if (_over)
          LayoutId(
            id: _Area.scrim,
            child: CloseArea(onClose: onPanelDismiss, colour: context.ws.scrim),
          ),
        if (panel case final panel?)
          LayoutId(
            id: _Area.panel,
            child: CallbackShortcuts(
              bindings: {
                if (_over) const Keys(.escape).activator: onPanelDismiss,
              },
              child: ColoredBox(color: context.ws.card, child: panel),
            ),
          ),
      ],
    ),
  );

  Widget _card() => CallbackShortcuts(
    bindings: {
      if (!visibility.beside) const Keys(.escape).activator: onDismiss,
    },
    child: Focus(
      focusNode: visibility.card,
      canRequestFocus: false,
      skipTraversal: true,
      child: SessionCard(
        state: state,
        workspace: workspace,
        sourceOpener: sourceOpener,
        settings: settings,
        onChanges: onChanges,
        onRunScript: onRunScript,
        onPullRequest: onPullRequest,
        beside: visibility.beside,
        onOutsidePress: visibility.closePopover,
      ),
    ),
  );
}

enum _Area() {
  chat,
  card,
  scrim,
  panel,
}

class _CardArea({
  required final bool shown,
  required final bool hasPanel,
  required final bool maximized,
  required final bool over,
  required final double? panelWidth,
  required final double viewportWidth,
  required final CardVisibility visibility,
  required final double widest,
}) extends MultiChildLayoutDelegate {
  @override
  void performLayout(Size size) {
    var areaWidth = size.width;
    if (hasChild(_Area.panel)) {
      final width = maximized
          ? size.width
          : RightPanel.widthOf(
              panelWidth,
              viewport: viewportWidth,
              container: size.width,
              over: over,
            );
      layoutChild(_Area.panel, .tightFor(width: width, height: size.height));
      positionChild(_Area.panel, Offset(size.width - width, 0));
      if (!maximized && !over) areaWidth = size.width - width;
    }
    if (hasChild(_Area.scrim)) {
      layoutChild(_Area.scrim, .tight(size));
      positionChild(_Area.scrim, .zero);
    }
    final area = Size(areaWidth, size.height);
    visibility.place(!hasChild(_Area.panel) && cardFitsBeside(area));
    final beside = visibility.beside;
    final lane = chatLane(area.width, beside: beside, widest: widest);
    layoutChild(
      _Area.chat,
      .tightFor(width: lane.width + 2 * WsMetrics.space4, height: size.height),
    );
    positionChild(_Area.chat, Offset(lane.left - WsMetrics.space4, 0));
    if (!shown || !hasChild(_Area.card)) return;
    final top = beside ? cardInset : WsMetrics.space1;
    layoutChild(
      _Area.card,
      BoxConstraints(
        minWidth: cardWidth,
        maxWidth: cardWidth,
        maxHeight: size.height - top - cardInset,
      ),
    );
    positionChild(_Area.card, Offset(area.width - cardInset - cardWidth, top));
  }

  @override
  bool shouldRelayout(_CardArea oldDelegate) =>
      oldDelegate.shown != shown ||
      oldDelegate.hasPanel != hasPanel ||
      oldDelegate.maximized != maximized ||
      oldDelegate.over != over ||
      oldDelegate.panelWidth != panelWidth ||
      oldDelegate.viewportWidth != viewportWidth ||
      oldDelegate.widest != widest;
}
