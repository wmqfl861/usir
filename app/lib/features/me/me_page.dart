// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/security.dart';
import '../../core_api/session.dart';
import '../../design/design.dart';
import '../../platform/push.dart';
import '../../platform/updates.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/phone_notices.dart';
import '../../shell/updates_scope.dart';
import '../../shell/website.dart';
import '../account/account_banner.dart';
import '../account/l10n/account_localizations.dart';
import '../account/read_only_page.dart';
import '../backup/backup_page.dart';
import '../backup/l10n/backup_localizations.dart';
import '../common/common.dart';
import '../reports/handed_in_reports_page.dart';
import '../reports/l10n/reports_localizations.dart';
import '../security/account_and_backup_page.dart';
import '../security/app_lock_switch.dart';
import '../security/delete_account_page.dart';
import '../security/devices_page.dart';
import '../security/l10n/security_localizations.dart';
import '../security/log_out_page.dart';
import '../security/remove_account_page.dart';
import '../updates/l10n/updates_localizations.dart';
import '../updates/update_page.dart';
import 'about_page.dart';
import 'l10n/me_localizations.dart';
import 'language_page.dart';
import 'notifications_page.dart';
import 'own_announcements_page.dart';
import 'own_avatar.dart';
import 'own_code_page.dart';
import 'own_server_page.dart';
import 'privacy_page.dart';
import 'profile_page.dart';
import 'storage_page.dart';

/// The Me tab: the account, the settings, and the server.
class MePage extends StatelessWidget {
  const MePage({super.key});

  @override
  Widget build(BuildContext context) {
    final texts = MeLocalizations.of(context);
    final accountTexts = AccountLocalizations.of(context);
    final securityTexts = SecurityLocalizations.of(context);
    return LoggedInValue(
      builder: (context, loggedIn) => UsirPage(
        title: texts.meTitle,
        banner: const AccountBanner(),
        children: [
          Section(
            children: [
              const _ProfileRow(),
              SectionRow(
                key: const Key('me.code'),
                leading: const Icon(Icons.qr_code_2),
                title: texts.meCode,
                onTap: () => openPage<void>(context, const OwnCodePage()),
              ),
              _AccountRow(loggedIn: loggedIn),
              SectionRow(
                key: const Key('me.backup'),
                leading: const Icon(Icons.drive_file_move_outlined),
                title: BackupLocalizations.of(context).backupTitle,
                onTap: () => openPage<void>(context, const BackupPage()),
              ),
              if (loggedIn)
                SectionRow(
                  key: const Key('me.devices'),
                  leading: const Icon(Icons.devices_outlined),
                  title: securityTexts.securityDevices,
                  onTap: () => openPage<void>(context, const DevicesPage()),
                ),
            ],
          ),
          CoreValue(
            stream: (core) => core.settings().settings(),
            builder: (context, settings) => Section(
              title: texts.meSettings,
              children: [
                SectionRow(
                  key: const Key('me.privacy'),
                  leading: const Icon(Icons.privacy_tip_outlined),
                  title: texts.mePrivacy,
                  onTap: () => openPage<void>(context, const PrivacyPage()),
                ),
                const _NotificationsRow(),
                SectionRow(
                  key: const Key('me.language'),
                  leading: const Icon(Icons.language),
                  title: texts.meLanguage,
                  value: settings == null
                      ? null
                      : languageName(texts, settings.language),
                  onTap: () => openPage<void>(context, const LanguagePage()),
                ),
                SectionRow(
                  key: const Key('me.storage'),
                  leading: const Icon(Icons.sd_storage_outlined),
                  title: texts.meStorage,
                  onTap: () => openPage<void>(context, const StoragePage()),
                ),
                AppLockSwitch(
                  key: const Key('me.appLock'),
                  value: settings?.appLock,
                ),
              ],
            ),
          ),
          CoreValue(
            stream: (core) => core.settings().server(),
            builder: (context, server) => Section(
              title: accountTexts.accountServer,
              children: [
                SectionRow(
                  key: const Key('me.server'),
                  leading: const Icon(Icons.dns_outlined),
                  title: texts.meServer,
                  onTap: () => openPage<void>(context, const OwnServerPage()),
                ),
                SectionRow(
                  key: const Key('me.announcements'),
                  leading: const Icon(Icons.campaign_outlined),
                  title: accountTexts.accountAnnouncements,
                  trailing: _unread(texts, server),
                  onTap: () =>
                      openPage<void>(context, const OwnAnnouncementsPage()),
                ),
                // Only the server knows what came of them.
                if (loggedIn)
                  SectionRow(
                    key: const Key('me.reports'),
                    leading: const Icon(Icons.flag_outlined),
                    title: ReportsLocalizations.of(context).reportsOperators,
                    onTap: () =>
                        openPage<void>(context, const HandedInReportsPage()),
                  ),
              ],
            ),
          ),
          Section(
            children: [
              SectionRow(
                key: const Key('me.help'),
                leading: const Icon(Icons.help_outline),
                title: accountTexts.accountHelp,
                onTap: () => openWebsite(context, WebsitePage.help),
              ),
              SectionRow(
                key: const Key('me.rules'),
                leading: const Icon(Icons.gavel_outlined),
                title: accountTexts.accountRules,
                onTap: () => openWebsite(context, WebsitePage.rules),
              ),
              SectionRow(
                key: const Key('me.privacyNotice'),
                leading: const Icon(Icons.policy_outlined),
                title: accountTexts.accountPrivacy,
                onTap: () => openWebsite(context, WebsitePage.privacy),
              ),
              if (UpdatesScope.of(context) case final updates?)
                _UpdatesRow(updates: updates),
              SectionRow(
                key: const Key('me.about'),
                leading: const Icon(Icons.info_outline),
                title: texts.meAbout,
                onTap: () => openPage<void>(context, const AboutPage()),
              ),
            ],
          ),
          const _LoginSection(),
        ],
      ),
    );
  }

