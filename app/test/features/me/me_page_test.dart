// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/account/read_only_page.dart';
import 'package:usir_app/features/backup/backup_page.dart';
import 'package:usir_app/features/me/about_page.dart';
import 'package:usir_app/features/me/language_page.dart';
import 'package:usir_app/features/me/me_page.dart';
import 'package:usir_app/features/me/notifications_page.dart';
import 'package:usir_app/features/me/own_announcements_page.dart';
import 'package:usir_app/features/me/own_code_page.dart';
import 'package:usir_app/features/me/own_server_page.dart';
import 'package:usir_app/features/me/privacy_page.dart';
import 'package:usir_app/features/me/profile_page.dart';
import 'package:usir_app/features/me/storage_page.dart';
import 'package:usir_app/features/reports/handed_in_reports_page.dart';
import 'package:usir_app/features/security/account_and_backup_page.dart';
import 'package:usir_app/features/security/delete_account_page.dart';
import 'package:usir_app/features/security/devices_page.dart';
import 'package:usir_app/features/security/log_out_page.dart';
import 'package:usir_app/features/updates/update_page.dart';
import 'package:usir_app/generated/usir_constants.g.dart';
import 'package:usir_app/platform/push.dart';

import '../../support/fake_push.dart';
import '../../support/fake_system.dart';
import '../../support/fake_updates.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import 'pages.dart';

