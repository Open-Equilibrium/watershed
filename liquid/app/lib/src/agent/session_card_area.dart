import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../diff/diff_settings.dart';
import '../session/turn_scope.dart';
import '../session/session_state.dart';
import '../rust/api/details.dart';
import '../shortcuts/keymap.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/workspace_state.dart';
import 'instruction_list.dart';
import 'right_panel.dart';
import 'session_card.dart';
import 'session_card_layout.dart';
import 'session_card_settings.dart';

class CardVisibility extends ChangeNotifier {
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

class SessionCardArea extends StatelessWidget {
  const SessionCardArea({
    super.key,
    required this.state,
    required this.settings,
    required this.visibility,
    required this.diffSettings,
    required this.viewportWidth,
    required this.onChanges,
    required this.onRunScript,
    required this.onPullRequest,
    required this.onDismiss,
    required this.child,
    this.workspace,
    this.sourceOpener,
    this.panel,
    this.maximized = false,
  });

  final SessionState state;
  final WorkspaceState? workspace;
  final SourceOpener? sourceOpener;
  final SessionCardSettingsController settings;
  final CardVisibility visibility;

  final DiffSettingsController diffSettings;

  final double viewportWidth;

  final ValueChanged<DiffScope> onChanges;

  final ValueChanged<BridgeProjectScript> onRunScript;

  final VoidCallback onPullRequest;

  final VoidCallback onDismiss;

  final Widget child;

  final Widget? panel;

  final bool maximized;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([visibility, diffSettings]),
    builder: (context, _) => CustomMultiChildLayout(
      key: const Key('chat-column'),
      delegate: _CardArea(
        shown: visibility.shown,
        hasPanel: panel != null,
        maximized: maximized,
        panelWidth: diffSettings.value.width,
        viewportWidth: viewportWidth,
        visibility: visibility,
        widest: context.look.chatWidth.width,
      ),
      children: [
        LayoutId(
          id: _Area.chat,
          child: ExcludeFocus(
            excluding: maximized,
            child: ExcludeSemantics(excluding: maximized, child: child),
          ),
        ),
        if (visibility.shown && !maximized)
          LayoutId(id: _Area.card, child: _card()),
        if (panel case final panel?) LayoutId(id: _Area.panel, child: panel),
      ],
    ),
  );

  Widget _card() => CallbackShortcuts(
    bindings: {
      if (!visibility.beside)
        const Keys(LogicalKeyboardKey.escape).activator: onDismiss,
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

enum _Area { chat, card, panel }

class _CardArea extends MultiChildLayoutDelegate {
  _CardArea({
    required this.shown,
    required this.hasPanel,
    required this.maximized,
    required this.panelWidth,
    required this.viewportWidth,
    required this.visibility,
    required this.widest,
  });

  final double widest;
  final bool shown;
  final bool hasPanel;
  final bool maximized;
  final double? panelWidth;
  final double viewportWidth;
  final CardVisibility visibility;

  @override
  void performLayout(Size size) {
    var areaWidth = size.width;
    if (hasChild(_Area.panel)) {
      final max = RightPanel.maxWidthOf(viewportWidth, size.width);
      final width = maximized
          ? size.width
          : (panelWidth ?? RightPanel.defaultWidth).clamp(
              RightPanel.minWidth,
              max,
            );
      layoutChild(
        _Area.panel,
        BoxConstraints.tightFor(width: width, height: size.height),
      );
      positionChild(_Area.panel, Offset(size.width - width, 0));
      if (!maximized) areaWidth = size.width - width;
    }
    final area = Size(areaWidth, size.height);
    visibility.place(!hasChild(_Area.panel) && cardFitsBeside(area));
    final beside = visibility.beside;
    final lane = chatLane(area.width, beside: beside, widest: widest);
    layoutChild(
      _Area.chat,
      BoxConstraints.tightFor(
        width: lane.width + 2 * WsMetrics.space4,
        height: size.height,
      ),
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
      oldDelegate.panelWidth != panelWidth ||
      oldDelegate.viewportWidth != viewportWidth ||
      oldDelegate.widest != widest;
}
