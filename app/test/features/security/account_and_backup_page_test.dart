// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/mock/mock_auth.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/keys/key_file_check_page.dart';
import 'package:usir_app/features/keys/key_file_page.dart';
import 'package:usir_app/features/keys/key_words_check_page.dart';
import 'package:usir_app/features/keys/replace_key_page.dart';
import 'package:usir_app/features/recovery/recovery_page.dart';
import 'package:usir_app/features/recovery/reset_identity_page.dart';
import 'package:usir_app/features/security/account_and_backup_page.dart';
import 'package:usir_app/features/security/alert_page.dart';
import 'package:usir_app/features/security/login_guard_page.dart';
import 'package:usir_app/shell/system_services.dart';

import '../../support/fake_system.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import '../me/pages.dart';

const _guard = 'correct horse battery';

/// A server on which nobody can have a login passphrase.
class _NoGuards extends MockAuthApi {
  @override
  Future<LoginGuard> loginGuard() async =>
      const LoginGuard(available: false, enabled: false, wrongAttempts: 0);
}

/// What the row [name] says on its right side.
String? _valueOf(WidgetTester tester, String name) =>
    tester.widget<SectionRow>(key(name)).value;

/// Whether the row [name] opens something.
bool _opens(WidgetTester tester, String name) =>
    tester.widget<SectionRow>(key(name)).onTap != null;

