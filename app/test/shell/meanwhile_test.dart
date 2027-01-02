// SPDX-License-Identifier: AGPL-3.0-only

// What the user does with their account can take some time. What they open
// meanwhile, by a notification or a link, stays in front of them, and the page
// that waited closes or goes on below.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/mock/mock_auth.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_settings.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/keys/account_backup.dart';
import 'package:usir_app/features/keys/key_backup_page.dart';
import 'package:usir_app/features/keys/key_file_page.dart';
import 'package:usir_app/features/keys/key_quiz_page.dart';
import 'package:usir_app/features/keys/key_words_check_page.dart';
import 'package:usir_app/features/keys/key_words_page.dart';
import 'package:usir_app/features/keys/replace_key_page.dart';
import 'package:usir_app/features/me/name_page.dart';
import 'package:usir_app/features/messages/person_page.dart';
import 'package:usir_app/features/recovery/recovery_page.dart';
import 'package:usir_app/features/scan/scan_page.dart';
import 'package:usir_app/features/security/log_out_page.dart';
import 'package:usir_app/features/security/set_login_guard_page.dart';

import '../support/fake_system.dart';
import '../support/opened_page.dart';
import '../support/page_goldens.dart';
import '../support/taps.dart';

void main() {
  testWidgets('a new name', (tester) async {
    final core = _LateCore(MockPhone.regular());
    await pumpPage(tester, core, const NamePage(current: null));
    await typeInto(tester, key('name.field'), '阿满');
    await tapOn(tester, key('name.save'));
    await goOnMeanwhile(tester, core.answer);
    expect(belowPage, findsOneWidget);
    expect(core.phone.profile.value!.name, '阿满');
  });

  testWidgets('a login passphrase', (tester) async {
    final core = _LateCore(MockPhone.regular());
    await pumpPage(tester, core, const SetLoginGuardPage(changes: false));
    for (final field in ['guard.typed', 'guard.again']) {
      await typeInto(tester, key(field), 'correct horse battery');
    }
    await tapOn(tester, key('guard.go'));
    await goOnMeanwhile(tester, core.answer);
    expect(belowPage, findsOneWidget);
  });

  testWidgets('logging out', (tester) async {
    final core = _LateCore(MockPhone.regular());
    await pumpPage(tester, core, const LogOutPage());
    await tapOn(tester, key('logOut.go'));
    await goOnMeanwhile(tester, core.answer);
    expect(belowPage, findsOneWidget);
    expect(core.session.value.phase, SessionPhase.readOnly);
  });

  testWidgets('putting the recovery off', (tester) async {
    final core = _LateCore(MockPhone.regular(recovery: RecoveryState.missing));
    await pumpPage(
      tester,
      core,
      const ChangeRecoveryPage(has: RecoveryState.missing, isReminder: true),
    );
    await tapOn(tester, key('recovery.later'));
    await goOnMeanwhile(tester, core.answer);
    expect(belowPage, findsOneWidget);
  });

  testWidgets('a new recovery password', (tester) async {
    final core = _LateCore(MockPhone.regular(recovery: RecoveryState.missing));
    await pumpPage(
      tester,
      core,
      const ChangeRecoveryPage(has: RecoveryState.missing),
    );
    await tapOn(tester, key('recovery.ownPassword'));
    for (final field in ['newPassword.typed', 'newPassword.again']) {
      await typeInto(tester, key(field), 'correct horse battery');
    }
    await tapOn(tester, key('recovery.set'));
    // The page for it closes, and the one that had opened it.
    await goOnMeanwhile(tester, core.answer);
    expect(belowPage, findsOneWidget);
  });

  testWidgets('the check of a backup', (tester) async {
    final core = _LateCore(MockPhone.keyIdentity(key: 5));
    await pumpPage(tester, core, const KeyWordsCheckPage());
    await typeInto(tester, key('keys.mnemonic'), MockMnemonics.text(5));
    await tapOn(tester, key('keys.checkWords'));
    await goOnMeanwhile(
      tester,
      core.answer,
      act: () => tapOn(tester, key('dialog.ok')),
    );
    expect(belowPage, findsOneWidget);
  });

  testWidgets('a new key file', (tester) async {
    const password = 'correct horse battery';
    final core = _LateCore(MockPhone.keyIdentity(key: 5));
    await pumpPage(
      tester,
      core,
      KeyFilePage(job: accountKeyFile(core.securityApi)),
    );
    for (final field in ['newPassword.typed', 'newPassword.again']) {
      await typeInto(tester, key(field), password);
    }
    await tapOn(tester, key('keyFile.save'));
    final system = systemOf(tester);
    system.choice = system.kept.keys.single;
    await tapOn(tester, key('keyFile.pick'));
    await typeInto(tester, key('keyFile.password'), password);
    await tapOn(tester, key('keyFile.check'));
    // The page for the check closes, and the one that had opened it.
    await goOnMeanwhile(
      tester,
      core.answer,
      act: () => tapOn(tester, key('dialog.ok')),
    );
    expect(belowPage, findsOneWidget);
  });

  group('the quiz about a new key', () {
    /// Answers it, and goes back from what was opened meanwhile.
    Future<void> answerWith(
      WidgetTester tester,
      List<String> Function(MockNewKey key) words,
    ) async {
      final phone = MockPhone.keyIdentity(key: 5)
        ..updateSecurity(keyReplacement: KeyReplacement.prepared);
      final core = _LateCore(phone);
      final newKey = _LateKey(phone, core.answer.future);
      core.securityApi.replacementKey = newKey;
      await pumpPage(tester, core, const ReplaceKeyPage());
      await tapOn(tester, key('replaceKey.open'));
      await tapOn(tester, key('keys.words'));
      await tapOn(tester, key('keys.written'));
      for (final (index, word) in words(newKey).indexed) {
        await typeInto(tester, key('keys.word.$index'), word);
      }
      await tapOn(tester, key('keys.check'));
      await goOnMeanwhile(tester, core.answer);
      expect(find.byType(KeyQuizPage), findsNothing);
    }

    testWidgets('with the right words', (tester) async {
      await answerWith(tester, (key) => key.quizAnswer);
      expect(find.byType(ReplaceKeyPage), findsOneWidget);
      expect(key('replaceKey.go'), findsOneWidget);
      await goBack(tester);
      expect(belowPage, findsOneWidget);
    });

    testWidgets('with others', (tester) async {
      await answerWith(tester, (key) => key.quizAnswer.reversed.toList());
      expect(find.byType(KeyWordsPage), findsOneWidget);
      await goBack(tester);
      expect(find.byType(KeyBackupPage), findsOneWidget);
    });
  });

  testWidgets('a code that the camera has seen', (tester) async {
    const code = 'https://usir.example/u#ada';
    final core = _LateCore(MockPhone.regular())
      ..links[code] = const LinkTarget.user(
        userId: '@ada:usir.example',
        serverName: 'usir.example',
        askFirst: false,
      );
    await pumpPage(tester, core, const ScanPage());
    systemOf(tester).showCode(code);
    await settle(tester);
    await goOnMeanwhile(tester, core.answer);
    expect(find.byType(PersonPage), findsOneWidget);
    await goBack(tester);
    expect(belowPage, findsOneWidget);
  });
}

