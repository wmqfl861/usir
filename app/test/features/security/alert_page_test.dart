// SPDX-License-Identifier: AGPL-3.0-only

// What the app warns about when something happened to the security of the
// account, and where it leads.

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/mock/mock_backup.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/backup/export_backup_page.dart';
import 'package:usir_app/features/common/common.dart';
import 'package:usir_app/features/keys/key_file_check_page.dart';
import 'package:usir_app/features/keys/key_words_check_page.dart';
import 'package:usir_app/features/keys/replace_key_page.dart';
import 'package:usir_app/features/moving/bring_over_page.dart';
import 'package:usir_app/features/recovery/reset_identity_page.dart';
import 'package:usir_app/features/security/alert_page.dart';
import 'package:usir_app/features/security/devices_page.dart';
import 'package:usir_app/features/security/intruder_page.dart';
import 'package:usir_app/features/security/log_out_page.dart';
import 'package:usir_app/features/security/login_guard_page.dart';

import '../../support/fake_system.dart';
import '../../support/opened_page.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';

const _passphrase = 'four unrelated words';

/// The key of the account, and one of somebody else.
const _key = 1;
const _otherKey = 9;

/// The ones that only happen to a key identity.
const _ofKeys = {
  SecurityAlert.keyLeaked,
  SecurityAlert.identityRebuilt,
  SecurityAlert.oldKeyUsed,
  SecurityAlert.earlierMessagesLost,
  SecurityAlert.keyHistoryMissing,
  SecurityAlert.keyUnreadable,
};

/// The phone of an account about which the app warns of [alert].
MockUsirApp _core(
  SecurityAlert alert, {
  LoginIdentity login = MockPhone.defaultIdentity,
  bool? isKeyIdentity,
  String? guard,
}) {
  final phone = isKeyIdentity ?? _ofKeys.contains(alert)
      ? MockPhone.keyIdentity(key: _key)
      : MockPhone.regular(loginIdentity: login);
  if (guard != null) phone.account!.loginGuard = guard;
  phone.updateSecurity(alerts: [alert]);
  return MockUsirApp(phone: phone);
}

/// Opens the page about [alert] on [core].
Future<void> _open(
  WidgetTester tester,
  MockUsirApp core,
  SecurityAlert alert,
) => pumpPage(tester, core, AlertPage(alert: alert));

Future<void> _checkWords(WidgetTester tester, int key_) async {
  await typeInto(tester, key('keys.mnemonic'), MockMnemonics.text(key_));
  await tapOn(tester, key('keys.checkWords'));
}

