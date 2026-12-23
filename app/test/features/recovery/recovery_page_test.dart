// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/backup/made_up_secret.dart';
import 'package:usir_app/features/recovery/recovery_page.dart';
import 'package:usir_app/features/recovery/set_recovery_page.dart';
import 'package:usir_app/features/security/account_and_backup_page.dart';
import 'package:usir_app/shell/home_tabs.dart';
import 'package:usir_app/shell/system_services.dart';

import '../../support/fake_system.dart';
import '../../support/page_goldens.dart';
import '../../support/read_aloud.dart';
import '../../support/taps.dart';
import '../account/pages.dart';
import '../me/pages.dart';

const _password = 'four unrelated words';

/// A phone whose account has nothing yet that would bring its keys back.
MockUsirApp _newAccount({EncryptionState encryption = EncryptionState.ready}) =>
    MockUsirApp(phone: MockPhone.regular(encryption: encryption));

/// Signs up with an email address, up to the page about recovery.
Future<MockUsirApp> _signUp(WidgetTester tester, [MockUsirApp? phone]) async {
  final core = phone ?? newPhone();
  await startApp(tester, core);
  await askForCode(tester);
  await typeInto(tester, key('code.field'), MockCodeCheck.code);
  await tapOn(tester, key('newAccount.next'));
  expect(find.byType(RecoveryPage), findsOneWidget);
  return core;
}

/// The recovery key on the screen.
String _shownKey(WidgetTester tester) =>
    tester.widget<MadeUpSecret>(key('recovery.key')).secret;

/// Shows that the user has kept the recovery key.
Future<void> _typeEnd(WidgetTester tester) =>
    typeInto(tester, key('recovery.end'), _shownKey(tester).split(' ').last);

Future<void> _typePassword(
  WidgetTester tester,
  String password, [
  String? again,
]) async {
  await typeInto(tester, key('newPassword.typed'), password);
  await typeInto(tester, key('newPassword.again'), again ?? password);
}

/// Sets up the recovery only when the test says so.
class _SlowSecurity extends MockSecurityApi {
  final answer = Completer<void>();

  @override
  Future<void> setRecovery({required String secret}) async {
    await answer.future;
    return super.setRecovery(secret: secret);
  }
}

/// The storage of the phone is full.
class _FullSecurity extends MockSecurityApi {
  @override
  Future<void> dismissAlert({required SecurityAlert alert}) async =>
      throw MockErrors.storageFull;
}

