// SPDX-License-Identifier: AGPL-3.0-only

import '../../generated/usir_constants.g.dart';
import '../generated/api/app.dart';
import '../mock/mock_security.dart';
import '../mock/mock_usir_app.dart';
import 'demo_account.dart';
import 'demo_chats.dart';
import 'demo_communities.dart';
import 'demo_contacts.dart';
import 'demo_directory.dart';
import 'demo_people.dart';
import 'demo_reports.dart';

export 'demo_account.dart';
export 'demo_chats.dart';
export 'demo_communities.dart';
export 'demo_contacts.dart';
export 'demo_directory.dart';
export 'demo_people.dart';
export 'demo_reports.dart';

/// A mock core with a signed-in account and something in every list: the
/// private chats and communities in every state they can have, notices of
/// every kind, reports to the operators and a directory to search.
/// `lib/main_mock.dart` runs the app on it, and the pictures of pages show it
/// or parts of it.
///
/// An interface object that gets its first functions gets its part of the
/// demo data here, from the work package that builds the pages for it.
/// Everything is invented. Letters beyond those of the test font show up as
/// boxes in the pictures (`test/fonts/README.md`).
///
/// One announcement of the server is new to the user, so the app shows it
/// before the tabs; without [hasNews] they have seen that, too.
MockUsirApp demoCore({bool hasNews = true}) => MockUsirApp(
  phone: hasNews
      ? demoPhone()
      : (demoPhone()..ownServer!.markRead((_) => true)),
  notices: demoNotices(),
  links: {
    for (final person in DemoPerson.values)
      demoUserLink(person): LinkTarget.user(
        userId: person.id,
        serverName: person.server,
        askFirst: person.server != DemoPerson.me.server,
      ),
    for (final community in DemoCommunity.values)
      demoCommunityLink(community): LinkTarget.community(
        communityId: community.id,
        serverName: community.server,
        askFirst: community.server != DemoPerson.me.server,
      ),
  },
  chats: demoChatsApi(),
  communities: demoCommunitiesApi(),
  directory: demoDirectoryApi(),
  reports: demoReportsApi(),
  settings: demoSettingsApi(),
  security: MockSecurityApi(contacts: demoContacts(), devices: demoDevices())
    ..accounts.addAll(demoMemberAccounts()),
);

/// A notice of every kind, the latest first.
List<Notice> demoNotices() => [
  for (final (index, (kind, subject)) in [
    (NoticeKind.dmRequest, 'demo-chat-hemiao'),
    (NoticeKind.joinRequest, DemoCommunity.hiking.id),
    (NoticeKind.report, DemoCommunity.translation.id),
    (NoticeKind.identityChanged, 'demo-chat-fangxiao'),
    (NoticeKind.operatorAnnouncement, 'demo-announcement'),
    (NoticeKind.reportUnanswered, DemoCommunity.games.id),
  ].indexed)
    Notice(
      id: 'demo-notice-$index',
      kind: kind,
      subjectId: subject,
      createdAtMs: demoTime(Duration(hours: 5 * index, minutes: 12)),
    ),
];

/// The link of [person], in the shape of `contracts/formats/links.md`; the
/// keys in it are invented as well.
String demoUserLink(DemoPerson person) => [
  'https://${UsirConstants.websiteDomain}/u#${person.id}',
  _key(person.name),
  // A key identity has its current key in the link too.
  if (person.id.startsWith('@k')) _key('${person.name}-current'),
].join('/');

/// The link of [community].
String demoCommunityLink(DemoCommunity community) =>
    'https://${UsirConstants.websiteDomain}/c#${community.server}/!${_key(community.name)}';

/// 43 letters, as 32 bytes have in base64url.
String _key(String name) => 'demo-$name'.padRight(43, 'A');
