// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/security.dart';
import '../../core_api/generated/api/updates.dart';
import '../../core_api/session.dart';
import '../../design/design.dart';
import '../../platform/push.dart';
import '../../shell/all_sent.dart';
import '../../shell/connection_watch.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/phone_notices.dart';
import '../../shell/updates_scope.dart';
import '../keys/l10n/keys_localizations.dart';
import '../keys/replace_key_page.dart';
import '../me/notifications_page.dart';
import '../me/storage_page.dart';
import '../moving/bring_over_page.dart';
import '../security/alert_page.dart';
import '../security/security_alerts.dart';
import '../updates/l10n/updates_localizations.dart';
import '../updates/update_page.dart';
import 'l10n/account_localizations.dart';
import 'read_only_page.dart';
import 'repair_page.dart';

/// The `banner` of the three tabs, and of other pages where the account
/// matters, for the one thing that counts most now: that this phone is not
/// logged in any more, that it is replacing its key, what has happened to the
/// security of the account, that the message history is damaged, that this
/// phone lacks the encryption keys, that the account is suspended, that
/// messages do not go through, that a new key waits to be put in place, what
/// a repair of the history has lost, that there is a newer version of the app,
/// or that nothing tells the user of new messages. A tap leads to what helps.
/// Nothing while all is well.
class AccountBanner extends StatelessWidget {
  const AccountBanner({
    super.key,
    this.withAlerts = true,
    this.onFirstTab = false,
  });

  /// Whether the user learns of [SecurityState.alerts] here, and of a new key
  /// that waits; the page that lists all of them says no.
  final bool withAlerts;

  /// Whether this is on the first tab, where the user also learns of a newer
  /// version, and that they do not hear of new messages while the app is
  /// closed: once is enough.
  final bool onFirstTab;

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.sessionState(),
    builder: (context, session) => CoreValue(
      stream: (core) => core.security().securityState(),
      builder: (context, security) => CoreValue(
        stream: (core) => core.auth().archiveState(),
        builder: (context, archive) => _of(context, session, security, archive),
      ),
    ),
  );

  Widget _of(
    BuildContext context,
    SessionState? session,
    SecurityState? security,
    ArchiveState? archive,
  ) {
    final texts = AccountLocalizations.of(context);
    final isSuspended = session?.isSuspended ?? false;
    final isDamaged = archive?.damaged ?? false;
    final hasLost = archive?.lost != null;
    if (session?.phase == SessionPhase.readOnly && !isSuspended) {
      // The messages are all that is left here. Logging in again comes first
      // where a repair has ended the login, whose page says so.
      if (isDamaged) return _damaged(context);
      if (hasLost && session?.reason != SessionReason.logInAgain) {
        return _repaired(context);
      }
      return _readOnly(context, session?.reason);
    }
    if (security?.keyReplacement == KeyReplacement.underWay) {
      return StatusBanner(
        key: const Key('banner.keyReplacement'),
        text: texts.accountNoticeKeyReplacement,
        onTap: () => openPage<void>(context, const ReplaceKeyPage()),
      );
    }
    final alerts = withAlerts
        ? security?.alerts ?? const <SecurityAlert>[]
        : const <SecurityAlert>[];
    // The most urgent one is the first. What is only good to know waits
    // until messages go through.
    final urgent = alerts.where((alert) => alertTone(alert) != Tone.info);
    if (urgent.firstOrNull case final alert?) return _alert(context, alert);
    // It gets worse with time, and keeps what comes from being stored.
    if (isDamaged) return _damaged(context);
    if (security?.encryption == EncryptionState.notHeld) {
      return StatusBanner(
        key: const Key('banner.notHeld'),
        text: texts.accountNoticeNotHeld,
        onTap: () => openPage<void>(context, const BringOverPage()),
      );
    }
    if (isSuspended) return _readOnly(context, session?.reason);
    // The account rests once everything is on another phone, and there is
    // nothing to wait for: the strip above all pages says what to do.
    final gap = AllSent.of(context) ? null : ConnectionWatch.gapOf(context);
    return switch (gap) {
      Connection.noNetwork => StatusBanner(
        key: const Key('banner.connection'),
        text: texts.accountNoNetwork,
      ),
      Connection.serverUnreachable => StatusBanner(
        key: const Key('banner.connection'),
        text: texts.accountServerSilent,
      ),
      Connection.wrongDate => StatusBanner(
        key: const Key('banner.connection'),
        text: texts.accountWrongDate,
      ),
      Connection.storageFull => StatusBanner(
        key: const Key('banner.connection'),
        text: texts.accountStorageFull,
        onTap: () => openPage<void>(context, const StoragePage()),
      ),
      Connection.connecting => StatusBanner(
        key: const Key('banner.connection'),
        tone: Tone.info,
        text: texts.accountConnecting,
      ),
      // Also when the server refused it while the phone went on by itself.
      _
          when withAlerts &&
              security?.keyReplacement == KeyReplacement.prepared =>
        StatusBanner(
          key: const Key('banner.newKey'),
          text: KeysLocalizations.of(context).keysReplaceWaiting,
          onTap: () => openPage<void>(context, const ReplaceKeyPage()),
        ),
      _ when hasLost => _repaired(context),
      _ => switch (alerts.firstOrNull) {
        final alert? => _alert(context, alert),
        null when onFirstTab => const _NewerVersion(orElse: _NoNotices()),
        null => const SizedBox.shrink(),
      },
    };
  }

  /// Why this phone can only read.
  static Widget _readOnly(BuildContext context, SessionReason? reason) {
    final texts = AccountLocalizations.of(context);
    return StatusBanner(
      key: const Key('banner.readOnly'),
      text: switch (reason) {
        SessionReason.loggedOut => texts.accountNoticeLoggedOut,
        SessionReason.logInAgain => texts.accountNoticeLogInAgain,
        SessionReason.accountStopped => texts.accountNoticeStopped,
        SessionReason.accountGone => texts.accountNoticeGone,
        SessionReason.accountDeleted => texts.accountNoticeDeleted,
        SessionReason.accountSuspended => texts.accountNoticeSuspended,
        SessionReason.takeoverEnded => texts.accountNoticeTakeoverEnded,
        _ => texts.accountNoticeDeviceGone,
      },
      onTap: () => openPage<void>(context, const ReadOnlyPage()),
    );
  }

  static Widget _damaged(BuildContext context) => StatusBanner(
    key: const Key('banner.damaged'),
    text: AccountLocalizations.of(context).accountNoticeDamaged,
    onTap: () => openRepair(context),
  );

  static Widget _repaired(BuildContext context) => StatusBanner(
    key: const Key('banner.repaired'),
    tone: Tone.info,
    text: AccountLocalizations.of(context).accountNoticeRepaired,
    onTap: () => openRepair(context),
  );

  static Widget _alert(BuildContext context, SecurityAlert alert) =>
      StatusBanner(
        key: const Key('banner.alert'),
        tone: alertTone(alert),
        text: alertTitle(context, alert),
        onTap: () => openPage<void>(context, AlertPage(alert: alert)),
      );
}