void main() {
  setUpGoldens();

  for (final (name, alert) in [
    ('alert_key_leaked', SecurityAlert.keyLeaked),
    ('alert_identity_replaced', SecurityAlert.identityReplaced),
    ('alert_identity_rebuilt', SecurityAlert.identityRebuilt),
    ('alert_old_key_used', SecurityAlert.oldKeyUsed),
    ('alert_messages_lost', SecurityAlert.earlierMessagesLost),
    ('alert_key_history', SecurityAlert.keyHistoryMissing),
    ('alert_key_unreadable', SecurityAlert.keyUnreadable),
    ('alert_update', SecurityAlert.updateNeeded),
  ]) {
    pageGolden(
      name,
      core: () => _core(alert),
      page: () => AlertPage(alert: alert),
    );
  }

  pageGolden(
    'alert_key_unreadable_good',
    core: () => _core(SecurityAlert.keyUnreadable),
    page: () => const AlertPage(alert: SecurityAlert.keyUnreadable),
    act: (tester) async {
      await tapOn(tester, key('alert.checkWords'));
      await _checkWords(tester, _key);
      await tapOn(tester, key('dialog.ok'));
    },
  );

  for (final (name, login, isKeyIdentity) in [
    ('intruder', MockPhone.defaultIdentity, false),
    ('intruder_apple', const LoginIdentity.apple(), false),
    ('intruder_key', MockPhone.defaultIdentity, true),
  ]) {
    pageGolden(
      name,
      core: () => _core(
        SecurityAlert.identityReplaced,
        login: login,
        isKeyIdentity: isKeyIdentity,
      ),
      page: () => const IntruderPage(),
    );
  }

  testWidgets('a key in other hands is to be replaced', (tester) async {
    const alert = SecurityAlert.keyLeaked;
    await _open(tester, _core(alert), alert);
    await tapOn(tester, key('alert.logOut'));
    expect(find.byType(LogOutPage), findsOneWidget);
    await goBack(tester);

    await tapOn(tester, key('alert.replaceKey'));
    expect(find.byType(ReplaceKeyPage), findsOneWidget);
    // The page about it is over then.
    await goBack(tester);
    expect(belowPage, findsOneWidget);
  });

  group('other encryption keys', () {
    const alert = SecurityAlert.identityReplaced;

    testWidgets('that the user made have to come to this phone', (
      tester,
    ) async {
      await _open(tester, _core(alert), alert);
      await tapOn(tester, key('alert.me'));
      expect(find.byType(BringOverPage), findsOneWidget);
      // The page about it is over then.
      await goBack(tester);
      expect(belowPage, findsOneWidget);
    });

    testWidgets('of somebody else begin with their phone', (tester) async {
      final core = _core(alert, guard: _passphrase);
      await _open(tester, core, alert);
      await tapOn(tester, key('alert.notMe'));
      expect(find.byType(IntruderPage), findsOneWidget);
      expect(find.byType(AlertPage), findsNothing);
      // They got in although there was one.
      expect(find.text('换一个登录保护口令'), findsOneWidget);
      expect(find.textContaining('邮箱的密码也要换'), findsOneWidget);
      for (final (row, page) in [
        ('intruder.devices', DevicesPage),
        ('intruder.login', LoginGuardPage),
        ('intruder.reset', ResetIdentityPage),
      ]) {
        await tapOn(tester, key(row));
        expect(find.byType(page), findsOneWidget, reason: row);
        await goBack(tester);
        expect(find.byType(IntruderPage), findsOneWidget, reason: row);
      }
      await goBack(tester);
      expect(belowPage, findsOneWidget);
    });

    testWidgets('and the login passphrase that is new now counts', (
      tester,
    ) async {
      final core = _core(alert);
      await pumpPage(tester, core, const IntruderPage());
      expect(find.text('设一个登录保护口令'), findsOneWidget);
      await tapOn(tester, key('intruder.login'));
      core.phone.account!.loginGuard = _passphrase;
      await goBack(tester);
      expect(find.text('换一个登录保护口令'), findsOneWidget);
    });

    testWidgets('the app cannot change the password of a Google account', (
      tester,
    ) async {
      final core = _core(
        alert,
        login: const LoginIdentity.google(email: 'me@example.org'),
      );
      await pumpPage(tester, core, const IntruderPage());
      expect(find.text('换掉 Google 账号的密码'), findsOneWidget);
      expect(tester.widget<SectionRow>(key('intruder.login')).onTap, isNull);
    });

    testWidgets('a key identity needs another key instead', (tester) async {
      final core = _core(alert, isKeyIdentity: true);
      await pumpPage(tester, core, const IntruderPage());
      expect(key('intruder.login'), findsNothing);
      expect(key('intruder.reset'), findsNothing);
      await tapOn(tester, key('intruder.replaceKey'));
      expect(find.byType(ReplaceKeyPage), findsOneWidget);
    });
  });

  for (final alert in [
    SecurityAlert.identityRebuilt,
    SecurityAlert.oldKeyUsed,
    SecurityAlert.earlierMessagesLost,
  ]) {
    testWidgets('${alert.name} is over once the user has read it', (
      tester,
    ) async {
      final core = _core(alert);
      await _open(tester, core, alert);
      expect(core.phone.security.value.alerts, [alert]);
      await tapOn(tester, key('alert.read'));
      expect(core.phone.security.value.alerts, isEmpty);
      expect(belowPage, findsOneWidget);
    });
  }

  group('a key that this phone cannot read', () {
    const alert = SecurityAlert.keyUnreadable;

    testWidgets('is there again after logging in with a good backup', (
      tester,
    ) async {
      await _open(tester, _core(alert), alert);
      expect(find.text('没有备份，就不要退出登录'), findsOneWidget);
      expect(key('alert.logOut'), findsNothing);

      await tapOn(tester, key('alert.checkWords'));
      await _checkWords(tester, _otherKey);
      expect(find.textContaining('是另一个密钥身份的'), findsOneWidget);
      // It would need the key for that.
      expect(find.textContaining('再存一份密钥文件'), findsNothing);
      await goBack(tester);
      expect(key('alert.logOut'), findsNothing);

      await tapOn(tester, key('alert.checkWords'));
      await _checkWords(tester, _key);
      await tapOn(tester, key('dialog.ok'));
      expect(find.byType(KeyWordsCheckPage), findsNothing);
      expect(find.textContaining('备份是对的'), findsOneWidget);
      await tapOn(tester, key('alert.logOut'));
      expect(find.byType(LogOutPage), findsOneWidget);
    });

    testWidgets('has to reach the server to say what a backup is worth', (
      tester,
    ) async {
      final core = _core(alert);
      core.phone.serverError = MockErrors.offline;
      await _open(tester, core, alert);
      await tapOn(tester, key('alert.checkWords'));
      await _checkWords(tester, _key);
      expect(find.byType(ErrorNotice), findsOneWidget);
      await goBack(tester);
      expect(key('alert.logOut'), findsNothing);
    });

    testWidgets('a key file will do, too', (tester) async {
      await _open(tester, _core(alert), alert);
      await tapOn(tester, key('alert.checkFile'));
      expect(find.byType(KeyFileCheckPage), findsOneWidget);
    });

    testWidgets('leaves the messages, which can be exported', (tester) async {
      await _open(tester, _core(alert), alert);
      await tapOn(tester, key('alert.export'));
      expect(find.byType(ExportBackupPage), findsOneWidget);
      expect(find.text('这份文件以后只能看，不能导入'), findsOneWidget);
    });
  });

  testWidgets('messages that are only here can be exported', (tester) async {
    const alert = SecurityAlert.earlierMessagesLost;
    await _open(tester, _core(alert), alert);
    await tapOn(tester, key('alert.export'));
    expect(find.byType(ExportBackupPage), findsOneWidget);
    await goBack(tester);
    expect(key('alert.read'), findsOneWidget);
  });

  testWidgets('a file says how the key was replaced', (tester) async {
    const alert = SecurityAlert.keyHistoryMissing;
    final core = _core(alert);
    await _open(tester, core, alert);
    systemOf(tester).kept['key.usir'] = MockBackup(
      userId: core.session.value.userId!,
      password: _passphrase,
      key: _key,
      keyFile: true,
    );
    await tapOn(tester, key('alert.openFile'));
    await tapOn(tester, key('file.pick'));
    await typeInto(tester, key('file.password'), _passphrase);
    await tapOn(tester, key('file.open'));
    await tapOn(tester, key('backup.import'));
    expect(core.phone.security.value.alerts, isEmpty);
    await tapOn(tester, key('backup.done'));
    // There is nothing left to say here.
    expect(belowPage, findsOneWidget);
  });
}
