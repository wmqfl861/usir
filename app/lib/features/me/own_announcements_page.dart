// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../account/announcements_page.dart';

/// What the operator of the account's server announces. They have been read
/// once the page has shown them.
class OwnAnnouncementsPage extends StatelessWidget {
  const OwnAnnouncementsPage({super.key});

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.settings().server(),
    builder: (context, server) {
      final announcements = server?.announcements ?? const <Announcement>[];
      return _MarkRead(
        announcements: announcements,
        child: AnnouncementsPage(announcements: announcements),
      );
    },
  );
}

/// Tells the core library that the user has seen [announcements].
class _MarkRead extends StatefulWidget {
  const _MarkRead({required this.announcements, required this.child});

  final List<Announcement> announcements;
  final Widget child;

  @override
  State<_MarkRead> createState() => _MarkReadState();
}

class _MarkReadState extends State<_MarkRead> {
  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _mark();
  }

  @override
  void didUpdateWidget(_MarkRead oldWidget) {
    super.didUpdateWidget(oldWidget);
    _mark();
  }

  void _mark() {
    final settings = CoreScope.of(context).settings();
    for (final Announcement(:id, :updatedAtMs, :unread)
        in widget.announcements) {
      if (!unread) continue;
      // When it does not go through, it is unread the next time, too.
      settings
          .markAnnouncementRead(announcementId: id, updatedAtMs: updatedAtMs)
          .ignore();
    }
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