/// A core library that takes as long as the test likes.
class _LateCore extends MockUsirApp {
  _LateCore(MockPhone phone) : this._(phone, Completer<void>());

  _LateCore._(MockPhone phone, this.answer)
    : super(
        phone: phone,
        auth: _LateAuth(answer.future),
        settings: _LateSettings(answer.future),
        security: _LateSecurity(answer.future),
      );

  /// What its answers wait for.
  final Completer<void> answer;

  @override
  Future<LinkTarget> openLink({
    required String link,
    required LinkEntry entry,
  }) async {
    await answer.future;
    return super.openLink(link: link, entry: entry);
  }
}

class _LateAuth extends MockAuthApi {
  _LateAuth(this._answer);

  final Future<void> _answer;

  @override
  Future<Reauth?> setLoginGuard({required String passphrase}) async {
    await _answer;
    return super.setLoginGuard(passphrase: passphrase);
  }

  @override
  Future<void> logOut({required bool keepMessages}) async {
    await _answer;
    return super.logOut(keepMessages: keepMessages);
  }
}

class _LateSettings extends MockSettingsApi {
  _LateSettings(this._answer);

  final Future<void> _answer;

  @override
  Future<void> setName({String? name}) async {
    await _answer;
    return super.setName(name: name);
  }
}

class _LateSecurity extends MockSecurityApi {
  _LateSecurity(this._answer);

  final Future<void> _answer;

  @override
  Future<void> dismissAlert({required SecurityAlert alert}) async {
    await _answer;
    return super.dismissAlert(alert: alert);
  }

  @override
  Future<void> setRecovery({required String secret}) async {
    await _answer;
    return super.setRecovery(secret: secret);
  }

  @override
  Future<KeyBackupCheck> checkMnemonicBackup({required String mnemonic}) async {
    await _answer;
    return super.checkMnemonicBackup(mnemonic: mnemonic);
  }

  @override
  Future<KeyBackupCheck> checkKeyFile({
    required String path,
    required String password,
  }) async {
    await _answer;
    return super.checkKeyFile(path: path, password: password);
  }
}

class _LateKey extends MockNewKey {
  _LateKey(MockPhone phone, this._answer)
    : super(phone: phone, userId: phone.session.value.userId!, key: 7);

  final Future<void> _answer;

  @override
  Future<bool> answerQuiz({required List<String> words}) async {
    await _answer;
    return super.answerQuiz(words: words);
  }
}
