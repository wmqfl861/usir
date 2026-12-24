// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/auth.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../account/announcements_page.dart';
import '../account/l10n/account_localizations.dart';
import '../common/common.dart';
import 'l10n/me_localizations.dart';

/// Shows the user what the operator of the account's server announces and
/// they have not seen yet: when the app starts, or as soon as nothing else
/// is in front of [child]. They have seen it once they close it.
class NewAnnouncements extends StatefulWidget {
  const NewAnnouncements({super.key, required this.child});

  /// The first page with an account.
  final Widget child;

  @override
  State<NewAnnouncements> createState() => _NewAnnouncementsState();
}

class _NewAnnouncementsState extends State<NewAnnouncements> {
  UsirApp? _core;
  StreamSubscription<ServerInfo?>? _subscription;
  ServerInfo? _server;
  bool _isOpen = false;

  /// What the user has closed since the app started: the core library may
  /// not get to keep that.
  final Set<(String, int)> _seen = {};

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final core = CoreScope.of(context);
    if (!identical(core, _core)) {
      _core = core;
      _subscription?.cancel();
      _server = null;
      _subscription = core.settings().server().listen((server) {
        _server = server;
        _show();
      });
    }
    // What was in front of the page may have closed.
    if (ModalRoute.isCurrentOf(context) ?? true) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _show());
    }
  }

  @override
  void dispose() {
    _subscription?.cancel();
    super.dispose();
  }

  static (String, int) _versionOf(Announcement announcement) =>
      (announcement.id, announcement.updatedAtMs);

  Future<void> _show() async {
    if (!mounted || _isOpen) return;
    final server = _server;
    if (server == null || ModalRoute.of(context)?.isCurrent == false) return;
    final announcements = [
      for (final announcement in server.announcements)
        if (announcement.unread && !_seen.contains(_versionOf(announcement)))
          announcement,
    ];
    if (announcements.isEmpty) return;
    final settings = _core!.settings();
    _isOpen = true;
    await openPage<void>(
      context,
      NewAnnouncementsPage(
        server: server.serverName,
        announcements: announcements,
      ),
      modal: true,
    );
    _isOpen = false;
    for (final announcement in announcements) {
      final (id, updatedAtMs) = _versionOf(announcement);
      _seen.add((id, updatedAtMs));
      settings
          .markAnnouncementRead(announcementId: id, updatedAtMs: updatedAtMs)
          .ignore();
    }
    // Others may have come meanwhile.
    unawaited(_show());
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

/// What the operator of [server] has announced since the user last looked.
class NewAnnouncementsPage extends StatelessWidget {
  const NewAnnouncementsPage({
    super.key,
    required this.server,
    required this.announcements,
  });

  /// The name of the server.
  final String server;

  /// The announcements, the newest first.
  final List<Announcement> announcements;

  @override
  Widget build(BuildContext context) {
    final texts = MeLocalizations.of(context);
    return StepPage(
      heading: AccountLocalizations.of(context).accountAnnouncements,
      intro: [
        texts.meNewAnnouncementsIntro(server),
        CommonLocalizations.of(context).commonOperatorNeeds,
      ].join('\n\n'),
      actions: [
        UsirButton(
          key: const Key('announcements.seen'),
          label: texts.meNewAnnouncementsSeen,
          onPressed: () => closePage(context),
        ),
      ],
      children: [
        for (final announcement in announcements)
          AnnouncementCard(announcement: announcement),
      ],
    );
  }
}
