// SPDX-License-Identifier: AGPL-3.0-only

// Deleting the account: what the user learns before, who can do it, and
// what is left on the phone.

@TestOn('linux')
library;

import 'dart:async';

import 'package:clock/clock.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_auth.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/account/code_reauth_page.dart';
import 'package:usir_app/features/account/service_reauth_page.dart';
import 'package:usir_app/features/account/welcome_page.dart';
import 'package:usir_app/features/backup/export_backup_page.dart';
import 'package:usir_app/features/communities/community_page.dart';
import 'package:usir_app/features/me/me_page.dart';
import 'package:usir_app/features/security/account_deleted_page.dart';
import 'package:usir_app/features/security/delete_account_page.dart';
import 'package:usir_app/generated/usir_error_codes.g.dart';
import 'package:usir_app/shell/home_tabs.dart';
import 'package:usir_app/shell/system_services.dart';

import '../../support/fake_system.dart';
import '../../support/opened_page.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import '../account/pages.dart';

const _guard = 'four unrelated words';

MockUsirApp _keyIdentity() => MockUsirApp(phone: MockPhone.keyIdentity(key: 1));

/// Opens the whole app on [core], and in it the page.
Future<void> _open(WidgetTester tester, MockUsirApp core) async {
  await startApp(tester, core);
  await tapOn(tester, key('tab.me'));
  await tapOn(tester, key('me.delete'));
  expect(find.byType(DeleteAccountPage), findsOneWidget);
}

/// Has the code sent, and gives the right one.
Future<void> _giveCode(WidgetTester tester) async {
  await tapOn(tester, key('reauth.send'));
  await typeInto(tester, key('code.field'), MockCodeCheck.code);
}

/// Closes the last page of all.
Future<void> _done(WidgetTester tester) async {
  await tapOn(tester, key('deleted.done'));
  expect(find.byType(AccountDeletedPage), findsNothing);
  expect(find.byType(DeleteAccountPage), findsNothing);
}

/// A server that answers only when the test says so, with the account gone
/// before or after.
class _SlowAuth extends MockAuthApi {
  _SlowAuth({required this.goneFirst});

  final bool goneFirst;
  final answer = Completer<void>();

  Future<void> _delete() async {
    if (goneFirst) this.phone.removeAccount();
    await answer.future;
  }

  @override
  Future<Reauth?> deleteAccount({required bool keepMessages}) async {
    if (this.phone.key != null) {
      await _delete();
      return null;
    }
    return MockReauth(_delete, phone: this.phone);
  }
}

