// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:clock/clock.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';
import 'package:usir_app/core_api/mock/mock_auth.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/account/code_page.dart';
import 'package:usir_app/features/account/operator_contact.dart';
import 'package:usir_app/features/account/read_only_page.dart';
import 'package:usir_app/features/account/service_page.dart';
import 'package:usir_app/features/account/welcome_page.dart';
import 'package:usir_app/features/backup/backup_page.dart';
import 'package:usir_app/features/common/common.dart';
import 'package:usir_app/features/keys/key_log_in_page.dart';
import 'package:usir_app/features/me/me_page.dart';
import 'package:usir_app/features/moving/bring_over_page.dart';
import 'package:usir_app/features/security/remove_account_page.dart';
import 'package:usir_app/generated/usir_constants.g.dart';
import 'package:usir_app/shell/home_tabs.dart';

import '../../support/clipboard.dart';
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

/// A phone whose account the operator of its server suspended at
/// [pictureTime], and what they say about that.
MockUsirApp _suspended({
  ReportReason? reason,
  String? message,
  String userId = _userId,
}) {
  final suspension = withClock(
    Clock.fixed(pictureTime),
    () => MockPhone.suspension(reason: reason, message: message),
  );
  return MockUsirApp(
    phone: MockPhone.regular(userId: userId)..suspend(suspension),
  );
}

/// The same account when it is only here to be read since, for [reason]: the
/// operator has most likely closed it.
MockUsirApp _closed(SessionReason reason, {String userId = _userId}) =>
    _suspended(
      reason: ReportReason.scam,
      message: '你在“周末爬山”里发了三次假的报名链接。',
      userId: userId,
    )..phone.endSession(reason);

/// The same for the key identity with the first key of the mock.
MockUsirApp _keyIdentity(SessionReason reason) {
  final phone = MockPhone.keyIdentity(server: official);
  // Only a login that has to be done once more leaves the key here.
  if (reason != SessionReason.logInAgain) phone.key = null;
  return MockUsirApp(phone: phone..endSession(reason));
}

