// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../account/account_banner.dart';
import '../common/common.dart';
import '../scan/l10n/scan_localizations.dart';
import '../scan/scan_page.dart';
import 'l10n/me_localizations.dart';
import 'own_avatar.dart';

/// The QR code of the account, for others to scan, and its link to copy.
///
/// Others verify the account in person by scanning the code, so it goes
/// away at once when the key or the identity in it may be somebody else's
/// ([OwnLink.showQrCode]), and the page says why. The link stays: opening
/// it verifies nothing.
class OwnCodePage extends StatelessWidget {
  const OwnCodePage({super.key});

  @override
  Widget build(BuildContext context) => CoreValue<OwnLink>(
    stream: (core) => core.security().ownLink(),
    builder: (context, own) => CoreValue<SecurityState>(
      stream: (core) => core.security().securityState(),
      builder: (context, security) {
        final texts = MeLocalizations.of(context);
        if (own == null || security == null) {
          return UsirPage.custom(
            title: texts.meCode,
            body: const PageLoading(),
          );
        }
        final link = own.link;
        return UsirPage(
          title: texts.meCode,
          // It leads to what brings the code back.
          banner: const AccountBanner(),
          actions: [
            IconButton(
              key: const Key('code.scan'),
              tooltip: ScanLocalizations.of(context).scanTitle,
              icon: const Icon(Icons.qr_code_scanner),
              onPressed: () => replacePage<void>(context, const ScanPage()),
            ),
          ],
          children: [
            Section(
              children: [
                Padding(
                  padding: const EdgeInsets.all(Gaps.xl),
                  child: Column(
                    spacing: Gaps.l,
                    children: [
                      const _Owner(),
                      if (link != null && own.showQrCode)
                        _Code(link)
                      else
                        _NoCode(_whyNoCode(texts, own, security)),
                    ],
                  ),
                ),
              ],
            ),
            if (link != null)
              Column(
                spacing: Gaps.s,
                children: [
                  UsirButton(
                    key: const Key('code.copy'),
                    label: texts.meCodeCopy,
                    icon: Icons.link,
                    rank: ButtonRank.secondary,
                    onPressed: () => copyText(context, link),
                  ),
                  Text(
                    texts.meCodeLink,
                    textAlign: TextAlign.center,
                    style: _muted(context),
                  ),
                ],
              ),
          ],
        );
      },
    ),
  );

  static String _whyNoCode(
    MeLocalizations texts,
    OwnLink own,
    SecurityState security,
  ) {
    final SecurityState(:encryption, :keyReplacement, :alerts) = security;
    return switch (encryption) {
      EncryptionState.unknown ||
      EncryptionState.settingUp => texts.meCodeNotReady,
      EncryptionState.notHeld => texts.meCodeNotHeld,
      EncryptionState.ready when keyReplacement == KeyReplacement.underWay =>
        texts.meCodeUnderWay,
      EncryptionState.ready when alerts.contains(SecurityAlert.keyLeaked) =>
        texts.meCodeLeaked,
      EncryptionState.ready
          when alerts.contains(SecurityAlert.identityReplaced) =>
        texts.meCodeReplaced,
      EncryptionState.ready when own.link == null => texts.meCodeUnreadable,
      // The core library sees to it on its own.
      EncryptionState.ready => texts.meCodeRenewing,
    };
  }
}

TextStyle _muted(BuildContext context) =>
    Theme.of(context).textTheme.bodyMedium!
        .copyWith(color: UsirColors.of(context).muted);

/// Whose code it is, so that nobody shows the one of another account.
class _Owner extends StatelessWidget {
  const _Owner();

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.settings().ownProfile(),
    builder: (context, profile) {
      if (profile == null) return const SizedBox(height: 48);
      final texts = MeLocalizations.of(context);
      return MergeSemantics(
        child: Row(
          spacing: Gaps.m,
          children: [
            OwnAvatar(profile: profile, size: 48),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    profile.name ?? texts.meNoName,
                    style: Theme.of(context).textTheme.titleMedium,
                  ),
                  Text(
                    texts.meOnServer(serverOfAccount(profile.userId)),
                    style: _muted(context),
                  ),
                ],
              ),
            ),
          ],
        ),
      );
    },
  );
}

class _Code extends StatelessWidget {
  const _Code(this.link);

  final String link;

  @override
  Widget build(BuildContext context) {
    final texts = MeLocalizations.of(context);
    return Column(
      spacing: Gaps.l,
      children: [
        QrCodeImage(
          key: const Key('code.image'),
          data: link,
          semanticLabel: texts.meCode,
        ),
        Text(
          texts.meCodeHint,
          textAlign: TextAlign.center,
          style: _muted(context),
        ),
      ],
    );
  }
}

/// Stands where the code would, with the reason why it is not there.
class _NoCode extends StatelessWidget {
  const _NoCode(this.why);

  final String why;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(vertical: Gaps.xxl),
    child: Column(
      spacing: Gaps.l,
      children: [
        Icon(Icons.qr_code_2, size: 64, color: UsirColors.of(context).outline),
        Text(
          why,
          textAlign: TextAlign.center,
          style: Theme.of(context).textTheme.bodyLarge,
        ),
      ],
    ),
  );
}
