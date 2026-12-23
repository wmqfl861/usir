// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../account/account_banner.dart';
import '../communities/community_texts.dart';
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
  }) : body = null;

  /// A page with a [body] of its own, such as a list that loads as it
  /// scrolls or a placeholder.
  const AdminPage.custom({
    super.key,
    required this.community,
    required this.title,
    required Widget this.body,
  }) : children = null;

  /// The community.
  final CommunityView community;

  /// The title in the bar.
  final String title;

  /// The content, one below the other.
  final List<Widget>? children;

  /// The content of [AdminPage.custom].
  final Widget? body;

  /// As much of the name as is still legible in one line.
  static const _nameLength = 24;

  @override
  Widget build(BuildContext context) {
    final name = Text(
      cutTo(_nameLength, communityName(context, community.name)),
    );
    const banner = AccountBanner();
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
