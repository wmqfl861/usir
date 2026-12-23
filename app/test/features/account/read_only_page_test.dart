// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/mock/mock_auth.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/account/code_page.dart';
import 'package:usir_app/features/account/read_only_page.dart';
import 'package:usir_app/features/account/service_page.dart';
import 'package:usir_app/features/account/welcome_page.dart';
import 'package:usir_app/features/backup/backup_page.dart';
import 'package:usir_app/features/keys/key_log_in_page.dart';
import 'package:usir_app/features/moving/bring_over_page.dart';
import 'package:usir_app/features/security/remove_account_page.dart';
import 'package:usir_app/shell/home_tabs.dart';

import '../../support/fake_system.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import 'pages.dart';

const _userId = '@umockaccountaaaa:$official';

/// A phone that keeps the messages of a regular account, which cannot be
/// used on it for [reason].
MockUsirApp _regular(
  SessionReason reason, {
  LoginIdentity login = const LoginIdentity.email(address: address),
  String userId = _userId,
  MockAuthApi? auth,
}) => MockUsirApp(
  auth: auth,
  phone: MockPhone.regular(userId: userId, loginIdentity: login)
    ..endSession(reason),
);

/// The same for the key identity with the first key of the mock.
MockUsirApp _keyIdentity(SessionReason reason) {
  final phone = MockPhone.keyIdentity(server: official);
  // Only a login that has to be done once more leaves the key here.
  if (reason != SessionReason.logInAgain) phone.key = null;
  return MockUsirApp(phone: phone..endSession(reason));
}

/// Starts the app on [core] and opens the page from the banner.
Future<void> _open(WidgetTester tester, MockUsirApp core) async {
  await startApp(tester, core);
  await tapOn(tester, key('tab.me'));
  await tapOn(tester, key('banner.readOnly'));
  expect(find.byType(ReadOnlyPage), findsOneWidget);
}

/// The account is back, and nothing but the tabs is left on the screen.
void _expectBack(MockUsirApp core) {
  expect(core.session.value.phase, SessionPhase.signedIn);
  expect(find.byType(HomeTabs), findsOneWidget);
  expect(find.byType(ReadOnlyPage), findsNothing);
  expect(key('banner.readOnly'), findsNothing);
}

/// Cannot say how the account logs in until [works].
class _ForgetfulAuth extends MockAuthApi {
  bool works = false;

  @override
  Future<LoginIdentity?> loginIdentity() async =>
      works ? super.loginIdentity() : throw MockErrors.archiveBusy;
}

