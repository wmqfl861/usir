// SPDX-License-Identifier: AGPL-3.0-only

// Setting up the encryption of an account anew.

@TestOn('linux')
library;

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/account/code_reauth_page.dart';
import 'package:usir_app/features/backup/made_up_secret.dart';
import 'package:usir_app/features/keys/replace_key_page.dart';
import 'package:usir_app/features/recovery/reset_identity_page.dart';
import 'package:usir_app/features/recovery/set_recovery_page.dart';
import 'package:usir_app/shell/system_services.dart';

import '../../support/fake_system.dart';
import '../../support/opened_page.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import '../me/pages.dart';

const _password = 'four unrelated words';
const _present = 'the present words';

/// A phone to which somebody has given other encryption keys than it holds.
MockPhone _phone({
  bool isKeyIdentity = false,
  RecoveryState recovery = RecoveryState.password,
}) {
  final phone = isKeyIdentity
      ? MockPhone.keyIdentity()
      : MockPhone.regular(
          encryption: EncryptionState.notHeld,
          recovery: recovery,
          recoverySecret: recovery == RecoveryState.missing ? null : _present,
        );
  phone.updateSecurity(alerts: [SecurityAlert.identityReplaced]);
  return phone;
}

/// Opens the page on [phone] from another one.
Future<FakeSystem> _start(WidgetTester tester, MockPhone phone) async {
  await showOn(tester, phone, const ResetIdentityPage());
  return systemOf(tester);
}

Future<void> _typePassword(WidgetTester tester, String password) async {
  await typeInto(tester, key('newPassword.typed'), password);
  await typeInto(tester, key('newPassword.again'), password);
}

/// Gives the right code on the page that asks for one.
Future<void> _giveCode(WidgetTester tester) async {
  await tapOn(tester, key('reauth.send'));
  await typeInto(tester, key('code.field'), MockCodeCheck.code);
}

/// Whether [phone] has still the encryption keys it had.
void _expectAsBefore(MockPhone phone) {
  expect(phone.encryptionIdentity, _phone().encryptionIdentity);
  expect(phone.security.value.alerts, [SecurityAlert.identityReplaced]);
}

/// The same once they are new.
void _expectNew(MockPhone phone, RecoveryState recovery) {
  final security = phone.security.value;
  expect(phone.encryptionIdentity, _phone().encryptionIdentity + 1);
  expect(security.encryption, EncryptionState.ready);
  expect(security.recovery, recovery);
  expect(security.alerts, isEmpty);
}

final _done = find.text('加密重新设置好了');

