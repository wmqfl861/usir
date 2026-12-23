// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../shell/app_lock.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../account/login_texts.dart';
import '../keys/account_backup.dart';
import '../keys/key_file_check_page.dart';
import '../keys/key_file_page.dart';
import '../keys/key_words_check_page.dart';
import '../keys/l10n/keys_localizations.dart';
import '../messages/l10n/messages_localizations.dart';
import '../recovery/recovery_page.dart';
import 'l10n/security_localizations.dart';
import 'login_guard_page.dart';
import 'login_guard_value.dart';

/// How the account logs in, what keeps others from doing so, and what brings
/// the account back when the phone is lost.
class AccountAndBackupPage extends StatelessWidget {
  const AccountAndBackupPage({super.key});

  @override
  Widget build(BuildContext context) => ReadOnlyValue(
    builder: (context, readOnly) => CoreValue(
      stream: (core) => core.security().securityState(),
      builder: (context, security) => LoginGuardValue(
        builder: (context, login) => UsirPage(
          title: SecurityLocalizations.of(context).securityAccount,
          banner: readOnly
              ? StatusBanner(
                  text: MessagesLocalizations.of(context).messagesReadOnly,
                )
              : null,
          children: [
            ?LoginGuardWarning.of(login),
            if (login.login case final identity?)
              _LoginSection(
                identity: identity,
                state: login,
                readOnly: readOnly,
              ),
            // Without a login there is nothing to bring back, and the key of
            // a key identity has left the phone.
            if (!readOnly && security != null)
              ...security.keyIdentity
                  ? [const _IdentityBackupSection()]
                  : _recovery(context, security),
          ],
        ),
      ),
    ),
  );

  static List<Widget> _recovery(BuildContext context, SecurityState security) {
    final texts = SecurityLocalizations.of(context);
    final has = security.recovery;
    void open() => openPage<void>(context, ChangeRecoveryPage(has: has));
    final isHeld = security.encryption != EncryptionState.notHeld;
    return [
      if (isHeld && has == RecoveryState.missing)
        NoticeCard(
          tone: Tone.warning,
          title: texts.securityRecoveryMissing,
          text: texts.securityRecoveryMissingText,
          actions: [
            UsirButton(
              key: const Key('account.setUpRecovery'),
              label: texts.securityRecoverySetUp,
              rank: ButtonRank.plain,
              expand: false,
              onPressed: open,
            ),
          ],
        ),
      Section(
        title: texts.securityLostPhone,
        footer: isHeld
            ? texts.securityLostPhoneText
            : texts.securityRecoveryNotHeld,
        children: [
          SectionRow(
            key: const Key('account.recovery'),
            title: has == RecoveryState.password
                ? texts.securityRecoveryPassword
                : texts.securityRecoveryKey,
            value: switch (has) {
              RecoveryState.key ||
              RecoveryState.password => texts.securityIsSet,
              RecoveryState.missing => texts.securityNotSet,
              RecoveryState.unknown || RecoveryState.identityBackup => null,
            },
            onTap: isHeld && has != RecoveryState.unknown ? open : null,
          ),
        ],
      ),
    ];
  }
}

/// How the account logs in, and its login passphrase if it can have one.
class _LoginSection extends StatelessWidget {
  const _LoginSection({
    required this.identity,
    required this.state,
    required this.readOnly,
  });

  final LoginIdentity identity;
  final LoginGuardState state;
  final bool readOnly;

  @override
  Widget build(BuildContext context) {
    final texts = SecurityLocalizations.of(context);
    final (method, account) = switch (identity) {
      LoginIdentity_Email(:final address) => (LoginMethod.email, address),
      LoginIdentity_Phone(:final number) => (LoginMethod.phone, number),
      LoginIdentity_Google(:final email) => (LoginMethod.google, email),
      LoginIdentity_Apple(:final email) => (LoginMethod.apple, email),
      LoginIdentity_Key() => (LoginMethod.key, texts.securityLoginKey),
    };
    final hasCodes = method == LoginMethod.email || method == LoginMethod.phone;
    final guard = state.guard;
    return Section(
      title: texts.securityLogin,
      children: [
        SectionRow(title: loginMethodName(context, method), subtitle: account),
        // The server tells nothing about it once the account can only be read.
        if (hasCodes && !readOnly && (guard?.available ?? true))
          SectionRow(
            key: const Key('account.guard'),
            title: texts.securityGuard,
            value: switch (guard?.enabled) {
              null => null,
              true => texts.securityIsSet,
              false => texts.securityNotSet,
            },
            onTap: () async {
              await openPage<void>(context, const LoginGuardPage());
              await state.reload();
            },
          ),
      ],
    );
  }
}

/// The 12 words and the key files of a key identity.
class _IdentityBackupSection extends StatelessWidget {
  const _IdentityBackupSection();

  static Future<void> _saveFile(BuildContext context) async {
    final job = accountKeyFile(CoreScope.of(context).security());
    final isOwner = await confirmOwner(
      context,
      reason: KeysLocalizations.of(context).keysFileAnother,
    );
    if (!isOwner || !context.mounted) return;
    await openPage<void>(context, KeyFilePage(job: job));
  }

  @override
  Widget build(BuildContext context) {
    final texts = SecurityLocalizations.of(context);
    final keyTexts = KeysLocalizations.of(context);
    return Section(
      title: texts.securityIdentityBackup,
      footer: texts.securityIdentityBackupText,
      children: [
        SectionRow(
          key: const Key('account.checkWords'),
          title: keyTexts.keysCheckWordsHeading,
          onTap: () => openPage<void>(context, const KeyWordsCheckPage()),
        ),
        SectionRow(
          key: const Key('account.checkFile'),
          title: keyTexts.keysFileCheckHeading,
          onTap: () => openPage<void>(
            context,
            KeyFileCheckPage(
              job: accountKeyFile(CoreScope.of(context).security()),
              isNew: false,
            ),
          ),
        ),
        SectionRow(
          key: const Key('account.saveFile'),
          title: keyTexts.keysFileAnother,
          onTap: () => _saveFile(context),
        ),
      ],
    );
  }
}