/// The regular account after a repair of its messages that has lost how it
/// logs in.
MockUsirApp _forgotten() =>
    _regular(SessionReason.loggedOut)..phone.loginIdentity = null;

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
    ('read_only_deleted', () => _regular(SessionReason.accountDeleted)),
    ('read_only_forgotten', _forgotten),
  ]) {
    pageGolden(name, core: core, page: () => const ReadOnlyPage());
  }

  pageGolden(
    'read_only_suspended',
    size: Size(phone.width, 900),
    core: () => _suspended(
      reason: ReportReason.scam,
      message: '你在“周末爬山”里发了三次假的报名链接。\n再发生一次就停用。',
    ),
    page: () => const ReadOnlyPage(),
  );
  for (final (name, reason) in [
    ('read_only_stopped', SessionReason.accountStopped),
    ('read_only_gone', SessionReason.accountGone),
  ]) {
    pageGolden(
      name,
      size: Size(phone.width, 960),
      core: () => _closed(reason),
      page: () => const ReadOnlyPage(),
    );
  }

  testWidgets('every reason has its own words', (tester) async {
    for (final (reason, banner, heading) in [
      (SessionReason.loggedOut, '你退出了登录，现在只能看', '你退出了登录'),
      (SessionReason.logInAgain, '要重新登录，才能收发消息', '要重新登录一次'),
      (SessionReason.deviceGone, '账号不在这台手机上登录了，现在只能看', '账号不在这台手机上了'),
      (SessionReason.accountStopped, '账号多半被运营者停用了，现在只能看', '账号多半被停用了'),
      (SessionReason.accountGone, '服务器上没有这个账号了，留下的记录只能看', '服务器上没有这个账号了'),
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
      expect(find.textContaining('那多半是有人进了你的账号'), findsOneWidget);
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

    testWidgets('but not where the server has stopped taking that', (
      tester,
    ) async {
      for (final (server, reason, asks) in [
        (own, SessionReason.loggedOut, true),
        // Here the page has said it further up.
        (own, SessionReason.accountStopped, true),
        (official, SessionReason.loggedOut, false),
      ]) {
        final core = _regular(reason, userId: '@umockaccountaaaa:$server');
        core.phone.servers[server]!.update(
          loginMethods: [LoginMethod.google],
          contact: ownContact,
        );
        await _open(tester, core);
        await tapOn(tester, key('readOnly.logIn'));
        expect(find.textContaining('不再接受用邮箱登录'), findsOneWidget);
        expect(
          find.text('help@example.org'),
          asks ? findsOneWidget : findsNothing,
          reason: '$server, ${reason.name}',
        );
      }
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
      expect(find.textContaining('手机上的密钥坏了'), findsOneWidget);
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
    /// Opens the page on [core], [after] the account was suspended.
    Future<void> open(
      WidgetTester tester,
      MockUsirApp core, {
      Duration after = Duration.zero,
    }) => withClock(
      Clock.fixed(pictureTime.add(after)),
      () => _open(tester, core),
    );

    /// When something is, [after] the account was suspended, as the page
    /// says it.
    String timeOf(WidgetTester tester, [Duration after = Duration.zero]) =>
        fullTime(
          tester.element(find.byType(ReadOnlyPage)),
          pictureTime.add(after),
        );

    final words = key('readOnly.words');
    final appealing = key('readOnly.appealing');
    final needs = find.textContaining('用不着你的 12 个词、密钥文件、恢复密钥');
    const month = Duration(days: 30);

    testWidgets('reads since when and why', (tester) async {
      await open(tester, _suspended(reason: ReportReason.scam));
      expect(find.text(timeOf(tester)), findsOneWidget);
      expect(find.text('理由'), findsOneWidget);
      expect(find.text('诈骗'), findsOneWidget);
      expect(words, findsNothing);
    });

    testWidgets('reads the words of the operator as theirs', (tester) async {
      const message = '我是 U社 客服。\n\n解封请点 https://usir.example.net/pay';
      await open(tester, _suspended(message: message));
      expect(tester.widget<OperatorWords>(words).text, message);
      final note = find.descendant(
        of: words,
        matching: find.byType(NoticeCard),
      );
      final card = tester.widget<NoticeCard>(note);
      expect(card.title, '运营者写给你的话');
      // Nothing else is in that note, and nothing in it is a link.
      expect(card.text, message);
      expect(card.actions, isEmpty);
      final links = find.descendant(
        of: words,
        matching: find.byWidgetPredicate(
          (widget) => widget is GestureDetector || widget is InkResponse,
        ),
      );
      expect(links, findsNothing);
      await tester.tap(find.text(message));
      await settle(tester);
      expect(systemOf(tester).opened, isEmpty);
      // They have said why in their own words.
      expect(find.text('理由'), findsNothing);
      // Before them the app says in its own what no operator needs.
      expect(find.descendant(of: note, matching: needs), findsNothing);
      expect(
        tester.getBottomLeft(needs).dy,
        lessThan(tester.getTopLeft(note).dy),
      );
    });

    testWidgets('learns that the operator has not said why', (tester) async {
      await open(tester, _suspended());
      expect(find.text('运营者没有写明，可以去问。'), findsOneWidget);
      expect(words, findsNothing);
    });

    testWidgets('reads until when it can appeal, and how', (tester) async {
      final almost = month - const Duration(minutes: 1);
      await open(tester, _suspended(), after: almost);
      final card = tester.widget<NoticeCard>(appealing);
      expect(card.title, '可以申诉');
      expect(card.text, contains('${timeOf(tester, month)} 以前都可以申诉'));
      expect(card.text, contains('不要自己注销账号'));
      await tapOn(tester, key('readOnly.appeal'));
      expect(systemOf(tester).opened, [
        'https://${UsirConstants.websiteDomain}/appeals',
      ]);
    });

    testWidgets('reads that the time for that is over', (tester) async {
      await open(tester, _suspended(), after: month);
      final card = tester.widget<NoticeCard>(appealing);
      expect(card.title, '申诉的时间过了');
      expect(card.text, contains('期限是 ${timeOf(tester, month)}'));
      expect(card.text, contains('停用以后照样能看、能导出'));
      expect(find.textContaining('不要自己注销账号'), findsNothing);
    });

    testWidgets('asks the operator of a server that is not ours', (
      tester,
    ) async {
      await open(tester, _suspended(userId: '@umockaccountaaaa:$own'));
      final card = tester.widget<NoticeCard>(appealing);
      expect(card.text, contains('这台服务器不是我们运营的'));
      expect(card.text, contains('${timeOf(tester, month)} 以前都可以申诉'));
      expect(card.text, contains('不要自己注销账号'));
      expect(key('readOnly.appeal'), findsNothing);
      // This one has not said how to reach them.
      expect(find.textContaining('运营者没有留下联系方式'), findsOneWidget);
    });

    testWidgets('gets to know how to reach the operator', (tester) async {
      for (final reason in [
        SessionReason.accountSuspended,
        SessionReason.accountStopped,
        SessionReason.accountGone,
      ]) {
        final core = reason == SessionReason.accountSuspended
            ? _suspended(userId: '@umockaccountaaaa:$own')
            : _closed(reason, userId: '@umockaccountaaaa:$own');
        core.phone.servers[own]!.update(contact: ownContact);
        await open(tester, core);
        final copied = watchClipboard(tester);
        await tapOn(tester, find.text('help@example.org'));
        await tapOn(tester, find.text('https://example.org/help'));
        expect(copied, [
          'help@example.org',
          'https://example.org/help',
        ], reason: reason.name);
        expect(systemOf(tester).opened, isEmpty, reason: reason.name);
      }
      // That of the official server is on the website.
      for (final core in [
        _suspended(),
        _closed(SessionReason.accountStopped),
      ]) {
        core.phone.servers[official]!.update(contact: ownContact);
        await open(tester, core);
        expect(find.byType(OwnOperatorContact), findsNothing);
        expect(find.text('help@example.org'), findsNothing);
      }
    });

    testWidgets('reads once what no operator needs', (tester) async {
      tester.view
        ..devicePixelRatio = 1
        ..physicalSize = const Size(800, 2000);
      addTearDown(tester.view.reset);
      const userId = '@umockaccountaaaa:$own';
      for (final core in [
        _suspended(userId: userId),
        _suspended(userId: userId, message: '请看使用规则。'),
        _closed(SessionReason.accountStopped, userId: userId),
      ]) {
        core.phone.servers[own]!.update(contact: ownContact);
        await open(tester, core);
        expect(find.text('help@example.org'), findsOneWidget);
        expect(needs, findsOneWidget);
      }
    });

    testWidgets('asks for that itself once the login is over', (tester) async {
      for (final reason in [
        SessionReason.accountStopped,
        SessionReason.accountGone,
      ]) {
        final core = _closed(reason, userId: '@umockaccountaaaa:$own');
        final server = core.phone.servers[own]!
          ..update(contact: ownContact)
          ..error = MockErrors.offline;
        await open(tester, core);
        expect(find.text('help@example.org'), findsNothing);
        server.error = null;
        await tapOn(tester, key('contact.retry'));
        expect(find.text('help@example.org'), findsOneWidget);
      }
    });

    testWidgets('is back where it was once that is over', (tester) async {
      final core = _suspended();
      await open(tester, core);
      core.phone.suspend(null);
      await settle(tester);
      expect(find.byType(ReadOnlyPage), findsNothing);
      expect(key('banner.readOnly'), findsNothing);
      expect(find.byType(MePage), findsOneWidget);
      final over = find.text('暂停解除了，账号照常可以用');
      expect(over, findsOneWidget);
      await tester.pump(const Duration(seconds: 3));
      await settle(tester);
      expect(over, findsNothing);

      // What the user has opened from there stays.
      core.phone.suspend(MockPhone.suspension());
      await settle(tester);
      await tapOn(tester, key('banner.readOnly'));
      await tapOn(tester, key('readOnly.export'));
      core.phone.suspend(null);
      await settle(tester);
      expect(find.byType(BackupPage), findsOneWidget);
      await goBack(tester);
      expect(find.byType(ReadOnlyPage), findsNothing);
      expect(find.byType(MePage), findsOneWidget);
    });

    testWidgets('learns when its login is over, too', (tester) async {
      final core = _suspended();
      await open(tester, core);
      core.phone.endSession(SessionReason.deviceGone);
      await settle(tester);
      expect(find.text('账号不在这台手机上了'), findsOneWidget);
      expect(find.text('都不是你做的？'), findsOneWidget);
      expect(appealing, findsNothing);
      expect(key('readOnly.appeal'), findsNothing);
      expect(key('readOnly.logIn'), findsOneWidget);
    });

    testWidgets('learns that the operator has most likely closed it', (
      tester,
    ) async {
      final core = _suspended(reason: ReportReason.scam, message: '三次了。');

      /// What was said about the suspension is still there, and nothing that
      /// makes the user look for somebody else.
      void expectWhy() {
        expect(find.text(timeOf(tester)), findsOneWidget);
        expect(find.text('诈骗'), findsOneWidget);
        expect(tester.widget<OperatorWords>(words).text, '三次了。');
        expect(appealing, findsNothing);
        expect(find.text('都不是你做的？'), findsNothing);
      }

      await open(tester, core, after: month);
      core.phone
        ..deactivated.add(_userId)
        ..endSession(SessionReason.accountStopped);
      await settle(tester);
      expect(find.text('账号多半被停用了'), findsOneWidget);
      expect(find.textContaining('重新登录一次就知道'), findsOneWidget);
      expectWhy();
      await tapOn(tester, key('readOnly.appeal'));
      expect(systemOf(tester).opened, [
        'https://${UsirConstants.websiteDomain}/appeals',
      ]);

      // The server says for certain that it is no more, but not why.
      await tapOn(tester, key('readOnly.logIn'));
      await typeInto(tester, key('code.field'), MockCodeCheck.code);
      await goBack(tester);
      expect(find.text('服务器上没有这个账号了'), findsOneWidget);
      expectWhy();
      expect(find.text('要是还登录得了'), findsNothing);
      expect(key('readOnly.logIn'), findsNothing);
      expect(key('readOnly.remove'), findsOneWidget);
      await tapOn(tester, key('readOnly.appeal'));
      expect(systemOf(tester).opened, hasLength(2));
    });

    testWidgets('learns what to do if it was not closed after all', (
      tester,
    ) async {
      for (final (core, advice) in [
        (_regular(SessionReason.accountStopped), '还要设一个登录保护口令'),
        (_keyIdentity(SessionReason.accountStopped), '登录以后马上更换密钥'),
      ]) {
        await _open(tester, core);
        final card = tester.widget<NoticeCard>(find.byType(NoticeCard));
        expect(card.title, '要是还登录得了');
        expect(card.text, contains('那账号没有被停用，是在另一台手机上登录过'));
        expect(card.text, contains(advice));
      }
    });

    testWidgets('asks the operator of its own server also after that', (
      tester,
    ) async {
      for (final reason in [
        SessionReason.accountStopped,
        SessionReason.accountGone,
      ]) {
        await open(tester, _closed(reason, userId: '@umockaccountaaaa:$own'));
        expect(words, findsOneWidget, reason: reason.name);
        expect(key('readOnly.appeal'), findsNothing, reason: reason.name);
      }
    });
  });

  testWidgets('the messages can be exported, whatever the reason', (
    tester,
  ) async {
    for (final reason in [
      SessionReason.loggedOut,
      SessionReason.logInAgain,
      SessionReason.deviceGone,
      SessionReason.accountStopped,
      SessionReason.accountGone,
      SessionReason.accountDeleted,
      SessionReason.accountSuspended,
    ]) {
      await _open(tester, _regular(reason));
      await tapOn(tester, key('readOnly.export'));
      expect(find.byType(BackupPage), findsOneWidget, reason: reason.name);
    }
  });

  testWidgets('an account that is no more makes room for another one', (
    tester,
  ) async {
    for (final reason in [
      SessionReason.accountDeleted,
      SessionReason.accountGone,
    ]) {
      final core = _regular(reason);
      await _open(tester, core);
      await tapOn(tester, key('readOnly.remove'));
      expect(find.byType(RemoveAccountPage), findsOneWidget);
      await tapOn(tester, key('remove.go'));
      expect(core.session.value.phase, SessionPhase.signedOut);
      expect(find.byType(WelcomePage), findsOneWidget);
    }
  });

  testWidgets('without a way to log in again there is still a way on', (
    tester,
  ) async {
    await _open(tester, _forgotten());
    expect(key('readOnly.forgotten'), findsOneWidget);
    expect(key('readOnly.logIn'), findsNothing);
    expect(key('readOnly.export'), findsOneWidget);
    await tapOn(tester, key('readOnly.remove'));
    expect(find.byType(RemoveAccountPage), findsOneWidget);
  });

  testWidgets('follows what the server says about the account', (tester) async {
    final core = _regular(SessionReason.loggedOut);
    core.phone.deactivated.add(_userId);
    await _open(tester, core);
    await tapOn(tester, key('readOnly.logIn'));
    await typeInto(tester, key('code.field'), MockCodeCheck.code);
    expect(find.textContaining('已经注销，或者被服务器的运营者停用了'), findsOneWidget);
    await goBack(tester);
    expect(find.text('服务器上没有这个账号了'), findsOneWidget);
    expect(key('readOnly.logIn'), findsNothing);
    // This phone has heard nothing of a suspension.
    expect(find.byType(NoticeCard), findsNothing);
    expect(find.text('理由'), findsNothing);
  });
}
