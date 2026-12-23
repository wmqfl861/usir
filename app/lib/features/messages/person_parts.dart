// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../common/common.dart';
import 'identity_panel.dart';
import 'l10n/messages_localizations.dart';

/// Which account a link or a QR code names, at the top of the page that it
/// opens.
class PersonHead extends StatelessWidget {
  const PersonHead({super.key, required this.target, this.name});

  /// What the core library made of the link.
  final LinkTarget_User target;

  /// What the user knows them by.
  final String? name;

  @override
  Widget build(BuildContext context) {
    final texts = MessagesLocalizations.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: Gaps.xl,
      children: [
        ProfileHeader(
          avatar: Avatar(
            id: target.userId,
            name: name,
            size: ProfileHeader.avatarSize,
          ),
          name: nameLine(name),
        ),
        Section(
          children: [
            CopyRow(title: texts.messagesAccountId, value: target.userId),
            SectionRow(
              title: texts.messagesPersonServer,
              value: target.serverName,
            ),
          ],
        ),
      ],
    );
  }
}

/// What this phone finds out about the identity of whom a link names, with
/// what the link says about it. Where asking for it needs the user's word,
/// it waits for that.
class LinkedIdentity extends StatefulWidget {
  const LinkedIdentity({
    super.key,
    required this.link,
    required this.target,
    this.name,
    required this.below,
  });

  /// The link, or the content of the QR code.
  final String link;

  /// What the core library made of it.
  final LinkTarget_User target;

  /// What the user knows them by.
  final String? name;

  /// Builds what the user can do with the account, below what there is to
  /// say about its identity.
  final Widget? Function(BuildContext context, ContactIdentity identity) below;

  @override
  State<LinkedIdentity> createState() => _LinkedIdentityState();
}

class _LinkedIdentityState extends State<LinkedIdentity> {
  /// Whether the user agreed that the app asks the server of the account,
  /// where that needs their word.
  late bool _agreed = !widget.target.askFirst;

  @override
  Widget build(BuildContext context) {
    if (_agreed) {
      return IdentityPanel(
        contact: ContactRef.user(userId: widget.target.userId),
        name: widget.name,
        link: widget.link,
        below: widget.below,
      );
    }
    final texts = MessagesLocalizations.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: Gaps.xl,
      children: [
        NoticeCard(
          title: texts.messagesPersonAsk,
          text: texts.messagesPersonAskText(widget.target.serverName),
        ),
        UsirButton(
          key: const Key('person.goOn'),
          label: texts.messagesPersonGoOn,
          onPressed: () => setState(() => _agreed = true),
        ),
      ],
    );
  }
}
