import 'dart:async';

import 'package:flutter/material.dart';
import 'package:intl/intl.dart' show DateFormat;

import '../agent/mention_menu.dart';
import '../menu.dart';
import '../rust/api/section.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import 'cell_pickers.dart';
import 'cell_values.dart' show dateInput;
import 'lookup.dart';
import 'page_icon.dart';
import 'table_cells.dart' show daysLocale;
import 'table_data.dart' show shownIdOf;
import 'workspace_state.dart';

String mentionDay(DateTime date) => DateFormat(
  date.year == DateTime.now().year ? 'd MMMM' : 'd MMMM yyyy',
  'en_US',
).format(date);

class WritingMentions(final WorkspaceState state, [super.text])
    extends Mentions {
  int _request = 0;
  bool _ended = false;
  final _calendar = TextEditingController();

  @override
  void dispose() {
    _ended = true;
    _calendar.dispose();
    super.dispose();
  }

  MentionChoice _page(String id, MentionKind kind, String title) => (
    name: 'page:$id',
    label: titled(title),
    kind: kind,
    icon: state.iconOf(id),
    detail: state.areas.value.byId(state.areaOfPage(id))?.name ?? '',
  );

  void offer(
    String? text, [
    List<MentionChoice> agents = const [],
    BuildContext? context,
  ]) {
    final request = ++_request;
    if (text == null) return show(const []);
    unawaited(_offer(text, request, agents, context));
  }

  Future<void> _offer(
    String text,
    int request,
    List<MentionChoice> agents,
    BuildContext? context,
  ) async {
    final wanted = text.trim();
    final today = storedDays.format(DateTime.now());
    final days = [...mentionDays(query: wanted, today: today)];
    if (days.isEmpty && context != null && wanted.isNotEmpty) {
      if (parseDay(wanted, daysLocale(context)) case final day?) {
        days.add((wanted, storedDays.format(day)));
      }
    }
    final dates = <MentionChoice>[
      ...agents,
      for (final (label, iso) in days)
        (
          name: 'date:$iso',
          label: label,
          detail: wanted.isEmpty
              ? DateFormat('EEE d MMMM', 'en_US').format(DateTime.parse(iso))
              : mentionDay(DateTime.parse(iso)),
          kind: .date,
          icon: '',
        ),
      if ('choose a day'.startsWith(wanted.toLowerCase()))
        (name: '', label: 'Choose a day…', detail: '', kind: .date, icon: ''),
    ];
    if (wanted.isEmpty) {
      show([
        ...dates,
        for (final page in state.recent.value.take(5))
          if (state.areaOfPage(page) != null)
            _page(page, .recent, state.titleOf(page)),
      ]);
      return;
    }
    show(dates);
    try {
      final hits = (await state.read(query(.search, search: wanted, limit: 6)))
          .hits;
      if (_ended || request != _request || trigger == null) return;
      show([
        ...dates,
        for (final hit in hits)
          if (hit.found == .page) _page(hit.id, .page, hit.text),
        for (final hit in hits)
          if (hit.found == .row && hit.rowPage != null)
            (
              name: 'page:${hit.rowPage!.page}',
              label: titled(hit.rowPage!.title),
              detail: state.tables.value.byId(hit.rowPage!.table)?.name ?? '',
              kind: .row,
              icon: hit.shownId ?? '',
            ),
        ...afterPages(wanted.toLowerCase()),
      ]);
    } on Object catch (error) {
      if (!_ended && request == _request) state.readFailed(error);
    }
  }

  Iterable<MentionChoice> afterPages(String wanted) => const [];

  Future<String?> pick(
    BuildContext context,
    Offset position, [
    String? old,
    Object? group,
  ]) async {
    final locale = daysLocale(context);
    _calendar.text = old == null
        ? ''
        : shownDays(locale).format(DateTime.parse(old.substring(5)));
    return showContextMenu<String>(context, position, (choose) {
      void enter(String? date) {
        if (date != null) choose('date:$date');
      }

      return [
        MenuWidget(
          TapRegion(
            groupId: group,
            child: DatePicker(
              text: _calendar,
              locale: locale,
              onPick: (date) => date == null ? choose('') : enter(date),
              onEnter: (date, _) => enter(date),
              onTab: (_) =>
                  enter(dateInput(_calendar.text, locale)?.split('T').first),
              onClose: () => Navigator.pop(context),
            ),
          ),
        ),
      ];
    }, width: 290);
  }
}

class const MentionChip(
  final WorkspaceState state,
  final String target,
  final TextStyle style, {
  super.key,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ink = style.copyWith(color: context.ws.accent);
    if (target.startsWith('date:')) {
      return Row(
        mainAxisSize: .min,
        spacing: 4,
        children: [
          Icon(LucideIcons.calendar, size: style.fontSize, color: ink.color),
          Text(mentionDay(DateTime.parse(target.substring(5))), style: ink),
        ],
      );
    }
    final page = target.substring(5);
    final lookup =
        state.areaOfPage(page) == null || state.rowPages[page] != null;
    if (!lookup) return _title(page, ink, null, false);
    return FutureBuilder<String?>(
      future: state.track(_rowNumber(context, page)),
      builder: (_, result) => _title(
        page,
        ink,
        result.data,
        result.hasError || result.connectionState != ConnectionState.done,
      ),
    );
  }

  Future<String?> _rowNumber(BuildContext context, String page) async {
    try {
      final place = await state.rowPages.find(page);
      if (!context.mounted || place == null) return null;
      final rows = (await state.read(
        query(.rows, block: place.table, row: place.row),
      )).rows;
      return rows.isEmpty ? null : shownIdOf(rows.first);
    } on Object catch (error) {
      if (context.mounted) state.readFailed(error);
      rethrow;
    }
  }

  Widget _title(String page, TextStyle ink, String? number, bool pending) =>
      withPageTitles(state, (context, _) {
        final muted = context.ws.textMuted;
        final faint = ink.copyWith(color: muted);
        if (state.areaOfPage(page) == null) {
          return pending
              ? const SizedBox.shrink()
              : Text('Deleted Page', style: faint);
        }
        return Row(
          mainAxisSize: .min,
          spacing: 4,
          children: [
            if (number != null)
              Text(number, style: faint)
            else
              PageIcon(state.iconOf(page), color: muted),
            Flexible(
              child: Text(
                titled(state.titleOf(page)),
                maxLines: 1,
                overflow: .ellipsis,
                style: ink,
              ),
            ),
          ],
        );
      });
}

Widget withPageTitles(WorkspaceState state, TransitionBuilder builder) =>
    ListenableBuilder(
      listenable: state.areas,
      builder: (_, _) => ListenableBuilder(
        listenable: Listenable.merge([
          state.rowPages,
          for (final area in state.areas.value) state.pages(area.id),
        ]),
        builder: builder,
      ),
    );
