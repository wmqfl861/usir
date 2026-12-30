// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/mock/mock_auth.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/account/forgotten_guard_page.dart';
import 'package:usir_app/features/account/operator_contact.dart';
import 'package:usir_app/features/common/common.dart';

import '../../support/opened_page.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import 'pages.dart';

/// A phone that reaches [own], whose operator says [contact].
MockServer _server(OperatorContact contact) =>
    MockServer(name: own, contact: contact);

void main() {
  setUpGoldens();

  pageGolden(
    'forgotten_guard',
    core: () => newPhone(servers: [_server(ownContact)]),
    page: () => const ForgottenGuardPage(server: own),
  );

  pageGolden(
    'forgotten_guard_no_contact',
    core: () => newPhone(servers: [_server(MockServer.noContact)]),
    page: () => const ForgottenGuardPage(server: own),
  );

  testWidgets('has a row for each of the ways that there are', (tester) async {
    for (final (contact, rows) in const [
      (ownContact, ['邮箱', '网页']),
      (OperatorContact(email: 'help@example.org'), ['邮箱']),
      (OperatorContact(page: 'https://example.org/help'), ['网页']),
      (MockServer.noContact, <String>[]),
    ]) {
      await pumpPage(
        tester,
        newPhone(servers: [_server(contact)]),
        OperatorContactSection(server: _server(contact).info.value),
      );
      expect([
        for (final row in tester.widgetList<CopyRow>(find.byType(CopyRow)))
          row.title,
      ], rows);
      // What to keep to oneself stands there with every way to write to them.
      expect(
        find.textContaining(_needs),
        rows.isEmpty ? findsNothing : findsOneWidget,
      );
    }
  });

  testWidgets('leaves out what the page has said already', (tester) async {
    await pumpPage(
      tester,
      newPhone(servers: [_server(ownContact)]),
      OperatorContactSection(
        server: _server(ownContact).info.value,
        saysNeeds: false,
      ),
    );
    expect(find.textContaining('App 没有核实过'), findsOneWidget);
    expect(find.textContaining(_needs), findsNothing);
  });

  testWidgets('says that it asks, and asks again when that fails', (
    tester,
  ) async {
    final auth = _SlowAuth();
    final server = _server(ownContact)..error = MockErrors.offline;
    await pumpPage(
      tester,
      MockUsirApp(
        auth: auth,
        phone: MockPhone(servers: [server]),
      ),
      const ForgottenGuardPage(server: own),
    );
    final asking = find.text('正在问服务器怎样找到运营者');
    expect(asking, findsOneWidget);
    expect(find.text('help@example.org'), findsNothing);

    auth.answers.complete();
    await settle(tester);
    expect(asking, findsNothing);
    expect(find.textContaining('连不上服务器'), findsOneWidget);

    server.error = null;
    await tapOn(tester, key('contact.retry'));
    expect(find.textContaining('连不上服务器'), findsNothing);
    expect(find.text('help@example.org'), findsOneWidget);
  });

  testWidgets('asks the own server itself once the login is over', (
    tester,
  ) async {
    final phone = MockPhone.regular(userId: '@umockaccountaaaa:$own');
    final core = MockUsirApp(phone: phone);
    final server = phone.servers[own]!
      ..update(contact: ownContact)
      ..error = MockErrors.offline;
    await pumpPage(tester, core, const OwnOperatorContact(server: own));
    // The core library keeps up with it.
    expect(find.text('help@example.org'), findsOneWidget);

    phone.endSession(SessionReason.loggedOut);
    await settle(tester);
    expect(find.text('help@example.org'), findsNothing);
    server.error = null;
    await tapOn(tester, key('contact.retry'));
    expect(find.text('help@example.org'), findsOneWidget);

    // It asks no other server.
    await pumpPage(tester, core, const OwnOperatorContact(server: official));
    expect(find.byType(AskedOperatorContact), findsNothing);
    expect(find.byType(OperatorContactSection), findsNothing);
  });
}

/// What no operator needs begins with this.
const _needs = '运营者用不着你的 12 个词、密钥文件';

/// Takes its time to say what a server says about itself.
class _SlowAuth extends MockAuthApi {
  final answers = Completer<void>();

  @override
  Future<ServerInfo> serverInfo({required String server}) async {
    await answers.future;
    return super.serverInfo(server: server);
  }
}