void main() {
  setUpGoldens();

  pageGolden('recovery', page: () => RecoveryPage(onDone: () {}));

  pageGolden(
    'recovery_later',
    page: () => RecoveryPage(onDone: () {}),
    act: (tester) => tapOn(tester, key('recovery.later')),
  );

  pageGolden(
    'recovery_key',
    core: _newAccount,
    page: () => const RecoveryKeyPage(),
    // The first key that the mock core library makes ends like this.
    act: (tester) => typeInto(tester, key('recovery.end'), '0001'),
  );

  pageGolden(
    'recovery_key_not_ready',
    core: () => _newAccount(encryption: EncryptionState.settingUp),
    page: () => const RecoveryKeyPage(),
    act: (tester) => typeInto(tester, key('recovery.end'), 'wrong'),
  );

  pageGolden(
    'recovery_password',
    core: _newAccount,
    page: () => const RecoveryPasswordPage(),
    act: (tester) => _typePassword(tester, _password),
  );

  pageGolden(
    'recovery_password_offline',
    core: () => _newAccount()..phone.serverError = MockErrors.offline,
    page: () => const RecoveryPasswordPage(),
    act: (tester) async {
      await _typePassword(tester, _password);
      await tapOn(tester, key('recovery.set'));
    },
  );

  pageGolden(
    'change_recovery_key',
    page: () => const ChangeRecoveryPage(has: RecoveryState.key),
  );

  pageGolden(
    'recovery_reminder',
    page: () =>
        const ChangeRecoveryPage(has: RecoveryState.missing, isReminder: true),
  );

  pageGolden(
    'change_recovery_password',
    page: () => const ChangeRecoveryPage(has: RecoveryState.password),
  );

  testWidgets('says what is lost without it before anything else', (
    tester,
  ) async {
    await _signUp(tester);
    expect(find.textContaining('又没有恢复密钥，也没有备份文件，聊天记录就找不回来了'), findsOneWidget);
    expect(find.textContaining('做这个 App 的人也没有办法替你恢复'), findsOneWidget);
  });

  group('a recovery key', () {
    testWidgets('counts once the user has kept it', (tester) async {
      final core = await _signUp(tester);
      await tapOn(tester, key('recovery.makeKey'));
      final shown = _shownKey(tester);
      expect(canTap(tester, key('recovery.set')), isFalse);

      await typeInto(tester, key('recovery.end'), shown.substring(0, 4));
      expect(find.text('和上面的不一样'), findsOneWidget);
      expect(canTap(tester, key('recovery.set')), isFalse);
      expect(core.phone.security.value.recovery, RecoveryState.missing);

      await _typeEnd(tester);
      await tapOn(tester, key('recovery.set'));
      expect(core.phone.security.value.recovery, RecoveryState.key);
      expect(core.phone.recoverySecret, shown);
      expect(find.byType(HomeTabs), findsOneWidget);
      expect(find.byType(RecoveryPage), findsNothing);
      expect(find.text('恢复密钥设好了'), findsOneWidget);
    });

    testWidgets('is another one every time', (tester) async {
      await _signUp(tester);
      await tapOn(tester, key('recovery.makeKey'));
      final first = _shownKey(tester);
      await goBack(tester);
      await tapOn(tester, key('recovery.makeKey'));
      expect(_shownKey(tester), isNot(first));
    });

    testWidgets('only the user puts it on the clipboard', (tester) async {
      await _signUp(tester);
      await tapOn(tester, key('recovery.makeKey'));
      expect(systemOf(tester).copiedSecret, isNull);
      await tapOn(tester, key('madeUp.copy'));
      expect(systemOf(tester).copiedSecret, _shownKey(tester));
    });

    testWidgets('is read letter by letter, and apart from the rest', (
      tester,
    ) async {
      await _signUp(tester);
      await tapOn(tester, key('recovery.makeKey'));
      final parts = _shownKey(tester).split(' ');
      final shown = parts.join('\n');
      expect(readAloud(tester), contains(shown));
      expect(spelledIn(tester, shown), parts);
    });

    testWidgets('waits until the encryption of the account is there', (
      tester,
    ) async {
      final core = await _signUp(tester);
      core.phone.updateSecurity(encryption: EncryptionState.settingUp);
      await tapOn(tester, key('recovery.makeKey'));
      await _typeEnd(tester);
      expect(find.textContaining('还在为这个账号准备加密'), findsOneWidget);
      expect(canTap(tester, key('recovery.set')), isFalse);

      core.phone.updateSecurity(encryption: EncryptionState.ready);
      await settle(tester);
      expect(find.textContaining('还在为这个账号准备加密'), findsNothing);
      await tapOn(tester, key('recovery.set'));
      expect(find.byType(HomeTabs), findsOneWidget);
    });

    testWidgets('can be set up again after the server did not answer', (
      tester,
    ) async {
      final core = await _signUp(tester);
      core.phone.serverError = MockErrors.offline;
      await tapOn(tester, key('recovery.makeKey'));
      final shown = _shownKey(tester);
      await _typeEnd(tester);
      await tapOn(tester, key('recovery.set'));
      expect(find.textContaining('网络'), findsOneWidget);

      core.phone.serverError = null;
      await tapOn(tester, key('recovery.set'));
      expect(core.phone.recoverySecret, shown);
      expect(find.byType(HomeTabs), findsOneWidget);
    });
  });

  group('a recovery password', () {
    testWidgets('has 12 characters or more, typed twice', (tester) async {
      final core = await _signUp(tester);
      await tapOn(tester, key('recovery.ownPassword'));
      // The app would make up a recovery key instead.
      expect(key('newPassword.generate'), findsNothing);
      bool canSet() => canTap(tester, key('recovery.set'));
      expect(canSet(), isFalse);
      await _typePassword(tester, 'elevenchars');
      expect(find.text('至少 12 个字符'), findsOneWidget);
      expect(canSet(), isFalse);
      await _typePassword(tester, '123456789012');
      expect(find.textContaining('太好猜了'), findsOneWidget);
      expect(canSet(), isFalse);
      await _typePassword(tester, _password, 'four unrelated wards');
      expect(find.text('和上面的不一样'), findsOneWidget);
      expect(canSet(), isFalse);

      await _typePassword(tester, _password);
      await tapOn(tester, key('recovery.set'));
      expect(core.phone.security.value.recovery, RecoveryState.password);
      expect(core.phone.recoverySecret, _password);
      expect(find.byType(HomeTabs), findsOneWidget);
      expect(find.text('恢复密码设好了'), findsOneWidget);
    });
  });

  testWidgets('neither can be left for later without a question', (
    tester,
  ) async {
    final core = await _signUp(tester);
    await tapOn(tester, key('recovery.later'));
    await tapOn(tester, find.text('取消'));
    expect(find.byType(RecoveryPage), findsOneWidget);
    await tapOn(tester, key('recovery.later'));
    await tapOn(tester, key('dialog.confirm'));
    expect(find.byType(HomeTabs), findsOneWidget);
    expect(core.phone.security.value.recovery, RecoveryState.missing);
  });

  group('for an account that is in use', () {
    Future<(MockPhone, FakeSystem)> start(
      WidgetTester tester,
      RecoveryState has,
    ) async {
      final phone = MockPhone.regular(
        recovery: has,
        recoverySecret: has == RecoveryState.missing ? null : 'the old one',
      );
      await showOn(tester, phone, const AccountAndBackupPage());
      await tapOn(tester, key('account.recovery'));
      return (phone, systemOf(tester));
    }

    testWidgets('another key takes the place of the old one', (tester) async {
      final (phone, system) = await start(tester, RecoveryState.key);
      expect(find.text('恢复密钥已经设好'), findsOneWidget);
      await tapOn(tester, key('recovery.makeKey'));
      expect(system.ownerReasons, ['换一把恢复密钥']);
      final shown = _shownKey(tester);
      expect(phone.recoverySecret, 'the old one');
      await _typeEnd(tester);
      await tapOn(tester, key('recovery.set'));
      expect(phone.recoverySecret, shown);
      expect(find.text('恢复密钥设好了'), findsOneWidget);
      expect(find.byType(ChangeRecoveryPage), findsNothing);
      expect(find.byType(AccountAndBackupPage), findsOneWidget);
    });

    testWidgets('a password can become a key', (tester) async {
      final (phone, system) = await start(tester, RecoveryState.password);
      expect(find.text('恢复密码已经设好'), findsOneWidget);
      await tapOn(tester, key('recovery.makeKey'));
      expect(system.ownerReasons, ['改用恢复密钥']);
      await _typeEnd(tester);
      await tapOn(tester, key('recovery.set'));
      expect(phone.security.value.recovery, RecoveryState.key);
      expect(find.text('恢复密钥'), findsOneWidget);
    });

    testWidgets('and a key a password', (tester) async {
      final (phone, system) = await start(tester, RecoveryState.key);
      await tapOn(tester, key('recovery.ownPassword'));
      expect(system.ownerReasons, ['改用自己想的密码']);
      await _typePassword(tester, _password);
      await tapOn(tester, key('recovery.set'));
      expect(phone.security.value.recovery, RecoveryState.password);
      expect(phone.recoverySecret, _password);
      expect(find.text('恢复密码'), findsOneWidget);
    });

    testWidgets('it says what is lost where there is none', (tester) async {
      final (phone, _) = await start(tester, RecoveryState.missing);
      expect(find.textContaining('又没有恢复密钥，也没有备份文件'), findsOneWidget);
      expect(key('recovery.later'), findsNothing);
      await tapOn(tester, key('recovery.makeKey'));
      await _typeEnd(tester);
      await tapOn(tester, key('recovery.set'));
      expect(phone.security.value.recovery, RecoveryState.key);
      expect(find.byType(AccountAndBackupPage), findsOneWidget);
    });

    testWidgets('nobody else gets further, with the phone in their hands', (
      tester,
    ) async {
      final (phone, system) = await start(tester, RecoveryState.key);
      system.owner = OwnerCheck.closed;
      for (final button in ['recovery.makeKey', 'recovery.ownPassword']) {
        await tapOn(tester, key(button));
        expect(find.byType(ChangeRecoveryPage), findsOneWidget);
      }
      expect(system.ownerReasons, hasLength(2));
      expect(phone.recoverySecret, 'the old one');
    });

    testWidgets('whoever goes back keeps the old one', (tester) async {
      final (phone, _) = await start(tester, RecoveryState.key);
      await tapOn(tester, key('recovery.makeKey'));
      await _typeEnd(tester);
      await goBack(tester);
      expect(find.byType(ChangeRecoveryPage), findsOneWidget);
      expect(phone.recoverySecret, 'the old one');
    });
  });

  group('a reminder some days later', () {
    const alert = SecurityAlert.recoveryMissing;

    /// Has the app bring up what is missing, and the user tap on it.
    Future<MockPhone> start(
      WidgetTester tester, {
      bool canPutOff = true,
    }) async {
      final phone = MockPhone.regular()..updateSecurity(alerts: [alert]);
      final security = canPutOff ? MockSecurityApi() : _FullSecurity();
      await startApp(tester, MockUsirApp(phone: phone, security: security));
      await tapOn(tester, key('banner.alert'));
      expect(find.byType(ChangeRecoveryPage), findsOneWidget);
      return phone;
    }

    testWidgets('leads to a recovery key', (tester) async {
      final phone = await start(tester);
      await tapOn(tester, key('recovery.makeKey'));
      expect(systemOf(tester).ownerReasons, ['生成恢复密钥']);
      await _typeEnd(tester);
      await tapOn(tester, key('recovery.set'));
      expect(phone.security.value.recovery, RecoveryState.key);
      expect(find.byType(HomeTabs), findsOneWidget);
      expect(key('banner.alert'), findsNothing);
    });

    testWidgets('stays when the user only looks', (tester) async {
      await start(tester);
      await goBack(tester);
      expect(key('banner.alert'), findsOneWidget);
    });

    testWidgets('can be put off', (tester) async {
      final phone = await start(tester);
      await tapOn(tester, key('recovery.later'));
      expect(find.byType(ChangeRecoveryPage), findsNothing);
      expect(key('banner.alert'), findsNothing);
      expect(phone.security.value.recovery, RecoveryState.missing);
    });

    testWidgets('says why it cannot be put off', (tester) async {
      await start(tester, canPutOff: false);
      await tapOn(tester, key('recovery.later'));
      expect(find.byType(ChangeRecoveryPage), findsOneWidget);
      expect(find.textContaining('存储空间'), findsOneWidget);
    });
  });

  testWidgets('the pages that show or take a secret hide the screen', (
    tester,
  ) async {
    await _signUp(tester);
    final system = systemOf(tester);
    expect(system.screenHidden, isFalse);
    for (final button in ['recovery.makeKey', 'recovery.ownPassword']) {
      await tapOn(tester, key(button));
      expect(system.screenHidden, isTrue, reason: button);
      await goBack(tester);
      expect(system.screenHidden, isFalse, reason: button);
    }
  });

  testWidgets('the page stays while the secret is set up', (tester) async {
    final security = _SlowSecurity();
    final core = MockUsirApp(
      phone: MockPhone(servers: [MockServer()]),
      security: security,
    );
    await _signUp(tester, core);
    await tapOn(tester, key('recovery.makeKey'));
    await _typeEnd(tester);
    await tapOn(tester, key('recovery.set'));
    await goBack(tester);
    expect(find.byType(RecoveryKeyPage), findsOneWidget);
    security.answer.complete();
    await settle(tester);
    expect(find.byType(HomeTabs), findsOneWidget);
  });
}
