// SPDX-License-Identifier: AGPL-3.0-only

import '../generated/api/chats.dart';
import '../generated/api/security.dart';
import 'demo_chats.dart';
import 'demo_communities.dart';
import 'demo_people.dart';

/// What the phone knows about who the people of the demo data are, by
/// account and by private chat. It fits the alerts in [demoChats]: most are
/// fine, one was verified in person, and with the others something is wrong.
Map<ContactRef, ContactIdentity> demoContacts() {
  final chats = demoChats();
  final contacts = <ContactRef, ContactIdentity>{};
  for (final person in DemoPerson.values) {
    if (person == DemoPerson.me) continue;
    final identity = _identity(person);
    contacts[ContactRef.user(userId: person.id)] = identity;
    // The phone does not know who the peer is where the user has to choose.
    for (final chat in chats) {
      if (chat.chatId == 'demo-chat-${person.name}' &&
          !chat.alerts.contains(ChatAlert.peerChoiceNeeded)) {
        contacts[ContactRef.chat(chatId: chat.chatId)] = identity;
      }
    }
  }
  return contacts;
}

/// The accounts of the members of every community, whose lists show none.
Map<ContactRef, String> demoMemberAccounts() => {
  for (final community in DemoCommunity.values)
    for (final person in DemoPerson.values)
      ContactRef.member(
        communityId: community.id,
        memberId: demoHandle(person),
      ): person.id,
};

ContactIdentity _identity(DemoPerson person) => switch (person) {
  DemoPerson.yuan => _known(person, verified: true),
  // Has a new phone, and lost what was on the old one.
  DemoPerson.fangxiao => _known(
    person,
    state: const ContactIdentityState.changed(
      change: IdentityChange.reset(),
      wasVerifiedInPerson: true,
    ),
    shown: true,
  ),
  DemoPerson.qiao => _known(
    person,
    state: const ContactIdentityState.warning(reason: WarningReason.keyLeaked),
    detail: 'forked',
  ),
  DemoPerson.songci => _known(
    person,
    state: const ContactIdentityState.updating(),
  ),
  DemoPerson.xiaotang => _known(
    person,
    state: const ContactIdentityState.unconfirmed(),
    shown: true,
  ),
  _ => _known(person),
};

ContactIdentity _known(
  DemoPerson person, {
  ContactIdentityState state = const ContactIdentityState.fine(),
  bool verified = false,
  bool shown = false,
  String? detail,
}) => ContactIdentity(
  userId: person.id,
  kind: person.id.startsWith('@k')
      ? AccountKind.keyIdentity
      : AccountKind.regular,
  state: state,
  verifiedInPerson: verified,
  linkMismatch: false,
  notAsScanned: false,
  shown: shown ? 'demo-${person.name}' : null,
  detail: detail,
);
