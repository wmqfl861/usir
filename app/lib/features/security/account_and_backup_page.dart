// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/security.dart';
import '../../core_api/session.dart';
import '../../design/design.dart';
import '../../shell/app_lock.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../account/account_banner.dart';
import '../account/login_texts.dart';
import '../keys/account_backup.dart';
import '../keys/key_file_check_page.dart';
import '../keys/key_file_page.dart';
import '../keys/key_words_check_page.dart';
import '../keys/l10n/keys_localizations.dart';
import '../keys/replace_key_page.dart';
import '../recovery/l10n/recovery_localizations.dart';
import '../recovery/recovery_page.dart';
import '../recovery/reset_identity_page.dart';
import 'alert_page.dart';
import 'l10n/security_localizations.dart';
import 'login_guard_page.dart';
import 'login_guard_value.dart';
import 'security_alerts.dart';

/// How the account logs in, what keeps others from doing so, and what brings
/// the account back when the phone is lost.
class AccountAndBackupPage extends StatelessWidget {
  const AccountAndBackupPage({super.key});

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.sessionState(),
    builder: (context, session) => CoreValue(
      stream: (core) => core.security().securityState(),
      builder: (context, security) => LoginGuardValue(
        builder: (context, login) => _page(context, session, security, login),
      ),
    ),
  );

  static Widget _page(
    BuildContext context,
    SessionState? session,
    SecurityState? security,
    LoginGuardState login,
  ) {
    final loggedIn = session?.isLoggedIn ?? true;
    return UsirPage(
      title: SecurityLocalizations.of(context).securityAccount,
      banner: const AccountBanner(withAlerts: false),
      children: [
        if (security != null && _alertsOf(security).isNotEmpty)
          _AlertSection(_alertsOf(security)),
        ?LoginGuardWarning.of(login),
        if (login.login case final identity?)
          _LoginSection(identity: identity, state: login, loggedIn: loggedIn),
        // Without a login there is nothing to bring back, and the key of a key
        // identity has left the phone.
        if (loggedIn && security != null) ...[
          if (security.encryption == EncryptionState.settingUp)
            _SettingUpNotice(
              // A new account is not reminded before it has its keys.
              isAgain: security.alerts.contains(SecurityAlert.recoveryMissing),
            ),
          ...security.keyIdentity
              ? [
                  _IdentityBackupSection(
                    canSave: !security.alerts.contains(
                      SecurityAlert.keyUnreadable,
                    ),
                  ),
                  if (!(session?.isSuspended ?? false))
                    _ReplaceKeySection(security.keyReplacement),
                ]
              : _recovery(context, security),
        ],
      ],
    );
  }

  /// Those that this page does not speak of further down.
  static List<SecurityAlert> _alertsOf(SecurityState security) => [
    for (final alert in security.alerts)
      if (alert != SecurityAlert.recoveryMissing) alert,
  ];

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
      Section(
        children: [
          SectionRow(
            key: const Key('account.reset'),
            title: RecoveryLocalizations.of(context).recoveryReset,
            subtitle: RecoveryLocalizations.of(context).recoveryResetRowText,
            onTap: () => openPage<void>(context, const ResetIdentityPage()),
          ),
        ],
      ),
    ];
  }
}

/// Says that the core library is at the encryption keys on its own.
class _SettingUpNotice extends StatelessWidget {
  const _SettingUpNotice({required this.isAgain});

  /// Whether the user has set the encryption up anew, and that was
  /// interrupted: what they had before may still open the old keys.
  final bool isAgain;

  @override
  Widget build(BuildContext context) {
    final texts = SecurityLocalizations.of(context);
    return NoticeCard(
      title: texts.securitySettingUp,
      text: isAgain
          ? texts.securitySettingUpAgainText
          : texts.securitySettingUpText,
    );
  }
}

/// What has happened to the security of the account.
class _AlertSection extends StatelessWidget {
  const _AlertSection(this.alerts);

  final List<SecurityAlert> alerts;

  @override
  Widget build(BuildContext context) => Section(
    title: SecurityLocalizations.of(context).securityAlerts,
    children: [
      for (final alert in alerts)
        SectionRow(
          key: Key('alert.${alert.name}'),
          leading: Icon(
            alertTone(alert).icon,
            color: alertTone(alert).ink(UsirColors.of(context)),
          ),
          title: alertTitle(context, alert),
          onTap: () => openPage<void>(context, AlertPage(alert: alert)),
        ),
    ],
  );
}

/// How the account logs in, and its login passphrase if it can have one.
class _LoginSection extends StatelessWidget {
  const _LoginSection({
    required this.identity,
    required this.state,
    required this.loggedIn,
  });

  final LoginIdentity identity;
  final LoginGuardState state;
  final bool loggedIn;

  @override
  Widget build(BuildContext context) {
    final texts = SecurityLocalizations.of(context);
    final (method, account) = loginOf(identity);
    final hasCodes = method == LoginMethod.email || method == LoginMethod.phone;
    final guard = state.guard;
    return Section(
      title: texts.securityLogin,
      children: [
        SectionRow(
          title: loginMethodName(context, method),
          subtitle: method == LoginMethod.key
              ? texts.securityLoginKey
              : account,
        ),
        // The server tells nothing about it without a login.
        if (hasCodes && loggedIn && (guard?.available ?? true))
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
  const _IdentityBackupSection({required this.canSave});

  /// Whether this phone can read the key, which goes into a new key file.
  final bool canSave;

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
          onTap: () =>
              openPage<void>(context, KeyWordsCheckPage(canSave: canSave)),
        ),
        SectionRow(
          key: const Key('account.checkFile'),
          title: keyTexts.keysFileCheckHeading,
          onTap: () => openPage<void>(
            context,
            KeyFileCheckPage(
              job: accountKeyFile(CoreScope.of(context).security()),
              isNew: false,
              canSave: canSave,
            ),
          ),
        ),
        if (canSave)
          SectionRow(
            key: const Key('account.saveFile'),
            title: keyTexts.keysFileAnother,
            onTap: () => _saveFile(context),
          ),
      ],
    );
  }
}

/// The way to a new key for a key identity, and how far one has come.
class _ReplaceKeySection extends StatelessWidget {
  const _ReplaceKeySection(this.now);

  final KeyReplacement now;

  @override
  Widget build(BuildContext context) {
    final texts = KeysLocalizations.of(context);
    return Section(
      children: [
        SectionRow(
          key: const Key('account.replaceKey'),
          title: texts.keysReplace,
          subtitle: texts.keysReplaceRowText,
          value: switch (now) {
            KeyReplacement.none => null,
            KeyReplacement.prepared => texts.keysReplaceRowWaiting,
            KeyReplacement.underWay => texts.keysReplaceRowHalf,
          },
          onTap: () => openPage<void>(context, const ReplaceKeyPage()),
        ),
      ],
    );
  }
}
