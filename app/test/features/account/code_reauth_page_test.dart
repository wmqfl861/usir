// SPDX-License-Identifier: AGPL-3.0-only

// The second verification with a code, for whatever asks for it.

@TestOn('linux')
library;

import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_auth.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/account/code_page.dart';
import 'package:usir_app/features/account/code_reauth_page.dart';
import 'package:usir_app/features/account/reauth.dart';
import 'package:usir_app/features/security/l10n/security_localizations.dart';

import '../../support/opened_page.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';

/// A verification with [reauth] for something that the page calls by name.
CodeReauthPage _page(
  Reauth reauth, {
  String? Function(UsirError error)? describe,
}) => CodeReauthPage(
  reauth: reauth,
  texts: ReauthTexts(
    heading: '移除这台设备',
    intro: '它会马上退出这个账号。',
    action: '移除',
    describe: describe == null ? null : (context, error) => describe(error),
  ),
);

/// The same with something that the app really asks it for, for pictures.
Widget _shown(MockPhone phone) => Builder(
  builder: (context) {
    final texts = SecurityLocalizations.of(context);
    return CodeReauthPage(
      reauth: MockReauth(() {}, phone: phone),
      texts: ReauthTexts(
        heading: texts.securityGuardRemoveHeading,
        intro: texts.securityGuardRemoveText,
        action: texts.securityGuardRemove,
      ),
    );
  },
);

void main() {
  setUpGoldens();

  pageGolden('code_reauth', page: () => _shown(MockPhone.regular()));

  pageGolden(
    'code_reauth_limit',
    page: () => _shown(
      MockPhone.regular(
        loginIdentity: const LoginIdentity.phone(number: '+8613800138000'),
      )..serverError = MockLoginErrors.deliveryLimitExceeded,
    ),
    act: (tester) => tapOn(tester, key('reauth.send')),
  );

  /// Opens the page for [goOn] from another one.
  Future<MockReauth> start(
    WidgetTester tester,
    FutureOr<void> Function() goOn, {
    String? Function(UsirError error)? describe,
  }) async {
    final phone = MockPhone.regular();
    final reauth = MockReauth(goOn, phone: phone);
    await pumpPage(
      tester,
      MockUsirApp(phone: phone),
      _page(reauth, describe: describe),
    );
    return reauth;
  }

  testWidgets('sends a code only once the user knows what for', (tester) async {
    var done = 0;
    final reauth = await start(tester, () => done++);
    expect(find.text('移除这台设备'), findsOneWidget);
    expect(find.text('它会马上退出这个账号。'), findsOneWidget);
    expect(reauth.codesSent, 0);

    await tapOn(tester, key('reauth.send'));
    expect(reauth.codesSent, 1);
    expect(find.text('移除'), findsOneWidget);
    await typeInto(tester, key('code.field'), '000000');
    expect(find.textContaining('验证码不对'), findsOneWidget);
    expect(done, 0);

    await typeInto(tester, key('code.field'), MockCodeCheck.code);
    expect(done, 1);
    expect(find.byType(CodeReauthPage), findsNothing);
    expect(belowPage, findsOneWidget);
  });

  testWidgets('no code can be sent, and then it can', (tester) async {
    final reauth = await start(tester, () {});
    reauth.phone.serverError = MockErrors.offline;
    await tapOn(tester, key('reauth.send'));
    expect(find.textContaining('网络'), findsOneWidget);
    expect(find.byType(CodePage), findsNothing);
    reauth.phone.serverError = null;
    await tapOn(tester, key('reauth.send'));
    expect(find.byType(CodePage), findsOneWidget);
  });

  testWidgets('says why it was not done, and does it at the next try', (
    tester,
  ) async {
    UsirError? problem = MockLoginErrors.ownsCommunities;
    var done = 0;
    await start(tester, () {
      if (problem case final problem?) throw problem;
      done++;
    }, describe: (error) => error.kind == ErrorKind.conflict ? '你还有社群' : null);
    await tapOn(tester, key('reauth.send'));
    await typeInto(tester, key('code.field'), MockCodeCheck.code);
    expect(find.text('你还有社群'), findsOneWidget);

    // What it does not know comes from the texts of a login.
    problem = MockErrors.offline;
    await tapOn(tester, key('code.go'));
    expect(find.text('你还有社群'), findsNothing);
    expect(find.textContaining('网络'), findsOneWidget);

    problem = null;
    await tapOn(tester, key('code.go'));
    expect(done, 1);
    expect(find.byType(CodeReauthPage), findsNothing);
  });

  testWidgets('nobody leaves while it is being done', (tester) async {
    final answer = Completer<void>();
    await start(tester, () => answer.future);
    await tapOn(tester, key('reauth.send'));
    await typeInto(tester, key('code.field'), MockCodeCheck.code);
    await goBack(tester);
    expect(find.byType(CodeReauthPage), findsOneWidget);
    answer.complete();
    await settle(tester);
    expect(find.byType(CodeReauthPage), findsNothing);
  });
}
