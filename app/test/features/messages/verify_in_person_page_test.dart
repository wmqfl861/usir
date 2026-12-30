// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/me/own_code_page.dart';
import 'package:usir_app/features/messages/compose_request_page.dart';
import 'package:usir_app/features/messages/contact_page.dart';
import 'package:usir_app/features/messages/person_page.dart';
import 'package:usir_app/features/messages/private_chat_page.dart';
import 'package:usir_app/features/messages/request_page.dart';
import 'package:usir_app/features/messages/verify_in_person_page.dart';
import 'package:usir_app/shell/code_camera.dart';

import '../../support/fake_system.dart';
import '../../support/page_goldens.dart';
import 'pages.dart';

const _contact = ContactRef.chat(chatId: 'chat');

/// The code on the phone of [ada], and others that the camera may see.
const _adas = 'usir://u#ada';
const _bens = 'usir://u#ben';
const _mine = 'usir://u#me';
const _community = 'usir://c#hiking';
const _broken = 'usir://u#broken';

const _links = {
  _adas: LinkTarget.user(userId: ada, serverName: 'usir.test', askFirst: false),
  _bens: LinkTarget.user(userId: ben, serverName: 'other.test', askFirst: true),
  _mine: LinkTarget.user(userId: me, serverName: 'usir.test', askFirst: false),
  _community: LinkTarget.community(
    communityId: 'hiking',
    serverName: 'usir.test',
    askFirst: false,
  ),
};

/// The chat with [ada], of whom the phone knows [identity].
MockUsirApp _core({
  ContactIdentity? identity,
  ChatSummary? chat,
  Set<String> impostors = const {},
}) => signedIn(
  MockChatsApi(chats: [chat ?? chatWith()]),
  links: {..._links},
  security: MockSecurityApi(
    contacts: {
      _contact: identity ?? identityOf(const ContactIdentityState.fine()),
    },
  )..impostors.addAll(impostors),
);

/// A core library that never gets an answer about a code.
class _Silent extends MockUsirApp {
  _Silent()
    : super(
        session: const SessionState(phase: SessionPhase.signedIn, userId: me),
      );

  @override
  Future<LinkTarget> openLink({
    required String link,
    required LinkEntry entry,
  }) => Completer<LinkTarget>().future;
}

const _page = VerifyInPersonPage(contact: _contact, name: 'Ada', userId: ada);

/// The camera sees [code].
Future<void> _scan(WidgetTester tester, String code) async {
  systemOf(tester).showCode(code);
  await settle(tester);
}

/// The camera, while it is on.
FakeCamera? _camera(WidgetTester tester) => systemOf(tester).openedCamera;

