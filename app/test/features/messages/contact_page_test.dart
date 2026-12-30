// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/messages/contact_page.dart';
import 'package:usir_app/features/messages/identity_panel.dart';

import '../../support/page_goldens.dart';
import 'pages.dart';

const _page = ContactPage(chatId: 'chat');
const _contact = ContactRef.chat(chatId: 'chat');

/// The chat with [ada], of whom the phone knows [identity].
MockUsirApp _core(
  ContactIdentity? identity, {
  List<ChatAlert> alerts = const [],
}) => signedIn(
  MockChatsApi(chats: [chatWith(alerts: alerts)]),
  security: MockSecurityApi(contacts: {_contact: ?identity}),
);

ContactIdentityState _changed(IdentityChange change, {bool verified = false}) =>
    ContactIdentityState.changed(change: change, wasVerifiedInPerson: verified);

ContactIdentityState _warning(WarningReason reason) =>
    ContactIdentityState.warning(reason: reason);

/// Security that never answers, as a slow server.
class _Silent extends MockSecurityApi {
  @override
  Future<ContactIdentity> contactIdentity({
    required ContactRef contact,
    String? link,
  }) => Completer<ContactIdentity>().future;
}

/// What the page says, by the keys of its remarks.
Set<String> _remarks() => {
  for (final widget in keyStarting('contact.').evaluate())
    if ((widget.widget.key! as ValueKey<String>).value.split('.').last
        case final name when !{'verify', 'confirm', 'retry'}.contains(name))
      name,
};