/// That there is a newer version of the app, unless the phone cannot have it
/// and the user can go on with this one.
class _NewerVersion extends StatelessWidget {
  const _NewerVersion({required this.orElse});

  final Widget orElse;

  @override
  Widget build(BuildContext context) => switch (UpdatesScope.of(context)) {
    null => orElse,
    final updates => ValueListenableBuilder(
      valueListenable: updates.newest,
      builder: (context, newest, _) {
        final texts = UpdatesLocalizations.of(context);
        return switch (newest) {
          null || AppUpdate(mandatory: false, needsSdk: _?) => orElse,
          AppUpdate(mandatory: true) => _strip(
            context,
            Tone.warning,
            texts.updatesStripTooOld,
          ),
          AppUpdate(:final versionName) => _strip(
            context,
            Tone.info,
            texts.updatesStrip(versionName),
          ),
        };
      },
    ),
  };

  static Widget _strip(BuildContext context, Tone tone, String text) =>
      StatusBanner(
        key: const Key('banner.update'),
        tone: tone,
        text: text,
        onTap: () => openPage<void>(context, const UpdatePage()),
      );
}

/// That neither a push service nor the app itself tells the user of new
/// messages. Nothing where they do not let the app show notifications.
class _NoNotices extends StatelessWidget {
  const _NoNotices();

  @override
  Widget build(BuildContext context) => switch (PhoneNotices.pushOf(context)) {
    null => const SizedBox.shrink(),
    final push => ValueListenableBuilder(
      valueListenable: push.problem,
      builder: (context, problem, _) => switch (problem) {
        NoticeProblem.noService ||
        NoticeProblem.serviceNotSupported => StatusBanner(
          key: const Key('banner.notices'),
          tone: Tone.info,
          text: AccountLocalizations.of(context).accountNoticeNoNotifications,
          onTap: () => openPage<void>(context, const NotificationsPage()),
        ),
        null ||
        NoticeProblem.notAllowed ||
        NoticeProblem.heldBack => const SizedBox.shrink(),
      },
    ),
  };
}