void main() {
  setUpGoldens();

  pageGolden('verify', page: () => _page, core: _core);

  pageGolden(
    'verify_checking',
    page: () => _page,
    core: _Silent.new,
    act: (tester) => _scan(tester, _adas),
  );

  pageGolden(
    'verify_done',
    page: () => _page,
    core: _core,
    act: (tester) => _scan(tester, _adas),
  );

  // It is not known in advance whose code this is.
  pageGolden(
    'verify_done_account',
    page: () => const VerifyInPersonPage(contact: null),
    core: _core,
    act: (tester) => _scan(tester, _bens),
  );

  pageGolden(
    'verify_another',
    page: () => _page,
    core: _core,
    act: (tester) => _scan(tester, _bens),
  );

  pageGolden(
    'verify_mismatch',
    page: () => _page,
    core: () => _core(impostors: {ada}),
    act: (tester) => _scan(tester, _adas),
  );

  pageGolden(
    'verify_update',
    page: () => _page,
    core: () => _core(
      identity: identityOf(
        const ContactIdentityState.warning(reason: WarningReason.updateNeeded),
      ),
    ),
    act: (tester) => _scan(tester, _adas),
  );

  pageGolden(
    'verify_offline',
    page: () => _page,
    core: () => _core()..phone.serverError = MockErrors.offline,
    act: (tester) => _scan(tester, _adas),
  );

  pageGolden(
    'verify_own',
    page: () => _page,
    core: _core,
    act: (tester) => _scan(tester, _mine),
  );

  pageGolden(
    'verify_no_camera',
    page: () => _page,
    core: _core,
    act: (tester) async => systemOf(tester).camera = CameraState.missing,
  );

  testWidgets('verifies whoever shows their code', (tester) async {
    final verified = <String>[];
    final core = _core();
    await pumpPage(
      tester,
      core,
      VerifyInPersonPage(
        contact: _contact,
        name: 'Ada',
        onVerified: verified.add,
        onMismatch: () => fail('it fits'),
      ),
    );
    expect(find.text('核对 Ada'), findsOneWidget);
    await _scan(tester, _adas);
    expect(find.text('已当面核对 Ada'), findsOneWidget);
    // At once, and not only when the user goes on.
    expect(verified, [ada]);
    expect(core.securityApi.contacts[_contact]!.verifiedInPerson, isTrue);
    // The page that the user came from has the account.
    expect(find.text(ada), findsNothing);
    expect(_camera(tester), isNull);

    // The other one can scan the user's code right now.
    await tapOn(tester, key('verify.ownCode'));
    expect(find.byType(OwnCodePage), findsOneWidget);
    await goBack(tester);
    await tapOn(tester, key('verify.done'));
    expect(belowPage, findsOneWidget);
  });

  testWidgets('says which account it is when it could be anybody', (
    tester,
  ) async {
    await pumpPage(tester, _core(), const VerifyInPersonPage(contact: null));
    await _scan(tester, _bens);
    expect(find.text('已当面核对这个账号'), findsOneWidget);
    expect(find.text(ben), findsOneWidget);
  });

  testWidgets('verifies nobody with the code of another account', (
    tester,
  ) async {
    final verified = <String>[];
    final core = _core();
    await pumpPage(
      tester,
      core,
      VerifyInPersonPage(
        contact: _contact,
        name: 'Ada',
        userId: ada,
        onVerified: verified.add,
        onMismatch: () => fail('nothing is wrong with the code'),
      ),
    );
    await _scan(tester, _bens);
    expect(find.text('这是另一个账号的二维码'), findsOneWidget);
    expect(find.textContaining('“Ada”是不是你的账号？'), findsOneWidget);
    // Both, to ask about.
    expect(find.text(ada), findsOneWidget);
    expect(find.text(ben), findsOneWidget);
    expect(verified, isEmpty);
    expect(core.securityApi.contacts[_contact]!.verifiedInPerson, isFalse);

    // They have that one too, and log in there.
    await tapOn(tester, key('verify.again'));
    await _scan(tester, _adas);
    expect(verified, [ada]);
  });

  testWidgets('asks about a member whose account it does not know', (
    tester,
  ) async {
    await pumpPage(
      tester,
      _core(),
      const VerifyInPersonPage(contact: _contact),
    );
    await _scan(tester, _bens);
    expect(find.textContaining('那个账号是不是你的？'), findsOneWidget);
    expect(find.text('扫到的账号'), findsOneWidget);
    expect(find.text(ben), findsOneWidget);
    expect(find.text('刚才打开的账号'), findsNothing);
  });

  testWidgets('warns when the servers show another identity', (tester) async {
    var mismatches = 0;
    final verified = <String>[];
    final core = _core(impostors: {ada});
    await pumpPage(
      tester,
      core,
      VerifyInPersonPage(
        contact: _contact,
        onVerified: verified.add,
        onMismatch: () => mismatches++,
      ),
    );
    await _scan(tester, _adas);
    expect(find.text('对不上，先不要相信这个账号'), findsOneWidget);
    expect(mismatches, 1);
    expect(verified, isEmpty);
    expect(core.securityApi.contacts[_contact]!.verifiedInPerson, isFalse);

    // Their phone was only offline.
    core.securityApi.impostors.clear();
    await tapOn(tester, key('verify.again'));
    await _scan(tester, _adas);
    expect(verified, [ada]);
  });

  testWidgets('checks the same code again when nobody answered', (
    tester,
  ) async {
    final verified = <String>[];
    final core = _core()..phone.serverError = MockErrors.offline;
    await pumpPage(
      tester,
      core,
      VerifyInPersonPage(contact: _contact, onVerified: verified.add),
    );
    await _scan(tester, _adas);
    expect(find.text('还没有核对成'), findsOneWidget);
    expect(find.textContaining('这不说明对方有什么问题。'), findsOneWidget);
    await tapOn(tester, key('verify.retry'));
    expect(find.text('还没有核对成'), findsOneWidget);

    core.phone.serverError = null;
    await tapOn(tester, key('verify.retry'));
    expect(verified, [ada]);
  });

  testWidgets('can scan anew when nobody answered', (tester) async {
    final core = _core()..phone.serverError = MockErrors.offline;
    await pumpPage(tester, core, _page);
    await _scan(tester, _adas);
    core.phone.serverError = null;
    await tapOn(tester, key('verify.again'));
    await _scan(tester, _bens);
    expect(find.text('这是另一个账号的二维码'), findsOneWidget);
  });

  testWidgets('says so when there is nobody to compare with any more', (
    tester,
  ) async {
    final core = _core()..linkErrors[_adas] = MockErrors.notFound;
    await pumpPage(tester, core, _page);
    await _scan(tester, _adas);
    expect(find.text('你刚才打开的私聊或者成员已经不在了，所以谁也没有核对。'), findsOneWidget);
    await tapOn(tester, key('verify.done'));
    expect(belowPage, findsOneWidget);
  });

  testWidgets('goes on scanning after a code of something else', (
    tester,
  ) async {
    final verified = <String>[];
    await pumpPage(
      tester,
      _core(),
      VerifyInPersonPage(contact: _contact, onVerified: verified.add),
    );
    for (final (code, title, text) in [
      (_mine, '这是你自己的二维码', '请扫对方手机上的那一个。'),
      (_community, '这不是账号的二维码', '请对方打开“我的”里的“我的二维码”。'),
      ('https://usir.example', '这不是账号的二维码', '请对方打开“我的”里的“我的二维码”。'),
      (_broken, '这个二维码不完整', '请对方关掉二维码，再打开一次。'),
    ]) {
      await _scan(tester, code);
      expect(find.text(title), findsOneWidget, reason: code);
      expect(find.text(text), findsOneWidget, reason: code);
      // Nothing more is read while the user reads.
      expect(_camera(tester)!.paused, isTrue);
      await tapOn(tester, key('dialog.ok'));
      expect(_camera(tester)!.paused, isFalse);
    }
    expect(verified, isEmpty);
    await _scan(tester, _adas);
    expect(verified, [ada]);
  });

  testWidgets('reads nothing more while it checks a code', (tester) async {
    await pumpPage(tester, _Silent(), _page);
    await _scan(tester, _adas);
    expect(find.text('正在核对'), findsOneWidget);
    expect(_camera(tester)!.paused, isTrue);
    // What comes of it is of no use to anybody once the page is closed.
    await goBack(tester);
    expect(belowPage, findsOneWidget);
    expect(_camera(tester), isNull);
  });

  group('is one tap away', () {
    testWidgets('from a chat that waits for the user', (tester) async {
      final core = _core(
        identity: identityOf(wasReset),
        chat: chatWith(alerts: [ChatAlert.identityChanged]),
      );
      await pumpPage(tester, core, const ContactPage(chatId: 'chat'));
      await tapOn(tester, key('contact.verify'));
      await _scan(tester, _adas);
      expect(core.chatsApi.chats.single.alerts, isEmpty);

      // Back to where the user can write now.
      await tapOn(tester, key('verify.done'));
      expect(belowPage, findsOneWidget);
    });

    testWidgets('from an identity with which nothing is wrong', (tester) async {
      await pumpPage(tester, _core(), const ContactPage(chatId: 'chat'));
      await tapOn(tester, key('contact.verify'));
      await _scan(tester, _adas);
      // The arrow closes it just as well.
      await tapOn(tester, find.byType(CloseButton));
      expect(find.text('当面核对过'), findsOneWidget);
      expect(key('contact.verify'), findsNothing);
    });

    testWidgets('and the page of the identity keeps warning afterwards', (
      tester,
    ) async {
      const page = ContactPage(chatId: 'chat');
      final core = _core(impostors: {ada});
      await pumpPage(tester, core, page);
      expect(key('contact.fine'), findsOneWidget);
      await tapOn(tester, key('contact.verify'));
      await _scan(tester, _adas);
      await tapOn(tester, find.byType(CloseButton));
      expect(key('contact.scanned'), findsOneWidget);
      expect(key('contact.fine'), findsNothing);
      // Nothing goes to them meanwhile.
      expect(core.chatsApi.chats.single.alerts, [ChatAlert.identityChanged]);

      // Whenever the user looks, until it fits.
      await pumpPage(tester, core, page);
      expect(key('contact.scanned'), findsOneWidget);
      core.securityApi.impostors.clear();
      await tapOn(tester, key('contact.verify'));
      await _scan(tester, _adas);
      await tapOn(tester, key('verify.done'));
      expect(core.chatsApi.chats.single.alerts, isEmpty);
      await pumpPage(tester, core, page);
      expect(key('contact.scanned'), findsNothing);
      expect(key('contact.verified'), findsOneWidget);
    });

    testWidgets('and the user can go on although it did not fit', (
      tester,
    ) async {
      final core = _core(impostors: {ada});
      await pumpPage(tester, core, const ContactPage(chatId: 'chat'));
      await tapOn(tester, key('contact.verify'));
      await _scan(tester, _adas);
      await tapOn(tester, find.byType(CloseButton));
      await tapOn(tester, key('contact.confirm'));
      await tapOn(tester, agree);
      expect(belowPage, findsOneWidget);
      expect(core.chatsApi.chats.single.alerts, isEmpty);
      // It is not verified by that.
      expect(core.securityApi.contacts[_contact]!.verifiedInPerson, isFalse);
    });

    testWidgets('from a link that does not fit', (tester) async {
      const link = 'https://usir.example/u#ada';
      final core = _core()
        ..securityApi.mismatchedLinks.add(link)
        ..securityApi.contacts[const ContactRef.user(userId: ada)] = identityOf(
          const ContactIdentityState.fine(),
        );
      await pumpPage(
        tester,
        core,
        PersonPage(link: link, target: _links[_adas]! as LinkTarget_User),
      );
      expect(key('contact.link'), findsOneWidget);
      await tapOn(tester, key('contact.verify'));
      await _scan(tester, _adas);
      await tapOn(tester, key('verify.done'));
      // The link is still wrong.
      expect(key('contact.link'), findsOneWidget);
      expect(key('contact.verified'), findsOneWidget);
    });

    testWidgets('from somebody of whose key there is no proof', (tester) async {
      final core = _core()
        ..securityApi.contacts[const ContactRef.user(userId: ada)] = identityOf(
          const ContactIdentityState.unproven(),
          kind: AccountKind.keyIdentity,
        );
      await pumpPage(
        tester,
        core,
        PersonPage(link: _adas, target: _links[_adas]! as LinkTarget_User),
      );
      // Only then can the user write to them.
      expect(key('person.chat'), findsNothing);
      await tapOn(tester, key('contact.verify'));
      await _scan(tester, _adas);
      await tapOn(tester, key('verify.done'));
      expect(key('contact.verified'), findsOneWidget);
      expect(key('person.open'), findsOneWidget);
    });

    testWidgets('from a request that did not go', (tester) async {
      final core = _core(
        chat: chatWith(id: 'other', user: ben),
      );
      core.chatsApi.peerErrors[ada] = MockChatErrors.identityRefused;
      await pumpPage(
        tester,
        core,
        const ComposeRequestPage(
          target: ChatTarget.user(userId: ada),
          userId: ada,
          name: 'Ada',
        ),
      );
      await tapOn(tester, key('compose.send'));
      await tapOn(tester, key('verify.open'));
      expect(find.text('核对 Ada'), findsOneWidget);
      await _scan(tester, _adas);
      core.chatsApi.peerErrors.clear();
      await tapOn(tester, key('verify.done'));
      expect(key('verify.open'), findsNothing);
      await tapOn(tester, key('compose.send'));
      expect(find.byType(PrivateChatPage), findsOneWidget);
    });

    testWidgets('from a request that could not be accepted', (tester) async {
      final core = _core(
        chat: chatWith(state: ChatState.incoming, request: requestOf()),
      );
      core.chatsApi.peerErrors[ada] = MockChatErrors.identityRefused;
      await pumpPage(tester, core, const RequestPage(chatId: 'chat'));
      await tapOn(tester, key('request.accept'));
      await tapOn(tester, key('verify.open'));
      await _scan(tester, _adas);
      core.chatsApi.peerErrors.clear();
      await tapOn(tester, key('verify.done'));
      expect(key('verify.open'), findsNothing);
      await tapOn(tester, key('request.accept'));
      expect(find.byType(PrivateChatPage), findsOneWidget);
    });
  });
}