void main() {
  setUpGoldens();

  pageGolden(
    'contact',
    page: () => _page,
    core: () => _core(identityOf(const ContactIdentityState.fine())),
  );

  // The longest there is to say, and a way on.
  pageGolden(
    'contact_changed',
    page: () => _page,
    core: () => _core(
      identityOf(
        _changed(
          const IdentityChange.otherAccount(rechecked: false),
          verified: true,
        ),
        kind: AccountKind.keyIdentity,
      ),
    ),
  );

  pageGolden(
    'contact_scanned',
    page: () => _page,
    core: () => _core(identityOf(notScanned, scanned: true)),
  );

  pageGolden(
    'contact_confirm',
    page: () => _page,
    core: () => _core(identityOf(wasReset)),
    act: (tester) => tapOn(tester, key('contact.confirm')),
  );

  pageGolden(
    'contact_warning',
    page: () => _page,
    core: () =>
        _core(identityOf(_warning(WarningReason.keyLeaked), detail: 'forked')),
  );

  pageGolden(
    'contact_error',
    page: () => _page,
    core: () => _core(null)..phone.serverError = MockErrors.offline,
  );

  pageGolden(
    'contact_loading',
    page: () => _page,
    core: () =>
        signedIn(MockChatsApi(chats: [chatWith()]), security: _Silent()),
  );

  // What there is to say in the other cases, one below the other.
  final others = {
    for (final (index, identity) in [
      identityOf(const ContactIdentityState.fine(), verified: true),
      identityOf(
        const ContactIdentityState.fine(),
        kind: AccountKind.keyIdentity,
      ),
      identityOf(const ContactIdentityState.fine(), kind: AccountKind.other),
      identityOf(const ContactIdentityState.notSetUp()),
      identityOf(wasReset),
      identityOf(wasReset, kind: AccountKind.keyIdentity),
      identityOf(_changed(const IdentityChange.keyReplaced())),
      identityOf(const ContactIdentityState.unconfirmed()),
      identityOf(const ContactIdentityState.updating()),
      identityOf(const ContactIdentityState.unproven()),
      identityOf(const ContactIdentityState.unproven(), verified: true),
      identityOf(_warning(WarningReason.updateNeeded)),
      identityOf(_warning(WarningReason.notRight)),
    ].indexed)
      ContactRef.chat(chatId: '$index'): identity,
  };
  pageGolden(
    'contact_others',
    size: const Size(360, 3100),
    page: () => UsirPage(
      title: '',
      children: [
        for (final contact in others.keys) IdentityPanel(contact: contact),
      ],
    ),
    core: () => signedIn(
      MockChatsApi(),
      security: MockSecurityApi(contacts: {...others}),
    ),
  );

  testWidgets('says what there is to say in every case', (tester) async {
    for (final (identity, remarks) in [
      (identityOf(const ContactIdentityState.fine()), {'fine'}),
      (
        identityOf(const ContactIdentityState.fine(), verified: true),
        {'verified'},
      ),
      (identityOf(const ContactIdentityState.notSetUp()), {'notSetUp'}),
      (identityOf(wasReset), {'reset'}),
      (
        identityOf(_changed(const IdentityChange.keyReplaced())),
        {'keyReplaced'},
      ),
      (
        identityOf(
          _changed(const IdentityChange.otherAccount(rechecked: true)),
        ),
        {'otherAccount'},
      ),
      (identityOf(const ContactIdentityState.unconfirmed()), {'unconfirmed'}),
      (identityOf(const ContactIdentityState.unproven()), {'unproven'}),
      // Both: nobody but the user vouches for it.
      (
        identityOf(const ContactIdentityState.unproven(), verified: true),
        {'verified', 'unproven'},
      ),
      for (final reason in WarningReason.values)
        (identityOf(_warning(reason)), {reason.name}),
      (identityOf(notScanned, scanned: true), {'scanned'}),
      // What else is wrong decides what the user can do.
      (identityOf(wasReset, scanned: true), {'scanned', 'reset'}),
      (
        identityOf(const ContactIdentityState.notSetUp(), scanned: true),
        {'scanned', 'notSetUp'},
      ),
      (
        identityOf(_warning(WarningReason.notRight), scanned: true),
        {'scanned', 'notRight'},
      ),
      // It was verified before, which says nothing about this one.
      (
        identityOf(_warning(WarningReason.notRight), verified: true),
        {'notRight'},
      ),
    ]) {
      await pumpPage(tester, _core(identity), _page);
      expect(_remarks(), remarks);
      expect(
        key('contact.confirm'),
        identity.shown == null ? findsNothing : findsOneWidget,
        reason: '$remarks',
      );
    }
  });

  testWidgets('offers to verify in person where that tells more', (
    tester,
  ) async {
    const fine = ContactIdentityState.fine();
    const unproven = ContactIdentityState.unproven();
    for (final (identity, offered) in [
      (identityOf(fine), true),
      (identityOf(fine, kind: AccountKind.keyIdentity), true),
      (identityOf(fine, verified: true), false),
      // Only our app has the code.
      (identityOf(fine, kind: AccountKind.other), false),
      (identityOf(wasReset), true),
      (identityOf(notScanned, scanned: true), true),
      (identityOf(wasReset, kind: AccountKind.other), false),
      (identityOf(const ContactIdentityState.unconfirmed()), true),
      (identityOf(unproven), true),
      (identityOf(unproven, verified: true), false),
      (identityOf(_warning(WarningReason.keyLeaked)), true),
      (identityOf(_warning(WarningReason.notRight)), true),
      // The app cannot read their proof.
      (identityOf(_warning(WarningReason.updateNeeded)), false),
      // Their phone has no code yet, or another one in a moment.
      (identityOf(const ContactIdentityState.notSetUp()), false),
      (identityOf(const ContactIdentityState.updating()), false),
    ]) {
      await pumpPage(tester, _core(identity), _page);
      expect(
        key('contact.verify'),
        offered ? findsOneWidget : findsNothing,
        reason: '${identity.state} of a ${identity.kind.name} account',
      );
    }
  });

  testWidgets('says more where it matters', (tester) async {
    const unchecked = '以前的那个账号现在查不到。对方要是在那边换过密钥，这里看不出来。';
    const meetAgain = '以前的身份是你当面核对过的，最好再见一次面，扫对方手机上新的二维码。';
    for (final (rechecked, verified) in [(true, false), (false, true)]) {
      await pumpPage(
        tester,
        _core(
          identityOf(
            _changed(
              IdentityChange.otherAccount(rechecked: rechecked),
              verified: verified,
            ),
          ),
        ),
        _page,
      );
      expect(find.text(unchecked), rechecked ? findsNothing : findsOneWidget);
      expect(find.text(meetAgain), verified ? findsOneWidget : findsNothing);
    }
    const scanAgain =
        '请对方让手机连上网，重新打开二维码，你再扫一次。见不到面就打电话问清楚，不要在聊天里问。'
        '确认之前，什么都不会发给对方。';
    for (final state in [notScanned, wasReset]) {
      await pumpPage(tester, _core(identityOf(state, scanned: true)), _page);
      expect(
        find.text(scanAgain),
        state == notScanned ? findsOneWidget : findsNothing,
      );
    }
  });

  testWidgets('the user confirms the new identity', (tester) async {
    final core = _core(
      identityOf(wasReset),
      alerts: [ChatAlert.identityChanged],
    );
    await pumpPage(tester, core, _page);
    await tapOn(tester, key('contact.confirm'));
    await tapOn(tester, refuse);
    expect(core.securityApi.contacts[_contact]!.state, wasReset);
    expect(_remarks(), {'reset'});

    await tapOn(tester, key('contact.confirm'));
    await tapOn(tester, agree);
    expect(core.chatsApi.chats.single.alerts, isEmpty);
    // Back to where the user can write now.
    expect(belowPage, findsOneWidget);
    expect(find.text('已确认'), findsOneWidget);
  });

  testWidgets('an identity that changed once more is shown again', (
    tester,
  ) async {
    final core = _core(identityOf(wasReset, shown: 'first'));
    await pumpPage(tester, core, _page);
    core.securityApi.contacts[_contact] = identityOf(
      _changed(const IdentityChange.keyReplaced()),
      shown: 'second',
    );
    await tapOn(tester, key('contact.confirm'));
    await tapOn(tester, agree);
    expect(find.text('你看的时候，对方的身份又变了。下面是现在的情况，请重新看一遍。'), findsOneWidget);
    expect(_remarks(), {'keyReplaced'});

    await tapOn(tester, key('contact.confirm'));
    await tapOn(tester, agree);
    expect(belowPage, findsOneWidget);
    expect(
      core.securityApi.contacts[_contact]!.state,
      const ContactIdentityState.fine(),
    );
  });

  testWidgets('what can only be verified in person cannot be confirmed', (
    tester,
  ) async {
    final core = _core(identityOf(wasReset));
    await pumpPage(tester, core, _page);
    core.securityApi.contacts[_contact] = identityOf(
      _warning(WarningReason.notRight),
    );
    await tapOn(tester, key('contact.confirm'));
    await tapOn(tester, agree);
    expect(find.text('这个身份不能直接确认，要当面扫码核对。'), findsOneWidget);
    expect(_remarks(), {'notRight'});
    expect(key('contact.confirm'), findsNothing);
  });

  testWidgets('without a network nothing is confirmed', (tester) async {
    final core = _core(identityOf(wasReset));
    await pumpPage(tester, core, _page);
    core.phone.serverError = MockErrors.offline;
    await tapOn(tester, key('contact.confirm'));
    await tapOn(tester, agree);
    expect(find.byType(NoticeCard), findsNWidgets(2));
    expect(_remarks(), {'reset'});
    expect(core.securityApi.contacts[_contact]!.state, wasReset);
  });

  testWidgets('looks again while the contact changes their key', (
    tester,
  ) async {
    final core = _core(identityOf(const ContactIdentityState.updating()));
    await pumpPage(tester, core, _page);
    expect(_remarks(), {'updating'});

    // Nobody answers the first time.
    core.phone.serverError = MockErrors.offline;
    await tester.pump(IdentityPanel.lookAgainAfter);
    await settle(tester);
    expect(_remarks(), {'updating'});

    core
      ..phone.serverError = null
      ..securityApi.contacts[_contact] = identityOf(
        const ContactIdentityState.fine(),
      );
    await tester.pump(IdentityPanel.lookAgainAfter);
    await settle(tester);
    expect(_remarks(), {'fine'});
  });

  testWidgets('tries again when nobody answered', (tester) async {
    final core = _core(identityOf(const ContactIdentityState.fine()))
      ..phone.serverError = MockErrors.offline;
    await pumpPage(tester, core, _page);
    expect(find.textContaining('这不说明对方有什么问题。'), findsOneWidget);
    core.phone.serverError = null;
    await tapOn(tester, key('contact.retry'));
    expect(_remarks(), {'fine'});
  });

  testWidgets('an account that nobody knows', (tester) async {
    await pumpPage(tester, _core(null), _page);
    expect(find.text('查不到这个账号，或者这台手机还没有核对过对方。'), findsOneWidget);
  });

  testWidgets('says so when the chat is gone', (tester) async {
    final chats = MockChatsApi(chats: [chatWith()]);
    await pumpPage(tester, signedIn(chats), _page);
    await chats.deleteChat(chatId: 'chat');
    await settle(tester);
    expect(find.byType(IdentityPanel), findsNothing);
    expect(find.byType(PagePlaceholder), findsOneWidget);
  });
}
