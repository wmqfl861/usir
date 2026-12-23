// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/messages/compose_request_page.dart';
import 'package:usir_app/features/messages/identity_panel.dart';
import 'package:usir_app/features/messages/person_page.dart';
import 'package:usir_app/features/messages/private_chat_page.dart';

import '../../support/page_goldens.dart';
import 'pages.dart';

const _link = 'link of Ada';
const _contact = ContactRef.user(userId: ada);

Widget _page({String user = ada, bool askFirst = false}) => PersonPage(
  link: _link,
  target: LinkTarget_User(
    userId: user,
    serverName: user.split(':').last,
    askFirst: askFirst,
  ),
);

/// Counts how often the servers are asked.
class _Security extends MockSecurityApi {
  _Security(ContactIdentityState state)
    : super(contacts: {_contact: identityOf(state)});

  int asked = 0;

  @override
  Future<ContactIdentity> contactIdentity({
    required ContactRef contact,
    String? link,
  }) {
    expect(link, _link);
    asked++;
    return super.contactIdentity(contact: contact, link: link);
  }
}

MockUsirApp _core({
  ContactIdentityState state = const ContactIdentityState.fine(),
  List<ChatSummary> chats = const [],
  bool mismatched = false,
}) {
  final security = _Security(state);
  if (mismatched) security.mismatchedLinks.add(_link);
  return signedIn(MockChatsApi(chats: chats), security: security);
}

int _asked(MockUsirApp core) => (core.securityApi as _Security).asked;

void main() {
  setUpGoldens();

  pageGolden('person', page: _page, core: _core);

  pageGolden(
    'person_ask',
    page: () => _page(user: ben, askFirst: true),
    core: _core,
  );

  pageGolden(
    'person_mismatch',
    page: _page,
    core: () => _core(mismatched: true),
  );

  testWidgets('starts a chat with a person', (tester) async {
    final core = _core();
    await pumpPage(tester, core, _page());
    expect(_asked(core), 1);
    await tapOn(tester, key('person.chat'));
    final page = tester.widget<ComposeRequestPage>(
      find.byType(ComposeRequestPage),
    );
    expect(page.target, const ChatTarget.user(userId: ada));
    expect(page.userId, ada);
  });

  testWidgets('asks no other server before the user agrees', (tester) async {
    final core = _core();
    await pumpPage(tester, core, _page(askFirst: true));
    expect(find.byType(IdentityPanel), findsNothing);
    expect(keyStarting('person.'), findsOneWidget);
    expect(_asked(core), 0);

    await tapOn(tester, key('person.goOn'));
    expect(_asked(core), 1);
    expect(key('contact.fine'), findsOneWidget);
    expect(key('person.chat'), findsOneWidget);
  });

  testWidgets('nothing to do with the own account', (tester) async {
    final core = _core();
    await pumpPage(tester, core, _page(user: me));
    expect(key('person.own'), findsOneWidget);
    expect(keyStarting('person.'), findsOneWidget);
    expect(find.byType(IdentityPanel), findsNothing);
    expect(_asked(core), 0);
  });

  testWidgets('opens the chat that there is', (tester) async {
    for (final state in [
      ChatState.active,
      ChatState.requested,
      ChatState.incoming,
    ]) {
      await pumpPage(
        tester,
        // Also while nothing can be sent there: the chat says why.
        _core(
          chats: [chatWith(state: state)],
          state: wasReset,
        ),
        _page(),
      );
      expect(find.text('Ada'), findsOneWidget);
      expect(key('person.chat'), findsNothing);
      await tapOn(tester, key('person.open'));
      expect(find.byType(PrivateChatPage), findsOneWidget);
    }
  });

  testWidgets('asks anew after a chat that ended', (tester) async {
    for (final state in [ChatState.declined, ChatState.peerLeft]) {
      await pumpPage(tester, _core(chats: [chatWith(state: state)]), _page());
      expect(key('person.open'), findsNothing);
      await tapOn(tester, key('person.chat'));
      final page = tester.widget<ComposeRequestPage>(
        find.byType(ComposeRequestPage),
      );
      expect(page.name, 'Ada');
    }
  });

  testWidgets('no chat with somebody whom nothing would reach', (tester) async {
    for (final state in [
      const ContactIdentityState.notSetUp(),
      const ContactIdentityState.updating(),
      const ContactIdentityState.unproven(),
      wasReset,
      const ContactIdentityState.warning(reason: WarningReason.keyLeaked),
    ]) {
      await pumpPage(tester, _core(state: state), _page());
      expect(find.byType(NoticeCard), findsOneWidget, reason: '$state');
      expect(keyStarting('person.'), findsNothing, reason: '$state');
    }
  });

  testWidgets('a chat once the user confirmed who it is', (tester) async {
    final core = _core(state: wasReset);
    await pumpPage(tester, core, _page());
    expect(key('person.chat'), findsNothing);
    await tapOn(tester, key('contact.confirm'));
    await tapOn(tester, agree);
    // It is compared with the link once more.
    expect(_asked(core), 2);
    expect(find.byType(PersonPage), findsOneWidget);
    expect(key('contact.fine'), findsOneWidget);
    expect(key('person.chat'), findsOneWidget);
  });

  testWidgets('warns of a link that names another identity', (tester) async {
    await pumpPage(tester, _core(mismatched: true), _page());
    expect(key('contact.link'), findsOneWidget);
    // That nothing looks wrong would not fit.
    expect(find.byType(NoticeCard), findsOneWidget);
    expect(key('person.chat'), findsNothing);
    await tapOn(tester, key('person.anyway'));
    await tapOn(tester, refuse);
    expect(find.byType(ComposeRequestPage), findsNothing);

    await tapOn(tester, key('person.anyway'));
    await tapOn(tester, agree);
    expect(find.byType(ComposeRequestPage), findsOneWidget);
  });
}
