// SPDX-License-Identifier: AGPL-3.0-only

// The scenarios of the communities on the mock core. The same ones run with
// two people on two real servers (integration_test/communities_test.dart).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/mock/mock_communities.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../../scenarios/open_community.dart';
import '../../support/clipboard.dart';
import 'communities.dart';

void main() {
  testWidgets('people meet in a community that anybody can join', (
    tester,
  ) async {
    const name = '周末爬山';
    final copied = watchClipboard(tester);
    final owner = MockUsirApp(phone: MockPhone.regular());
    await tester.pumpWidget(UsirShell(core: owner, locale: const Locale('zh')));
    await makeOpenCommunity(tester, name: name);
    await copyCommunityLink(tester);

    final made = owner.communitiesApi.communities.single;
    final guest = MockUsirApp(
      phone: MockPhone.regular(userId: '@uben:other.test'),
      links: {
        copied.single: LinkTarget.community(
          communityId: made.communityId,
          serverName: made.serverName,
          askFirst: true,
        ),
      },
      communities: MockCommunitiesApi(
        previews: {
          made.communityId: previewOf(
            id: made.communityId,
            name: name,
            joinMode: JoinMode.open,
          ),
        },
      ),
    );
    await tester.pumpWidget(const SizedBox());
    await tester.pumpWidget(UsirShell(core: guest, locale: const Locale('zh')));
    await joinByLink(tester, name: name, asksFirst: true);
  });
}