  /// How many announcements of [server] the user has not seen.
  static Widget? _unread(MeLocalizations texts, ServerInfo? server) {
    final count =
        server?.announcements
            .where((announcement) => announcement.unread)
            .length ??
        0;
    if (count == 0) return null;
    return CountBadge(
      count: count,
      semanticLabel: texts.meUnreadAnnouncements(count),
    );
  }
}

/// The ways out of the account, or without a login the one back into it.
class _LoginSection extends StatelessWidget {
  const _LoginSection();

  @override
  Widget build(BuildContext context) {
    final texts = SecurityLocalizations.of(context);
    return CoreValue(
      stream: (core) => core.sessionState(),
      builder: (context, session) => Section(
        children: [
          // Deleting the account takes a login. The website does it, too.
          if (session != null && !session.isLoggedIn) ...[
            if (canLogInAgain(session.reason))
              SectionRow(
                key: const Key('me.logIn'),
                leading: const Icon(Icons.login),
                title: AccountLocalizations.of(context).accountLogInAgain,
                onTap: () => openPage<void>(context, const ReadOnlyPage()),
              ),
            SectionRow(
              key: const Key('me.remove'),
              leading: const Icon(Icons.delete_outline),
              title: texts.securityRemoveAccount,
              onTap: () => openPage<void>(context, const RemoveAccountPage()),
            ),
          ] else ...[
            SectionRow(
              key: const Key('me.logOut'),
              leading: const Icon(Icons.logout),
              title: texts.securityLogOut,
              onTap: () => openPage<void>(context, const LogOutPage()),
            ),
            SectionRow(
              key: const Key('me.delete'),
              leading: const Icon(Icons.person_off_outlined),
              title: texts.securityDelete,
              onTap: () => openPage<void>(context, const DeleteAccountPage()),
            ),
          ],
        ],
      ),
    );
  }
}

/// How the account logs in and what brings it back, and whether the latter
/// is missing.
class _AccountRow extends StatelessWidget {
  const _AccountRow({required this.loggedIn});

  final bool loggedIn;

  @override
  Widget build(BuildContext context) {
    final texts = SecurityLocalizations.of(context);
    return CoreValue(
      stream: (core) => core.security().securityState(),
      builder: (context, security) => SectionRow(
        key: const Key('me.account'),
        leading: const Icon(Icons.manage_accounts_outlined),
        title: texts.securityAccount,
        value: loggedIn && security?.recovery == RecoveryState.missing
            ? texts.securityRecoveryMissing
            : null,
        onTap: () => openPage<void>(context, const AccountAndBackupPage()),
      ),
    );
  }
}

/// What notifications show and how they come, and whether they do not.
class _NotificationsRow extends StatelessWidget {
  const _NotificationsRow();

  @override
  Widget build(BuildContext context) => switch (PhoneNotices.pushOf(context)) {
    null => _row(context, null),
    final push => ValueListenableBuilder(
      valueListenable: push.problem,
      builder: (context, problem, _) => _row(context, problem),
    ),
  };

  static Widget _row(BuildContext context, NoticeProblem? problem) {
    final texts = MeLocalizations.of(context);
    return SectionRow(
      key: const Key('me.notifications'),
      leading: const Icon(Icons.notifications_outlined),
      title: texts.meNotifications,
      value: switch (problem) {
        null => null,
        NoticeProblem.heldBack => texts.meNoticesLate,
        NoticeProblem.notAllowed ||
        NoticeProblem.noService ||
        NoticeProblem.serviceNotSupported => texts.meNoticesMissing,
      },
      onTap: () => openPage<void>(context, const NotificationsPage()),
    );
  }
}

/// Whether there is a newer version of the app.
class _UpdatesRow extends StatelessWidget {
  const _UpdatesRow({required this.updates});

  final AppUpdates updates;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: updates.newest,
    builder: (context, newest, _) {
      final texts = UpdatesLocalizations.of(context);
      return SectionRow(
        key: const Key('me.updates'),
        leading: const Icon(Icons.system_update_outlined),
        title: texts.updatesTitle,
        value: newest == null ? null : texts.updatesNewShort,
        onTap: () => openPage<void>(context, const UpdatePage()),
      );
    },
  );
}

/// The account, which opens its profile.
class _ProfileRow extends StatelessWidget {
  const _ProfileRow();

  static const double _avatarSize = 56;

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.settings().ownProfile(),
    builder: (context, profile) {
      // As high as the row will be.
      if (profile == null) return const SizedBox(height: _avatarSize + 24);
      final texts = MeLocalizations.of(context);
      return SectionRow(
        key: const Key('me.profile'),
        leading: OwnAvatar(profile: profile, size: _avatarSize),
        title: profile.name ?? texts.meNoName,
        subtitle: texts.meOnServer(serverOfAccount(profile.userId)),
        onTap: () => openPage<void>(context, const ProfilePage()),
      );
    },
  );
}
