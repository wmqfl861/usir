// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../account/account_banner.dart';
import '../communities/community_parts.dart';
import '../communities/community_texts.dart';
import '../communities/l10n/communities_localizations.dart';
import 'l10n/community_admin_localizations.dart';

/// A page about something in [community], such as what the user manages
/// there. Its name stands below the title: whoever is in several must not
/// take one for another.
class AdminPage extends StatelessWidget {
  const AdminPage({
    super.key,
    required this.community,
    required this.title,
    required List<Widget> this.children,
    this.whileClosing = false,
  }) : body = null;

  /// A page with a [body] of its own, such as a list that loads as it
  /// scrolls or a placeholder.
  const AdminPage.custom({
    super.key,
    required this.community,
    required this.title,
    required Widget this.body,
    this.whileClosing = false,
  }) : children = null;

  /// The community.
  final CommunityView community;

  /// The title in the bar.
  final String title;

  /// The content, one below the other.
  final List<Widget>? children;

  /// The content of [AdminPage.custom].
  final Widget? body;

  /// Whether the page has its content also while the operator of the server
  /// is closing the community, when nobody manages it any more.
  final bool whileClosing;

  /// As much of the name as is still legible in one line.
  static const _nameLength = 24;

  @override
  Widget build(BuildContext context) {
    final name = Text(
      cutTo(_nameLength, communityName(context, community.name)),
    );
    const banner = AccountBanner();
    if (community.dissolvesAtMs case final dissolvesAtMs? when !whileClosing) {
      return UsirPage.custom(
        title: title,
        subtitle: name,
        banner: banner,
        body: PagePlaceholder(
          key: const Key('admin.closing'),
          icon: Icons.hourglass_bottom,
          title: CommunitiesLocalizations.of(context).communitiesClosing,
          text: closingText(context, dissolvesAtMs),
        ),
      );
    }
    return switch (children) {
      null => UsirPage.custom(
        title: title,
        subtitle: name,
        banner: banner,
        body: body!,
      ),
      final children => UsirPage(
        title: title,
        subtitle: name,
        banner: banner,
        children: children,
      ),
    };
  }
}

/// What an [AdminPage] has instead of its content for somebody who may not
/// do this, such as an admin whose role the owner has just taken away.
class NotAllowed extends StatelessWidget {
  const NotAllowed({super.key});

  @override
  Widget build(BuildContext context) {
    final texts = CommunityAdminLocalizations.of(context);
    return PagePlaceholder(
      icon: Icons.admin_panel_settings_outlined,
      title: texts.adminOff,
      text: texts.adminOffText,
    );
  }
}
