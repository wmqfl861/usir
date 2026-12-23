// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/security.dart';
import '../../core_api/generated/api/settings.dart';
import '../../design/design.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../common/common.dart';
import '../messages/lookups.dart';
import '../messages/person_header.dart';
import 'l10n/me_localizations.dart';
import 'name_page.dart';
import 'own_avatar.dart';

/// What others see of the account: its name and its ID.
class ProfilePage extends StatelessWidget {
  const ProfilePage({super.key});

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.settings().ownProfile(),
    builder: (context, profile) => ReadOnlyValue(
      builder: (context, readOnly) => profile == null
          ? UsirPage.custom(
              title: MeLocalizations.of(context).meProfile,
              body: const PageLoading(),
            )
          : _page(context, profile, readOnly: readOnly),
    ),
  );

  Widget _page(
    BuildContext context,
    OwnProfile profile, {
    required bool readOnly,
  }) {
    final texts = MeLocalizations.of(context);
    return UsirPage(
      title: texts.meProfile,
      children: [
        PersonHeader(
          avatar: OwnAvatar(profile: profile, size: PersonHeader.avatarSize),
          name: profile.name ?? texts.meNoName,
        ),
        NameNote(
          builder: (context, note) => Section(
            footer: note,
            children: [
              SectionRow(
                key: const Key('profile.name'),
                title: texts.meName,
                value: profile.name ?? texts.meNoName,
                onTap: readOnly
                    ? null
                    : () => openPage<void>(
                        context,
                        NamePage(current: profile.name),
                      ),
              ),
            ],
          ),
        ),
        Section(
          footer: texts.meAccountIdText,
          children: [
            CopyRow(
              key: const Key('profile.id'),
              title: texts.meAccountId,
              value: profile.userId,
            ),
          ],
        ),
      ],
    );
  }
}

/// Builds on who sees the name of the account. A key identity stands for
/// nobody until the user wants it to, so that it gets another note.
class NameNote extends StatelessWidget {
  const NameNote({super.key, required this.builder});

  /// Builds on the note.
  final Widget Function(BuildContext context, String note) builder;

  @override
  Widget build(BuildContext context) => CoreValue<SecurityState>(
    stream: (core) => core.security().securityState(),
    builder: (context, security) {
      final texts = MeLocalizations.of(context);
      return builder(
        context,
        security?.keyIdentity ?? false
            ? texts.meNameKeyIdentity
            : texts.meNameWho,
      );
    },
  );
}
