// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/error.dart';
import '../../core_api/generated/api/security.dart';
import '../../core_api/generated/api/settings.dart';
import '../../design/design.dart';
import '../../generated/usir_error_codes.g.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import '../pictures/square_picture.dart';
import 'l10n/me_localizations.dart';
import 'name_page.dart';
import 'own_avatar.dart';

/// What others see of the account: its picture, its name and its ID.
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
        ProfileHeader(
          avatar: OwnAvatar(profile: profile, size: ProfileHeader.avatarSize),
          name: profile.name ?? texts.meNoName,
        ),
        NameNote(
          builder: (context, note) => Section(
            footer: note,
            children: [
              _PictureRow(
                hasPicture: profile.avatar != null,
                readOnly: readOnly,
              ),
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

/// The row that changes the picture of the account, or takes it away.
class _PictureRow extends StatefulWidget {
  const _PictureRow({required this.hasPicture, required this.readOnly});

  final bool hasPicture;
  final bool readOnly;

  @override
  State<_PictureRow> createState() => _PictureRowState();
}

enum _Change { choose, remove }

class _PictureRowState extends State<_PictureRow> {
  final _remove = UserAction();

  @override
  void dispose() {
    _remove.dispose();
    super.dispose();
  }

  Future<void> _onTap() async {
    _remove.clear();
    final texts = MeLocalizations.of(context);
    final change = widget.hasPicture
        ? await choose(
            context,
            choices: [
              Choice(
                value: _Change.choose,
                label: texts.mePictureNew,
                icon: Icons.photo_outlined,
              ),
              Choice(
                value: _Change.remove,
                label: texts.mePictureRemove,
                icon: Icons.delete_outline,
                danger: true,
              ),
            ],
          )
        : _Change.choose;
    if (!mounted) return;
    final settings = CoreScope.of(context).settings();
    switch (change) {
      case _Change.choose:
        final system = SystemScope.of(context);
        await chooseSquarePicture(
          context,
          kind: AvatarKind.person,
          onUse: (file) async {
            final path = await system.writeFile(file);
            try {
              await settings.setAvatar(path: path);
            } finally {
              await system.deleteFile(path);
            }
          },
          describe: _describe,
        );
      case _Change.remove:
        await _remove.run(settings.setAvatar);
      case null:
        break;
    }
  }

  static String? _describe(BuildContext context, UsirError error) {
    final texts = MeLocalizations.of(context);
    return switch (error.code) {
      UsirErrorCodes.mediaQuotaExceeded => texts.mePictureQuota,
      _pictureUnsupported => texts.mePictureUnsupported,
      _ => null,
    };
  }

  @override
  Widget build(BuildContext context) {
    final texts = MeLocalizations.of(context);
    return ListenableBuilder(
      listenable: _remove,
      builder: (context, _) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          SectionRow(
            key: const Key('profile.picture'),
            title: texts.mePicture,
            value: widget.hasPicture ? null : texts.meNoPicture,
            onTap: widget.readOnly || _remove.running ? null : _onTap,
          ),
          if (_remove.error case final error?)
            Padding(
              padding: const EdgeInsets.fromLTRB(Gaps.l, 0, Gaps.l, Gaps.m),
              child: ErrorNotice(error: error),
            ),
        ],
      ),
    );
  }
}

/// The core library cannot read the picture.
const _pictureUnsupported = 'USIR_SETTINGS_PICTURE_UNSUPPORTED';

/// Builds on who sees the name and the picture of the account. A key identity
/// stands for nobody until the user wants it to, so that it gets another note.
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