void main() {
  setUpGoldens();

  for (final (name, core) in [
    ('read_only_logged_out', () => _regular(SessionReason.loggedOut)),
    ('read_only_device_gone', () => _regular(SessionReason.deviceGone)),
    ('read_only_key_here', () => _keyIdentity(SessionReason.logInAgain)),
    ('read_only_key_gone', () => _keyIdentity(SessionReason.deviceGone)),
    ('read_only_suspended', () => _regular(SessionReason.accountSuspended)),
    ('read_only_deleted', () => _regular(SessionReason.accountDeleted)),
  ]) {
    pageGolden(name, core: core, page: () => const ReadOnlyPage());
  }

  testWidgets('every reason has its own words', (tester) async {
    for (final (reason, banner, heading) in [
      (SessionReason.loggedOut, '你退出了登录，现在只能看', '你退出了登录'),
      (SessionReason.logInAgain, '要重新登录，才能收发消息', '要重新登录一次'),
      (SessionReason.deviceGone, '账号不在这台手机上登录了，现在只能看', '账号不在这台手机上了'),
      (SessionReason.accountDeleted, '账号已经注销，留下的记录只能看', '账号已经注销'),
      (SessionReason.accountSuspended, '账号被暂停了，只能收，不能发', '账号被暂停了'),
      (SessionReason.takeoverEnded, '上次登录没有做完，现在只能看', '上次登录没有做完'),
    ]) {
      final core = _regular(SessionReason.deviceGone);
      core.session.value = SessionState(
        phase: SessionPhase.readOnly,
        userId: _userId,
        reason: reason,
      );
      await startApp(tester, core);
      await tapOn(tester, key('tab.me'));
      expect(find.text(banner), findsOneWidget, reason: '$reason');
      await tapOn(tester, find.text(banner));
      expect(find.text(heading), findsOneWidget, reason: '$reason');
      expect(
        key('readOnly.logIn'),
        canLogInAgain(reason) ? findsOneWidget : findsNothing,
        reason: '$reason',
      );
    }
  });

  group('logs in again', () {
    testWidgets('with a code to the same address', (tester) async {
      final core = _regular(SessionReason.loggedOut);
      core.phone.account!.loginGuard = 'long enough';
      await _open(tester, core);
      expect(find.text(address), findsOneWidget);
      await tapOn(tester, key('readOnly.logIn'));
      expect(find.byType(CodePage), findsOneWidget);
      expect(find.textContaining(address), findsOneWidget);
      await typeInto(tester, key('code.field'), MockCodeCheck.code);
      // The login passphrase counts here as on any other phone.
      await typeInto(tester, key('code.guard'), 'long enough');
      await tapOn(tester, key('code.go'));
      _expectBack(core);
      expect(core.session.value.userId, _userId);
    });

    testWidgets('with a code to the same number', (tester) async {
      final core = _regular(
        SessionReason.loggedOut,
        login: const LoginIdentity.phone(number: '+8613800138000'),
      );
      // The last time it did not go through with it.
      core.session.value = const SessionState(
        phase: SessionPhase.readOnly,
        userId: _userId,
        reason: SessionReason.takeoverEnded,
      );
      await _open(tester, core);
      expect(find.text('+8613800138000'), findsOneWidget);
      await tapOn(tester, key('readOnly.logIn'));
      await typeInto(tester, key('code.field'), MockCodeCheck.code);
      _expectBack(core);
    });

    testWidgets('and takes the account over from the other phone', (
      tester,
    ) async {
      final core = _regular(SessionReason.deviceGone);
      core.phone.inUseElsewhere.add(_userId);
      await _open(tester, core);
      expect(find.textContaining('那就有人进了你的账号'), findsOneWidget);
      await tapOn(tester, key('readOnly.logIn'));
      await typeInto(tester, key('code.field'), MockCodeCheck.code);
      expect(find.byType(BringOverPage), findsOneWidget);
      expect(find.byType(CodePage), findsNothing);
      await tapOn(tester, key('moving.start'));
      await tapOn(tester, key('dialog.confirm'));
      _expectBack(core);
    });

    testWidgets('but not to an account that is gone', (tester) async {
      final core = _regular(SessionReason.deviceGone);
      core.phone.ownServer!.accounts.clear();
      await _open(tester, core);
      await tapOn(tester, key('readOnly.logIn'));
      await typeInto(tester, key('code.field'), MockCodeCheck.code);
      expect(find.textContaining('服务器上已经没有原来的账号了'), findsOneWidget);
      expect(core.session.value.phase, SessionPhase.readOnly);
    });

    testWidgets('but not in a way that the server has given up', (
      tester,
    ) async {
      final core = _regular(SessionReason.loggedOut);
      core.phone.ownServer!.update(loginMethods: [LoginMethod.google]);
      await _open(tester, core);
      await tapOn(tester, key('readOnly.logIn'));
      expect(find.textContaining('不再接受用邮箱登录'), findsOneWidget);
      expect(find.textContaining('请联系服务器的运营者'), findsOneWidget);
    });

    testWidgets('once the server answers', (tester) async {
      final core = _regular(SessionReason.loggedOut);
      core.phone.serverError = MockErrors.offline;
      await _open(tester, core);
      await tapOn(tester, key('readOnly.logIn'));
      expect(find.textContaining('连不上服务器'), findsOneWidget);
      core.phone.serverError = null;
      await tapOn(tester, key('readOnly.logIn'));
      expect(find.byType(CodePage), findsOneWidget);
    });

    testWidgets('once the phone knows how', (tester) async {
      final auth = _ForgetfulAuth();
      await _open(tester, _regular(SessionReason.loggedOut, auth: auth));
      expect(canTap(tester, key('readOnly.logIn')), isFalse);
      auth.works = true;
      await tapOn(tester, key('readOnly.retry'));
      expect(find.text(address), findsOneWidget);
      expect(canTap(tester, key('readOnly.logIn')), isTrue);
    });
  });

  group('logs in again with Google', () {
    const login = LoginIdentity.google(email: address);

    testWidgets('without a word about new accounts', (tester) async {
      final core = _regular(SessionReason.loggedOut, login: login);
      core.phone.ownServer!.inviteCodes = {'U7K2'};
      await _open(tester, core);
      await tapOn(tester, key('readOnly.logIn'));
      expect(find.byType(ServicePage), findsOneWidget);
      expect(key('login.inviteCode'), findsNothing);
      await tapOn(tester, key('service.go'));
      _expectBack(core);
    });

    testWidgets('but not to another account', (tester) async {
      final core = _regular(SessionReason.loggedOut, login: login);
      await _open(tester, core);
      systemOf(tester).serviceAccount = 'other@example.org';
      await tapOn(tester, key('readOnly.logIn'));
      await tapOn(tester, key('service.go'));
      expect(find.textContaining('刚才登录的不是原来那个 Google 账号'), findsOneWidget);
      expect(core.session.value.phase, SessionPhase.readOnly);
      systemOf(tester).serviceAccount = address;
      await tapOn(tester, key('service.go'));
      _expectBack(core);
    });

    testWidgets('on a page where no other way is offered', (tester) async {
      final core = _regular(SessionReason.loggedOut, login: login);
      await _open(tester, core);
      systemOf(tester).components.clear();
      await tapOn(tester, key('readOnly.logIn'));
      await tapOn(tester, key('service.go'));
      expect(key('service.openAgain'), findsOneWidget);
      expect(key('service.otherWay'), findsNothing);
      expect(find.textContaining('换一种方式'), findsNothing);
    });

    testWidgets('once the phone can open the page', (tester) async {
      final core = _regular(SessionReason.loggedOut, login: login);
      await _open(tester, core);
      final system = systemOf(tester)
        ..components.clear()
        ..hasBrowser = false;
      await tapOn(tester, key('readOnly.logIn'));
      await tapOn(tester, key('service.go'));
      expect(find.textContaining('先装一个能打开网页的 App，再试一次'), findsOneWidget);
      expect(key('service.otherWay'), findsNothing);
      system.hasBrowser = true;
      await tapOn(tester, key('service.go'));
      expect(system.loginPages, hasLength(1));
    });
  });

  group('a key identity', () {
    testWidgets('logs in again with the key that is still here', (
      tester,
    ) async {
      final core = _keyIdentity(SessionReason.logInAgain);
      await _open(tester, core);
      expect(find.textContaining('密钥还在这台手机上'), findsOneWidget);
      await tapOn(tester, key('readOnly.logIn'));
      _expectBack(core);
    });

    testWidgets('uses its backup when that key is damaged', (tester) async {
      final core = _keyIdentity(SessionReason.logInAgain);
      core.authApi.storedKeyError = MockSecurityErrors.keyIdentityUnreadable;
      await _open(tester, core);
      await tapOn(tester, key('readOnly.logIn'));
      expect(find.textContaining('手机上的密钥也坏了'), findsOneWidget);
      expect(key('readOnly.logIn'), findsNothing);
      await tapOn(tester, key('readOnly.backup'));
      expect(find.byType(KeyLogInPage), findsOneWidget);
      // It is no longer in the way.
      expect(core.authApi.storedKeyError, isNull);
      await typeInto(tester, key('keys.mnemonic'), MockMnemonics.text(0));
      await tapOn(tester, key('keys.logInWithWords'));
      _expectBack(core);
    });

    testWidgets('uses the new backup when its key was replaced', (
      tester,
    ) async {
      final core = _keyIdentity(SessionReason.logInAgain);
      core.phone.serverKeys[core.session.value.userId!] = [0, 1];
      await _open(tester, core);
      await tapOn(tester, key('readOnly.logIn'));
      expect(find.textContaining('这个账号换过密钥'), findsOneWidget);
      await tapOn(tester, key('readOnly.backup'));
      await typeInto(tester, key('keys.mnemonic'), MockMnemonics.text(1));
      await tapOn(tester, key('keys.logInWithWords'));
      _expectBack(core);
    });

    testWidgets('needs the backup of this account when the key is gone', (
      tester,
    ) async {
      final core = _keyIdentity(SessionReason.loggedOut);
      final other = MockPhone.accountOf(5, official);
      core.phone.serverKeys[other] = [5];
      await _open(tester, core);
      expect(find.textContaining('要用 12 个词'), findsOneWidget);
      await tapOn(tester, key('readOnly.logIn'));
      expect(find.byType(KeyLogInPage), findsOneWidget);
      await typeInto(tester, key('keys.mnemonic'), MockMnemonics.text(5));
      await tapOn(tester, key('keys.logInWithWords'));
      expect(find.textContaining('这份备份是另一个账号的'), findsOneWidget);
      await typeInto(tester, key('keys.mnemonic'), MockMnemonics.text(0));
      await tapOn(tester, key('keys.logInWithWords'));
      _expectBack(core);
    });

    testWidgets('has to replace its key when it was somebody else', (
      tester,
    ) async {
      await _open(tester, _keyIdentity(SessionReason.deviceGone));
      expect(find.textContaining('登录以后要更换密钥'), findsOneWidget);
      expect(find.textContaining('登录保护口令'), findsNothing);
    });
  });

  group('a suspended account', () {
    testWidgets('reads on the website how to appeal', (tester) async {
      await _open(tester, _regular(SessionReason.accountSuspended));
      expect(find.textContaining('不要自己注销账号'), findsOneWidget);
      await tapOn(tester, key('readOnly.appeal'));
      expect(systemOf(tester).opened, ['https://usir.example/appeals']);
    });

    testWidgets('asks the operator of a server that is not ours', (
      tester,
    ) async {
      await _open(
        tester,
        _regular(
          SessionReason.accountSuspended,
          userId: '@umockaccountaaaa:$own',
        ),
      );
      expect(find.textContaining('这台服务器不是我们运营的'), findsOneWidget);
      expect(find.textContaining('不要自己注销账号'), findsOneWidget);
      expect(key('readOnly.appeal'), findsNothing);
    });
  });

  testWidgets('the messages can be exported, whatever the reason', (
    tester,
  ) async {
    for (final reason in [
      SessionReason.loggedOut,
      SessionReason.logInAgain,
      SessionReason.deviceGone,
      SessionReason.accountDeleted,
      SessionReason.accountSuspended,
    ]) {
      await _open(tester, _regular(reason));
      await tapOn(tester, key('readOnly.export'));
      expect(find.byType(BackupPage), findsOneWidget, reason: reason.name);
    }
  });

  testWidgets('a deleted account makes room for another one', (tester) async {
    final core = _regular(SessionReason.accountDeleted);
    await _open(tester, core);
    await tapOn(tester, key('readOnly.remove'));
    expect(find.byType(RemoveAccountPage), findsOneWidget);
    await tapOn(tester, key('remove.go'));
    expect(core.session.value.phase, SessionPhase.signedOut);
    expect(find.byType(WelcomePage), findsOneWidget);
  });

  testWidgets('follows what the server says about the account', (tester) async {
    final core = _regular(SessionReason.loggedOut);
    core.phone.deactivated.add(_userId);
    await _open(tester, core);
    await tapOn(tester, key('readOnly.logIn'));
    await typeInto(tester, key('code.field'), MockCodeCheck.code);
    expect(find.textContaining('这个账号已经注销'), findsOneWidget);
    core.phone.endSession(SessionReason.accountDeleted);
    await settle(tester);
    await goBack(tester);
    expect(find.text('账号已经注销'), findsOneWidget);
    expect(key('readOnly.logIn'), findsNothing);
    expect(find.byType(NoticeCard), findsNothing);
  });
}