void main() {
  setUpGoldens();

  pageGolden(
    'delete_account',
    core: () => MockUsirApp(phone: MockPhone.regular()),
    page: () => const DeleteAccountPage(),
  );

  pageGolden(
    'delete_account_owns',
    core: demoCore,
    page: () => const DeleteAccountPage(),
  );

  pageGolden(
    'delete_account_key',
    core: _keyIdentity,
    page: () => const DeleteAccountPage(),
    act: (tester) => tapOn(tester, key('messages.delete')),
  );

  pageGolden(
    'delete_account_sure',
    core: _keyIdentity,
    page: () => const DeleteAccountPage(),
    act: (tester) => tapOn(tester, key('delete.go')),
  );

  pageGolden(
    'delete_account_guard',
    core: () {
      final phone = MockPhone.regular();
      phone.account!.loginGuard = _guard;
      return MockUsirApp(phone: phone);
    },
    page: () => const DeleteAccountPage(),
    act: (tester) async {
      await tapOn(tester, key('delete.go'));
      await _giveCode(tester);
    },
  );

  pageGolden(
    'account_deleted',
    core: MockUsirApp.new,
    page: () => const AccountDeletedPage(kept: true, withApple: false),
  );

  pageGolden(
    'account_deleted_apple',
    core: MockUsirApp.new,
    page: () => const AccountDeletedPage(kept: false, withApple: true),
  );

  testWidgets('the messages stay, to read, unless the user wants them gone', (
    tester,
  ) async {
    final core = MockUsirApp(phone: MockPhone.regular());
    await _open(tester, core);
    expect(find.textContaining('其他服务器上已有的副本删不掉'), findsOneWidget);
    expect(find.textContaining('谁也不能再注册它'), findsOneWidget);
    await tapOn(tester, key('delete.go'));
    expect(find.byType(CodeReauthPage), findsOneWidget);
    expect(core.phone.deactivated, isEmpty);

    await _giveCode(tester);
    expect(core.phone.deactivated, ['@umockaccountaaaa:usir.test']);
    expect(core.session.value.phase, SessionPhase.readOnly);
    expect(core.session.value.reason, SessionReason.accountDeleted);
    expect(find.byType(AccountDeletedPage), findsOneWidget);
    expect(find.textContaining('聊天记录还在，只能看'), findsOneWidget);
    expect(key('deleted.apple'), findsNothing);

    await _done(tester);
    expect(find.byType(MePage), findsOneWidget);
    expect(key('me.delete'), findsNothing);
    expect(key('me.remove'), findsOneWidget);
  });

  testWidgets('nothing is left when the user wants that', (tester) async {
    final core = MockUsirApp(phone: MockPhone.regular());
    await _open(tester, core);
    await tapOn(tester, key('messages.delete'));
    await tapOn(tester, key('delete.go'));
    await _giveCode(tester);
    expect(core.session.value.phase, SessionPhase.signedOut);
    expect(find.byType(AccountDeletedPage), findsOneWidget);
    expect(find.textContaining('聊天记录也删掉了'), findsOneWidget);
    await _done(tester);
    expect(find.byType(WelcomePage), findsOneWidget);
  });

  testWidgets('a backup file comes before that', (tester) async {
    await _open(tester, MockUsirApp(phone: MockPhone.regular()));
    expect(find.textContaining('账号没有了，这个文件也打得开'), findsOneWidget);
    await tapOn(tester, key('backup.first'));
    expect(find.byType(ExportBackupPage), findsOneWidget);
    await goBack(tester);
    expect(find.byType(DeleteAccountPage), findsOneWidget);
  });

  testWidgets('whoever goes back still has the account', (tester) async {
    final core = MockUsirApp(phone: MockPhone.regular());
    await _open(tester, core);
    await tapOn(tester, key('delete.go'));
    await tapOn(tester, key('reauth.send'));
    await typeInto(tester, key('code.field'), '000000');
    expect(find.textContaining('验证码不对'), findsOneWidget);
    await goBack(tester);
    expect(find.byType(DeleteAccountPage), findsOneWidget);
    expect(find.byType(AccountDeletedPage), findsNothing);
    expect(core.session.value.phase, SessionPhase.signedIn);
    expect(canTap(tester, key('delete.go')), isTrue);
  });

  testWidgets('the login passphrase is needed, too', (tester) async {
    final phone = MockPhone.regular();
    phone.account!.loginGuard = _guard;
    await _open(tester, MockUsirApp(phone: phone));
    await tapOn(tester, key('delete.go'));
    await _giveCode(tester);
    expect(find.textContaining('注销也要用它'), findsOneWidget);
    expect(phone.deactivated, isEmpty);

    await tapOn(tester, key('code.guardForgotten'));
    expect(find.textContaining('收一次验证码就能更改或者关掉口令'), findsOneWidget);
    await tapOn(tester, key('dialog.ok'));

    await typeInto(tester, key('code.guard'), 'a wrong guess');
    await tapOn(tester, key('code.go'));
    expect(phone.deactivated, isEmpty);
    expect(find.textContaining('口令不对'), findsOneWidget);

    await typeInto(tester, key('code.guard'), _guard);
    await tapOn(tester, key('code.go'));
    expect(phone.deactivated, hasLength(1));
    expect(find.byType(AccountDeletedPage), findsOneWidget);
  });

  testWidgets('Apple keeps a list that only the user can change', (
    tester,
  ) async {
    final core = MockUsirApp(
      phone: MockPhone.regular(
        loginIdentity: const LoginIdentity.apple(email: 'me@example.org'),
      ),
    );
    await _open(tester, core);
    await tapOn(tester, key('messages.delete'));
    await tapOn(tester, key('delete.go'));
    expect(find.byType(ServiceReauthPage), findsOneWidget);
    await tapOn(tester, key('service.go'));
    expect(core.session.value.phase, SessionPhase.signedOut);
    expect(find.textContaining('Apple 那边仍然记着'), findsOneWidget);
    await tapOn(tester, key('deleted.apple'));
    expect(systemOf(tester).opened, ['https://support.apple.com/zh-cn/102571']);
    await _done(tester);
    expect(find.byType(WelcomePage), findsOneWidget);
  });

  testWidgets('a key identity needs the owner of the phone, who is sure', (
    tester,
  ) async {
    final core = _keyIdentity();
    await _open(tester, core);
    expect(find.textContaining('你的密钥在这台服务器上不能再注册账号'), findsOneWidget);
    final system = systemOf(tester)..owner = OwnerCheck.closed;
    await tapOn(tester, key('delete.go'));
    expect(system.ownerReasons, ['注销账号']);
    expect(find.text('真的要注销吗？'), findsNothing);
    expect(core.phone.deactivated, isEmpty);

    system.owner = OwnerCheck.confirmed;
    await tapOn(tester, key('delete.go'));
    await tapOn(tester, refuse);
    expect(core.phone.deactivated, isEmpty);

    await tapOn(tester, key('delete.go'));
    await tapOn(tester, agree);
    expect(core.phone.deactivated, hasLength(1));
    expect(core.phone.key, isNull);
    expect(core.session.value.phase, SessionPhase.readOnly);
    expect(find.byType(AccountDeletedPage), findsOneWidget);
    await _done(tester);
    expect(find.byType(HomeTabs), findsOneWidget);
  });

  testWidgets('a key identity can delete the messages, too', (tester) async {
    final core = _keyIdentity();
    await _open(tester, core);
    await tapOn(tester, key('messages.delete'));
    await tapOn(tester, key('delete.go'));
    await tapOn(tester, agree);
    expect(core.session.value.phase, SessionPhase.signedOut);
    expect(find.byType(AccountDeletedPage), findsOneWidget);
    await _done(tester);
    expect(find.byType(WelcomePage), findsOneWidget);
  });

  testWidgets('communities have to go first', (tester) async {
    await _open(tester, demoCore(hasNews: false));
    expect(find.text('名下还有 1 个社群'), findsOneWidget);
    await tester.scrollUntilVisible(key('delete.go'), 200);
    expect(canTap(tester, key('delete.go')), isFalse);
    await tester.scrollUntilVisible(keyStarting('delete.owned.'), -200);
    await tapOn(tester, keyStarting('delete.owned.'));
    expect(find.byType(CommunityPage), findsOneWidget);
  });

  testWidgets('a suspended account learns what it gives up', (tester) async {
    final core = MockUsirApp(phone: MockPhone.regular());
    core.phone.suspend(MockPhone.suspension());
    await _open(tester, core);
    final notice = key('delete.suspended');
    expect(
      find.descendant(of: notice, matching: find.textContaining('申诉成功也恢复不了')),
      findsOneWidget,
    );

    // Once the time to appeal is over there is nothing left to lose.
    final past = clock.now().subtract(const Duration(days: 31));
    core.phone.suspend(withClock(Clock.fixed(past), MockPhone.suspension));
    await settle(tester);
    expect(notice, findsNothing);
    core.phone.suspend(MockPhone.suspension());
    await settle(tester);
    expect(notice, findsOneWidget);
    core.phone.suspend(null);
    await settle(tester);
    expect(notice, findsNothing);

    // It is up to the user.
    core.phone.suspend(MockPhone.suspension());
    await settle(tester);
    await tapOn(tester, key('delete.go'));
    await _giveCode(tester);
    expect(find.byType(AccountDeletedPage), findsOneWidget);
  });

  testWidgets('a suspended account cannot hand over what it owns', (
    tester,
  ) async {
    final core = demoCore(hasNews: false);
    core.phone.suspend(MockPhone.suspension());
    await _open(tester, core);
    expect(find.textContaining('账号暂停的时候这两样都做不了'), findsOneWidget);
    core.phone.suspend(null);
    await settle(tester);
    expect(find.text('先转让给别人，或者解散，才能注销。'), findsOneWidget);
  });

  testWidgets('the server knows of one that this phone does not', (
    tester,
  ) async {
    final core = MockUsirApp(phone: MockPhone.regular());
    core.authApi.ownsCommunities = () => true;
    await _open(tester, core);
    await tapOn(tester, key('delete.go'));
    await _giveCode(tester);
    expect(find.textContaining('这个账号名下还有社群'), findsOneWidget);

    core.authApi.ownsCommunities = () => throw const UsirError(
      kind: ErrorKind.conflict,
      code: UsirErrorCodes.authOwnsCommunities,
      message: 'the account owns communities (test)',
      params: ErrorParams(count: 2),
    );
    await tapOn(tester, key('code.go'));
    expect(find.textContaining('名下还有 2 个社群'), findsOneWidget);

    // The user hands them over on another device, and tries once more.
    core.authApi.ownsCommunities = () => false;
    await tapOn(tester, key('code.go'));
    expect(find.byType(AccountDeletedPage), findsOneWidget);
  });

  testWidgets('no way to the server, and then there is', (tester) async {
    final core = MockUsirApp(phone: MockPhone.regular());
    await _open(tester, core);
    core.phone.serverError = MockErrors.offline;
    await tapOn(tester, key('delete.go'));
    expect(find.textContaining('网络'), findsOneWidget);
    core.phone.serverError = null;
    await tapOn(tester, key('delete.go'));
    expect(find.byType(CodeReauthPage), findsOneWidget);
  });

  group('the phone finds out later that it is done', () {
    Future<MockUsirApp> start(WidgetTester tester, String messages) async {
      final core = MockUsirApp(phone: MockPhone.regular());
      await _open(tester, core);
      await tapOn(tester, key(messages));
      core.phone.serverError = MockErrors.offline;
      await tapOn(tester, key('delete.go'));
      expect(find.textContaining('网络'), findsOneWidget);
      core.phone.serverError = null;
      return core;
    }

    testWidgets('with nothing left here', (tester) async {
      final core = await start(tester, 'messages.delete');
      core.phone.endSession(SessionReason.accountDeleted, keepMessages: false);
      await settle(tester);
      expect(find.byType(DeleteAccountPage), findsNothing);
      expect(find.byType(WelcomePage), findsOneWidget);
      expect(find.textContaining('账号已经注销'), findsOneWidget);
    });

    testWidgets('and the user tries again', (tester) async {
      final core = await start(tester, 'messages.keep');
      core.phone.endSession(SessionReason.accountDeleted);
      await settle(tester);
      await tapOn(tester, key('delete.go'));
      expect(find.byType(AccountDeletedPage), findsOneWidget);
      await _done(tester);
      expect(find.byType(HomeTabs), findsOneWidget);
      expect(core.session.value.reason, SessionReason.accountDeleted);
    });
  });

  group('tells the end of it', () {
    Future<_SlowAuth> start(
      WidgetTester tester,
      MockPhone phone, {
      required bool goneFirst,
    }) async {
      final auth = _SlowAuth(goneFirst: goneFirst);
      await _open(tester, MockUsirApp(phone: phone, auth: auth));
      await tapOn(tester, key('messages.delete'));
      await tapOn(tester, key('delete.go'));
      if (phone.key == null) {
        await _giveCode(tester);
      } else {
        await tapOn(tester, agree);
      }
      expect(find.byType(AccountDeletedPage), findsNothing);
      return auth;
    }

    for (final (name, phone) in [
      ('regular account', MockPhone.regular),
      ('key identity', MockPhone.keyIdentity),
    ]) {
      testWidgets('when the $name is gone before the answer', (tester) async {
        final auth = await start(tester, phone(), goneFirst: true);
        expect(find.byType(WelcomePage), findsOneWidget);
        auth.answer.complete();
        await settle(tester);
        expect(find.byType(AccountDeletedPage), findsOneWidget);
        await _done(tester);
        expect(find.byType(WelcomePage), findsOneWidget);
      });

      testWidgets('and when the $name goes after it', (tester) async {
        final auth = await start(tester, phone(), goneFirst: false);
        auth.answer.complete();
        await settle(tester);
        expect(find.byType(AccountDeletedPage), findsOneWidget);
        auth.phone.removeAccount();
        await settle(tester);
        expect(find.byType(AccountDeletedPage), findsOneWidget);
        await _done(tester);
        expect(find.byType(WelcomePage), findsOneWidget);
      });
    }
  });
}