void main() {
  setUpGoldens();

  AccountAndBackupPage page() => const AccountAndBackupPage();

  pageGolden(
    'account_and_backup',
    core: () => MockUsirApp(phone: MockPhone.regular()),
    page: page,
  );

  pageGolden(
    'account_and_backup_set',
    core: () {
      final phone = MockPhone.regular(
        recovery: RecoveryState.key,
        loginIdentity: const LoginIdentity.phone(number: '+8613800138000'),
      );
      phone.account!
        ..loginGuard = _guard
        ..wrongGuards = 1
        ..lastWrongGuardAtMs = pictureTime.millisecondsSinceEpoch;
      return MockUsirApp(phone: phone);
    },
    page: page,
  );

  pageGolden(
    'account_and_backup_key',
    core: () => MockUsirApp(phone: MockPhone.keyIdentity()),
    page: page,
  );

  // A new phone that has not brought the keys over.
  pageGolden(
    'account_and_backup_not_held',
    core: () => MockUsirApp(
      phone: MockPhone.regular(recovery: RecoveryState.password)
        ..updateSecurity(encryption: EncryptionState.notHeld),
    ),
    page: page,
  );

  // The user has set up encryption anew, and was cut off.
  pageGolden(
    'account_and_backup_setting_up',
    core: () => MockUsirApp(
      phone: MockPhone.regular()
        ..updateSecurity(
          encryption: EncryptionState.settingUp,
          alerts: const [SecurityAlert.recoveryMissing],
        ),
    ),
    page: page,
  );

  const alerts = [
    SecurityAlert.keyLeaked,
    SecurityAlert.oldKeyUsed,
    SecurityAlert.earlierMessagesLost,
  ];

  pageGolden(
    'account_and_backup_alerts',
    size: Size(phone.width, 880),
    core: () => MockUsirApp(
      phone: MockPhone.keyIdentity()..updateSecurity(alerts: alerts),
    ),
    page: page,
  );

  testWidgets('lists what happened to the security of the account', (
    tester,
  ) async {
    final phone = MockPhone.keyIdentity()..updateSecurity(alerts: alerts);
    await showOn(tester, phone, page());
    expect(find.text('安全提醒'), findsOneWidget);
    for (final alert in alerts) {
      await tapOn(tester, key('alert.${alert.name}'));
      expect(tester.widget<AlertPage>(find.byType(AlertPage)).alert, alert);
      await goBack(tester);
    }

    phone.settle({...alerts});
    await settle(tester);
    expect(find.text('安全提醒'), findsNothing);
  });

  testWidgets('says that the encryption is not ready yet', (tester) async {
    const atIt = '还在为这个账号准备加密';
    const again = '重新设置加密还没有做完';
    for (final (phone, alerts) in [
      (MockPhone.regular(), const <SecurityAlert>[]),
      (MockPhone.keyIdentity(), const <SecurityAlert>[]),
      (MockPhone.regular(), const [SecurityAlert.recoveryMissing]),
    ]) {
      await showOn(tester, phone, page());
      expect(find.text(atIt), findsNothing);
      phone.updateSecurity(
        encryption: EncryptionState.settingUp,
        alerts: alerts,
      );
      await settle(tester);
      expect(find.text(atIt), findsOneWidget);
      expect(
        find.textContaining(again),
        alerts.isEmpty ? findsNothing : findsOneWidget,
      );
      phone.updateSecurity(encryption: EncryptionState.ready);
      await settle(tester);
      expect(find.text(atIt), findsNothing);
    }

    // While the key is replaced the row about that says it.
    final phone = MockPhone.keyIdentity();
    await showOn(tester, phone, page());
    phone.updateSecurity(keyReplacement: KeyReplacement.underWay);
    await settle(tester);
    expect(phone.security.value.encryption, EncryptionState.settingUp);
    expect(find.text(atIt), findsNothing);
    expect(find.text('正在换'), findsOneWidget);
  });

  testWidgets('says what is set, and what is not', (tester) async {
    final phone = MockPhone.regular()
      ..updateSecurity(alerts: [SecurityAlert.recoveryMissing]);
    await showOn(tester, phone, page());
    // The page says it once, and not as something that happened.
    expect(find.text('安全提醒'), findsNothing);
    expect(find.text('me@example.org'), findsOneWidget);
    expect(_valueOf(tester, 'account.guard'), '没有设');
    expect(_valueOf(tester, 'account.recovery'), '没有设');
    expect(find.text('没有恢复密钥'), findsOneWidget);

    phone.updateSecurity(recovery: RecoveryState.password);
    await settle(tester);
    expect(find.text('恢复密码'), findsOneWidget);
    expect(_valueOf(tester, 'account.recovery'), '已设');
    expect(find.text('没有恢复密钥'), findsNothing);
  });

  testWidgets('every row opens its page', (tester) async {
    await showOn(tester, MockPhone.regular(), page());
    for (final (row, page) in [
      ('account.guard', LoginGuardPage),
      ('account.setUpRecovery', ChangeRecoveryPage),
      ('account.recovery', ChangeRecoveryPage),
      ('account.reset', ResetIdentityPage),
    ]) {
      await tapOn(tester, key(row));
      expect(find.byType(page), findsOneWidget, reason: row);
      await goBack(tester);
      expect(find.byType(page), findsNothing, reason: row);
    }
  });

  testWidgets('knows the login passphrase that was set just now', (
    tester,
  ) async {
    await showOn(tester, MockPhone.regular(), page());
    await tapOn(tester, key('account.guard'));
    await tapOn(tester, key('guard.set'));
    await typeInto(tester, key('guard.typed'), _guard);
    await typeInto(tester, key('guard.again'), _guard);
    await tapOn(tester, key('guard.go'));
    await goBack(tester);
    expect(_valueOf(tester, 'account.guard'), '已设');
  });

  testWidgets('a key identity has its backups there instead', (tester) async {
    await showOn(tester, MockPhone.keyIdentity(), page());
    final system = systemOf(tester);
    expect(find.text('用 12 个词或者密钥文件登录'), findsOneWidget);
    expect(key('account.guard'), findsNothing);
    expect(key('account.recovery'), findsNothing);
    expect(key('account.reset'), findsNothing);

    // Checking one shows nothing to whoever has the phone; another file
    // would be the account.
    for (final (row, page) in [
      ('account.checkWords', KeyWordsCheckPage),
      ('account.checkFile', KeyFileCheckPage),
      ('account.saveFile', KeyFilePage),
      ('account.replaceKey', ReplaceKeyPage),
    ]) {
      await tapOn(tester, key(row));
      expect(find.byType(page), findsOneWidget, reason: row);
      await goBack(tester);
      expect(find.byType(page), findsNothing, reason: row);
    }
    expect(system.ownerReasons, ['再存一份密钥文件']);
    system.owner = OwnerCheck.closed;
    await tapOn(tester, key('account.saveFile'));
    expect(find.byType(KeyFilePage), findsNothing);
  });

  testWidgets('no other key file comes from a phone that cannot read its key', (
    tester,
  ) async {
    final phone = MockPhone.keyIdentity(key: 1)
      ..updateSecurity(alerts: [SecurityAlert.keyUnreadable]);
    await showOn(tester, phone, page());
    expect(key('account.saveFile'), findsNothing);
    await tapOn(tester, key('account.checkWords'));
    await typeInto(tester, key('keys.mnemonic'), MockMnemonics.text(9));
    await tapOn(tester, key('keys.checkWords'));
    expect(find.textContaining('是另一个密钥身份的'), findsOneWidget);
    expect(find.textContaining('再存一份密钥文件'), findsNothing);
  });

  for (final (service, login) in const [
    ('Google 账号', LoginIdentity.google(email: 'me@example.org')),
    ('Apple 账号', LoginIdentity.apple()),
  ]) {
    testWidgets('$service looks after the login itself', (tester) async {
      await showOn(tester, MockPhone.regular(loginIdentity: login), page());
      expect(find.text(service), findsOneWidget);
      expect(key('account.guard'), findsNothing);
      expect(_opens(tester, 'account.recovery'), isTrue);
    });
  }

  testWidgets('the server cannot say, and then it can', (tester) async {
    final phone = MockPhone.regular()..serverError = MockErrors.offline;
    phone.account!.loginGuard = _guard;
    await showOn(tester, phone, page());
    // What the phone knows by itself is there.
    expect(find.text('me@example.org'), findsOneWidget);
    expect(_valueOf(tester, 'account.recovery'), '没有设');
    expect(_valueOf(tester, 'account.guard'), isNull);

    phone.serverError = null;
    await tapOn(tester, key('account.guard'));
    expect(find.text('已设'), findsOneWidget);
    await goBack(tester);
    expect(_valueOf(tester, 'account.guard'), '已设');
  });

  testWidgets('a server without login passphrases has no row for them', (
    tester,
  ) async {
    await showOn(tester, MockPhone.regular(), page(), auth: _NoGuards());
    expect(find.text('me@example.org'), findsOneWidget);
    expect(key('account.guard'), findsNothing);
  });

  testWidgets('nothing can be set up without the encryption identity', (
    tester,
  ) async {
    await showOn(
      tester,
      MockPhone.regular(encryption: EncryptionState.notHeld),
      page(),
    );
    expect(find.text('没有恢复密钥'), findsNothing);
    expect(find.textContaining('还没有这个账号的加密密钥'), findsOneWidget);
    expect(_opens(tester, 'account.recovery'), isFalse);
    expect(_opens(tester, 'account.guard'), isTrue);
  });

  testWidgets('a suspended account has it all', (tester) async {
    final phone = MockPhone.regular()..suspend(MockPhone.suspension());
    await showOn(tester, phone, page());
    expect(key('banner.readOnly'), findsOneWidget);
    for (final row in ['account.guard', 'account.recovery', 'account.reset']) {
      expect(_opens(tester, row), isTrue, reason: row);
    }

    final other = MockPhone.keyIdentity()..suspend(MockPhone.suspension());
    await showOn(tester, other, page());
    for (final row in [
      'account.checkWords',
      'account.checkFile',
      'account.saveFile',
      'account.replaceKey',
    ]) {
      expect(_opens(tester, row), isTrue, reason: row);
    }
  });

  testWidgets('an account that can only be read has nothing to set', (
    tester,
  ) async {
    for (final phone in [MockPhone.regular(), MockPhone.keyIdentity()]) {
      await showOn(tester, phone, page());
      phone.endSession(SessionReason.loggedOut);
      await settle(tester);
      expect(find.byType(StatusBanner), findsOneWidget);
      // How to log in again can still be looked up.
      expect(find.byType(SectionRow), findsOneWidget);
      expect(find.byType(NoticeCard), findsNothing);
    }
  });
}