void main() {
  setUpGoldens();

  for (final isKeyIdentity in [false, true]) {
    final suffix = isKeyIdentity ? '_key' : '';
    pageGolden(
      'reset_identity$suffix',
      size: Size(phone.width, 860),
      core: () => MockUsirApp(phone: _phone(isKeyIdentity: isKeyIdentity)),
      page: () => const ResetIdentityPage(),
    );
  }

  Future<void> resetWithPassword(WidgetTester tester) async {
    await tapOn(tester, key('reset.ownPassword'));
    await _typePassword(tester, _password);
    await tapOn(tester, key('recovery.set'));
  }

  pageGolden(
    'reset_identity_reused',
    core: () => MockUsirApp(phone: _phone()),
    page: () => const RecoveryPasswordPage(startsOver: true),
    act: (tester) async {
      await _typePassword(tester, _present);
      await tapOn(tester, key('recovery.set'));
    },
  );

  pageGolden(
    'reset_identity_verify',
    core: () => MockUsirApp(phone: _phone()),
    page: () => const ResetIdentityPage(),
    act: resetWithPassword,
  );

  pageGolden(
    'reset_identity_done',
    core: () => MockUsirApp(phone: _phone()),
    page: () => const ResetIdentityPage(),
    act: (tester) async {
      await resetWithPassword(tester);
      await _giveCode(tester);
    },
  );

  pageGolden(
    'reset_identity_done_key',
    core: () => MockUsirApp(phone: _phone(isKeyIdentity: true)),
    page: () => const ResetIdentityPage(),
    act: (tester) async {
      await tapOn(tester, key('reset.go'));
      await tapOn(tester, agree);
    },
  );

  testWidgets('comes with a new recovery key', (tester) async {
    final phone = _phone(recovery: RecoveryState.key);
    final system = await _start(tester, phone);
    expect(find.text('原来的恢复密钥作废'), findsOneWidget);
    await tapOn(tester, key('reset.makeKey'));
    expect(system.ownerReasons, ['重新设置加密']);
    final shown = tester.widget<MadeUpSecret>(key('recovery.key')).secret;
    await typeInto(tester, key('recovery.end'), shown.split(' ').last);
    await tapOn(tester, key('recovery.set'));

    // The user still has to show that the account is theirs.
    expect(find.byType(CodeReauthPage), findsOneWidget);
    expect(find.textContaining('不能撤回'), findsOneWidget);
    _expectAsBefore(phone);
    expect(phone.recoverySecret, _present);

    await _giveCode(tester);
    _expectNew(phone, RecoveryState.key);
    expect(phone.recoverySecret, shown);
    expect(_done, findsOneWidget);
    expect(find.byType(RecoveryKeyPage), findsNothing);
  });

  testWidgets('or with a password that is not the one from before', (
    tester,
  ) async {
    final phone = _phone();
    await _start(tester, phone);
    await tapOn(tester, key('reset.ownPassword'));
    await _typePassword(tester, _present);
    await tapOn(tester, key('recovery.set'));
    final why = find.text('这个密码以前用过，或者恢复时试过，不能再用。换一个新的。');
    final fine = find.text('这个密码可以用');
    expect(why, findsOneWidget);
    expect(fine, findsNothing);
    expect(find.byType(CodeReauthPage), findsNothing);
    _expectAsBefore(phone);

    // It is the same one with a space behind it.
    await _typePassword(tester, '$_present ');
    expect(fine, findsNothing);

    await _typePassword(tester, _password);
    expect(why, findsNothing);
    expect(fine, findsOneWidget);
    await tapOn(tester, key('recovery.set'));
    await _giveCode(tester);
    _expectNew(phone, RecoveryState.password);
    expect(phone.recoverySecret, _password);
    expect(_done, findsOneWidget);
  });

  testWidgets('whoever turns back before the end has changed nothing', (
    tester,
  ) async {
    final phone = _phone();
    await _start(tester, phone);
    await resetWithPassword(tester);
    await goBack(tester);
    expect(find.byType(RecoveryPasswordPage), findsOneWidget);
    await goBack(tester);
    expect(find.byType(ResetIdentityPage), findsOneWidget);
    expect(_done, findsNothing);
    _expectAsBefore(phone);
    expect(phone.recoverySecret, _present);
  });

  testWidgets('says nothing about a recovery key that is not there', (
    tester,
  ) async {
    await _start(tester, _phone(recovery: RecoveryState.missing));
    expect(find.text('原来的恢复密钥作废'), findsNothing);
    expect(find.text('服务器上的旧消息打不开了'), findsOneWidget);
  });

  for (final isKeyIdentity in [false, true]) {
    final whose = isKeyIdentity ? 'key identity' : 'regular account';
    testWidgets('says what becomes of the earlier messages of a $whose', (
      tester,
    ) async {
      final phone = _phone(isKeyIdentity: isKeyIdentity);
      await _start(tester, phone);
      final stay = find.text('以前的消息照常能看');
      final gone = find.text(isKeyIdentity ? '服务器上的旧消息可能打不开' : '服务器上的旧消息打不开了');
      for (final encryption in EncryptionState.values) {
        phone.updateSecurity(encryption: encryption);
        await settle(tester);
        final isReady = encryption == EncryptionState.ready;
        expect(stay, isReady ? findsOneWidget : findsNothing);
        expect(gone, isReady ? findsNothing : findsOneWidget);
      }
    });
  }

  testWidgets('nobody else gets further, with the phone in their hands', (
    tester,
  ) async {
    for (final (isKeyIdentity, buttons) in [
      (false, ['reset.makeKey', 'reset.ownPassword']),
      (true, ['reset.go']),
    ]) {
      final phone = _phone(isKeyIdentity: isKeyIdentity);
      final system = await _start(tester, phone);
      system.owner = OwnerCheck.closed;
      for (final button in buttons) {
        await tapOn(tester, key(button));
        expect(key(button), findsOneWidget);
        expect(agree, findsNothing);
      }
      expect(system.ownerReasons, hasLength(buttons.length));
      _expectAsBefore(phone);
    }
  });

  testWidgets('a suspended account can do it, too', (tester) async {
    final phone = _phone()..suspend(MockPhone.suspension());
    await _start(tester, phone);
    await resetWithPassword(tester);
    await _giveCode(tester);
    _expectNew(phone, RecoveryState.password);
    expect(_done, findsOneWidget);
  });

  group('for a key identity', () {
    testWidgets('it is done once the user says so', (tester) async {
      final phone = _phone(isKeyIdentity: true);
      await _start(tester, phone);
      expect(find.textContaining('恢复密钥'), findsNothing);
      await tapOn(tester, key('reset.go'));
      await tapOn(tester, refuse);
      _expectAsBefore(phone);

      await tapOn(tester, key('reset.go'));
      await tapOn(tester, agree);
      _expectNew(phone, RecoveryState.identityBackup);
      expect(_done, findsOneWidget);
    });

    testWidgets('it can be tried again after the server did not answer', (
      tester,
    ) async {
      final phone = _phone(isKeyIdentity: true)
        ..serverError = MockErrors.offline;
      await _start(tester, phone);
      await tapOn(tester, key('reset.go'));
      await tapOn(tester, agree);
      expect(find.textContaining('网络'), findsOneWidget);
      _expectAsBefore(phone);

      phone.serverError = null;
      await tapOn(tester, key('reset.go'));
      await tapOn(tester, agree);
      expect(_done, findsOneWidget);
    });

    testWidgets('it does not help when somebody has the key', (tester) async {
      await _start(tester, _phone(isKeyIdentity: true));
      expect(find.text('密钥可能在别人手里？'), findsOneWidget);
      await tapOn(tester, key('reset.replaceKey'));
      expect(find.byType(ReplaceKeyPage), findsOneWidget);
      expect(find.byType(ResetIdentityPage), findsNothing);
    });

    testWidgets('nobody can start it once somebody is known to have the key', (
      tester,
    ) async {
      final phone = _phone(isKeyIdentity: true);
      await _start(tester, phone);
      phone.updateSecurity(
        alerts: [SecurityAlert.keyLeaked, SecurityAlert.identityReplaced],
      );
      await settle(tester);
      expect(key('reset.go'), findsNothing);
      expect(find.text('有人换过这个账号的密钥'), findsOneWidget);
      await tapOn(tester, key('alert.replaceKey'));
      expect(find.byType(ReplaceKeyPage), findsOneWidget);
      expect(find.byType(ResetIdentityPage), findsNothing);
    });

    testWidgets('it waits for the end of a suspension', (tester) async {
      final phone = _phone(isKeyIdentity: true)
        ..suspend(MockPhone.suspension());
      await _start(tester, phone);
      expect(find.text('重新设置加密'), findsOneWidget);
      expect(find.textContaining('账号暂停的时候，服务器不让改'), findsOneWidget);
      expect(key('reset.go'), findsNothing);
      phone.suspend(null);
      await settle(tester);
      expect(key('reset.go'), findsOneWidget);
    });

    testWidgets('it takes another key once the key was replaced', (
      tester,
    ) async {
      final phone = _phone(isKeyIdentity: true);
      phone.serverKeys[phone.session.value.userId!] = [1, phone.key!];
      await _start(tester, phone);
      await tapOn(tester, key('reset.go'));
      await tapOn(tester, agree);
      expect(find.textContaining('再更换一次密钥'), findsOneWidget);
      expect(key('reset.replaceKey'), findsOneWidget);
      _expectAsBefore(phone);
    });
  });
}