void main() {
  setUpGoldens();

  pageGolden('me', opened: false, core: demoCore, page: () => const MePage());

  pageGolden('about', core: demoCore, page: () => const AboutPage());

  testWidgets('every row opens its page', (tester) async {
    await showOn(tester, demoPhone(), const MePage());
    for (final (row, page) in [
      ('me.profile', ProfilePage),
      ('me.code', OwnCodePage),
      ('me.account', AccountAndBackupPage),
      ('me.backup', BackupPage),
      ('me.devices', DevicesPage),
      ('me.privacy', PrivacyPage),
      ('me.notifications', NotificationsPage),
      ('me.language', LanguagePage),
      ('me.storage', StoragePage),
      ('me.server', OwnServerPage),
      ('me.announcements', OwnAnnouncementsPage),
      ('me.reports', HandedInReportsPage),
      ('me.about', AboutPage),
      ('me.logOut', LogOutPage),
      ('me.delete', DeleteAccountPage),
    ]) {
      await tapOn(tester, key(row));
      expect(find.byType(page), findsOneWidget, reason: row);
      await goBack(tester);
      expect(find.byType(page), findsNothing, reason: row);
    }
  });

  testWidgets('help, the rules and the privacy policy open in the browser', (
    tester,
  ) async {
    await showOn(tester, demoPhone(), const MePage());
    await tapOn(tester, key('me.help'));
    await tapOn(tester, key('me.rules'));
    await tapOn(tester, key('me.privacyNotice'));
    expect(systemOf(tester).opened, [
      'https://${UsirConstants.websiteDomain}/help',
      'https://${UsirConstants.websiteDomain}/rules',
      'https://${UsirConstants.websiteDomain}/privacy',
    ]);
  });

  testWidgets('counts the new announcements until the user has seen them', (
    tester,
  ) async {
    final phone = demoPhone();
    await showOn(tester, phone, const MePage());
    final badge = find.descendant(
      of: key('me.announcements'),
      matching: find.byType(CountBadge),
    );
    await tester.scrollUntilVisible(key('me.announcements'), 100);
    expect(tester.widget<CountBadge>(badge).count, 1);

    await tapOn(tester, key('me.announcements'));
    expect(find.text('周六凌晨升级服务器'), findsOneWidget);
    await goBack(tester);
    expect(key('me.announcements'), findsOneWidget);
    expect(badge, findsNothing);
    expect(
      phone.ownServer!.info.value.announcements.where((one) => one.unread),
      isEmpty,
    );
  });

  testWidgets('says that nothing would bring the account back', (tester) async {
    final phone = MockPhone.regular();
    await showOn(tester, phone, const MePage());
    expect(find.text('没有恢复密钥'), findsOneWidget);
    phone.updateSecurity(recovery: RecoveryState.key);
    await settle(tester);
    expect(find.text('没有恢复密钥'), findsNothing);
    phone.updateSecurity(recovery: RecoveryState.missing);
    await settle(tester);
    expect(find.text('没有恢复密钥'), findsOneWidget);
    // Then there is nothing left to bring back.
    phone.endSession(SessionReason.deviceGone);
    await settle(tester);
    expect(find.text('没有恢复密钥'), findsNothing);
  });

  testWidgets('says when no notifications come', (tester) async {
    final push = FakePush();
    await showOn(tester, demoPhone(), const MePage(), push: push);
    for (final (problem, text) in [
      (null, null),
      (NoticeProblem.notAllowed, '收不到'),
      (NoticeProblem.noService, '收不到'),
      (NoticeProblem.serviceNotSupported, '收不到'),
      (NoticeProblem.heldBack, '可能晚到'),
    ]) {
      push.problem.value = problem;
      await settle(tester);
      final row = tester.widget<SectionRow>(key('me.notifications'));
      expect(row.value, text, reason: '$problem');
    }
  });

  testWidgets('leads to the updates in an app from the website', (
    tester,
  ) async {
    final updates = FakeUpdates();
    await showOn(tester, demoPhone(), const MePage(), updates: updates);
    String? value() => tester.widget<SectionRow>(key('me.updates')).value;
    await tapOn(tester, key('me.updates'));
    expect(find.byType(UpdatePage), findsOneWidget);
    await goBack(tester);
    expect(value(), isNull);
    updates.publish(newerVersion());
    await settle(tester);
    expect(value(), '有新版本');

    // A store updates every other app.
    await showOn(tester, demoPhone(), const MePage());
    await tester.scrollUntilVisible(key('me.about'), 100);
    expect(key('me.updates'), findsNothing);
  });

  testWidgets('says when the account can only be read', (tester) async {
    final phone = MockPhone.regular();
    await showOn(tester, phone, const MePage());
    expect(find.byType(StatusBanner), findsNothing);
    expect(key('me.devices'), findsOneWidget);
    phone.endSession(SessionReason.deviceGone);
    await settle(tester);
    expect(find.byType(StatusBanner), findsOneWidget);
    // The server tells its devices, and what came of its reports, only to
    // somebody who is logged in.
    expect(key('me.devices'), findsNothing);
    await tester.scrollUntilVisible(key('me.announcements'), 100);
    expect(key('me.reports'), findsNothing);
    // Everything can still be looked at.
    await tapOn(tester, key('me.profile'));
    expect(find.byType(ProfilePage), findsOneWidget);
    await goBack(tester);
    await tapOn(tester, key('me.backup'));
    expect(find.byType(BackupPage), findsOneWidget);
    await goBack(tester);
    // The way back in is where the way out was.
    await tapOn(tester, key('me.logIn'));
    expect(find.byType(ReadOnlyPage), findsOneWidget);
    await goBack(tester);
    expect(key('me.remove'), findsOneWidget);
    for (final reason in [
      SessionReason.accountGone,
      SessionReason.accountDeleted,
    ]) {
      phone.endSession(reason);
      await settle(tester);
      expect(key('me.logIn'), findsNothing, reason: reason.name);
      expect(key('me.remove'), findsOneWidget, reason: reason.name);
    }
  });

  testWidgets('a suspended account has everything that its login takes', (
    tester,
  ) async {
    final phone = MockPhone.regular()..suspend(MockPhone.suspension());
    await showOn(tester, phone, const MePage());
    expect(find.text('没有恢复密钥'), findsOneWidget);
    for (final (row, page) in [
      ('banner.readOnly', ReadOnlyPage),
      ('me.devices', DevicesPage),
      ('me.reports', HandedInReportsPage),
      ('me.logOut', LogOutPage),
      ('me.delete', DeleteAccountPage),
    ]) {
      await tapOn(tester, key(row));
      expect(find.byType(page), findsOneWidget, reason: row);
      await goBack(tester);
    }
    expect(key('me.logIn'), findsNothing);
    expect(key('me.remove'), findsNothing);
  });

  testWidgets('leads to the source code of the app', (tester) async {
    await showOn(tester, demoPhone(), const AboutPage());
    await tapOn(tester, key('about.source'));
    const address = 'https://github.com/wmqfl861/usir';
    expect(systemOf(tester).opened, [address]);
    expect(find.text(address), findsNothing);

    // Whoever has no browser can read it from here.
    systemOf(tester).hasBrowser = false;
    await tapOn(tester, key('about.source'));
    expect(find.text(address), findsOneWidget);
  });

  testWidgets('shows the licences of what is in the app', (tester) async {
    await showOn(tester, demoPhone(), const AboutPage());
    expect(find.text('核心库 mock'), findsOneWidget);
    await tapOn(tester, key('about.licences'));
    expect(find.byType(LicensePage), findsOneWidget);
  });
}
