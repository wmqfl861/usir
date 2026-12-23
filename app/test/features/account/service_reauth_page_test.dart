// SPDX-License-Identifier: AGPL-3.0-only

// The second verification at Google or Apple, for whatever asks for it.

@TestOn('linux')
library;

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_auth.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/account/reauth.dart';
import 'package:usir_app/features/account/service_reauth_page.dart';
import 'package:usir_app/features/security/l10n/security_localizations.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../../support/fake_system.dart';
import '../../support/opened_page.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';

const _me = 'me@example.org';
const _somebody = 'other@example.org';
const _google = LoginIdentity.google(email: _me);

/// The links that bring the answer of the service: about the user, about
/// somebody else, and that it did not let anybody in.
const _answer = 'usir://oidc#state=1&id_token=2';
const _wrongAnswer = 'usir://oidc#state=1&id_token=3';
const _refusal = 'usir://oidc#state=1&error=access_denied';

/// The phone of an account that logs in with [identity].
MockUsirApp _core([LoginIdentity identity = _google]) {
  final core = MockUsirApp(phone: MockPhone.regular(loginIdentity: identity));
  core.links[_answer] = const LinkTarget.loginCallback(email: _me);
  core.links[_wrongAnswer] = const LinkTarget.loginCallback(email: _somebody);
  core.linkErrors[_refusal] = MockLoginErrors.serviceFailed;
  return core;
}

/// The page with something that the app really asks it for, for pictures.
Widget _shown([LoginIdentity identity = _google]) => Builder(
  builder: (context) {
    final texts = SecurityLocalizations.of(context);
    return ServiceReauthPage(
      reauth: MockReauth(
        () {},
        phone: MockPhone.regular(loginIdentity: identity),
      ),
      texts: ReauthTexts(
        heading: texts.securityDeviceRemove,
        intro: texts.securityDeviceRemoveText('other'),
        action: texts.securityDeviceRemoveGo,
      ),
    );
  },
);

/// Asks for something that takes a verification, which is then done by
/// [goOn].
class _Asked {
  _Asked._(this.core, this.reauth);

  final MockUsirApp core;
  final MockReauth reauth;

  /// What each of the verifications came to.
  final results = <bool>[];

  static Future<_Asked> start(
    WidgetTester tester,
    FutureOr<void> Function() goOn, {
    LoginIdentity identity = _google,
    String? Function(UsirError error)? describe,
    bool hasComponent = true,
  }) async {
    final core = _core(identity);
    final asked = _Asked._(core, MockReauth(goOn, phone: core.phone));
    final system = FakeSystem(core);
    if (!hasComponent) system.components.clear();
    await tester.pumpWidget(
      UsirShell(
        key: UniqueKey(),
        core: core,
        system: system,
        locale: const Locale('zh'),
        home: Scaffold(
          body: Builder(
            builder: (context) => TextButton(
              onPressed: () async => asked.results.add(
                await verifyAgain(
                  context,
                  reauth: asked.reauth,
                  texts: ReauthTexts(
                    heading: '移除这台设备',
                    intro: '它会马上退出这个账号。',
                    action: '移除',
                    describe: describe == null
                        ? null
                        : (context, error) => describe(error),
                  ),
                ),
              ),
              child: const Text('below'),
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    await tapOn(tester, belowPage);
    return asked;
  }
}

Future<void> _comeBack(WidgetTester tester, [String link = _answer]) async {
  systemOf(tester).openLink(link);
  await settle(tester);
}

Future<void> _openBrowser(WidgetTester tester) async {
  systemOf(tester).components.clear();
  await tapOn(tester, key('service.go'));
}

void main() {
  setUpGoldens();

  pageGolden('service_reauth', core: _core, page: _shown);

  pageGolden(
    'service_reauth_browser',
    core: _core,
    page: _shown,
    act: _openBrowser,
  );

  pageGolden(
    'service_reauth_other',
    core: _core,
    page: _shown,
    act: (tester) async {
      systemOf(tester).serviceAccount = _somebody;
      await tapOn(tester, key('service.go'));
    },
  );

  pageGolden(
    'service_reauth_unknown',
    core: _core,
    page: () => _shown(const LoginIdentity.apple()),
    act: (tester) async {
      systemOf(tester).hasBrowser = false;
      await _openBrowser(tester);
    },
  );

  testWidgets('says first what the user is about to confirm', (tester) async {
    var done = 0;
    final asked = await _Asked.start(tester, () => done++);
    expect(find.text('移除这台设备'), findsOneWidget);
    expect(find.text('它会马上退出这个账号。'), findsOneWidget);
    expect(find.text(_me), findsOneWidget);
    expect(done, 0);

    await tapOn(tester, key('service.go'));
    expect(done, 1);
    expect(asked.results, [true]);
    expect(find.byType(ServiceReauthPage), findsNothing);
    expect(systemOf(tester).loginPages, isEmpty);
  });

  testWidgets('goes on by itself with the answer from the browser', (
    tester,
  ) async {
    var done = 0;
    final asked = await _Asked.start(tester, () => done++, hasComponent: false);
    await tapOn(tester, key('service.go'));
    expect(systemOf(tester).loginPages, ['https://login.example/google']);
    expect(done, 0);
    await tapOn(tester, key('service.openAgain'));
    expect(systemOf(tester).loginPages, hasLength(2));

    await _comeBack(tester);
    expect(done, 1);
    expect(asked.results, [true]);
    expect(find.byType(ServiceReauthPage), findsNothing);
  });

  testWidgets('does nothing for whoever goes back', (tester) async {
    var done = 0;
    final asked = await _Asked.start(tester, () => done++, hasComponent: false);
    await tapOn(tester, key('service.go'));
    await goBack(tester);
    expect(asked.results, [false]);
    await _comeBack(tester);
    expect(done, 0);
    expect(asked.reauth.isVerified, isFalse);
  });

  testWidgets('takes the account of nobody else', (tester) async {
    var done = 0;
    await _Asked.start(tester, () => done++);
    final system = systemOf(tester)..serviceAccount = _somebody;
    await tapOn(tester, key('service.go'));
    expect(done, 0);
    expect(find.textContaining('不是这个账号用的'), findsOneWidget);

    system.serviceAccount = _me;
    await tapOn(tester, key('service.go'));
    expect(done, 1);
  });

  testWidgets('not from the browser either', (tester) async {
    var done = 0;
    await _Asked.start(tester, () => done++, hasComponent: false);
    await tapOn(tester, key('service.go'));
    await _comeBack(tester, _wrongAnswer);
    expect(done, 0);
    expect(find.textContaining('不是这个账号用的'), findsOneWidget);

    await tapOn(tester, key('service.go'));
    expect(find.textContaining('不是这个账号用的'), findsNothing);
    await _comeBack(tester);
    expect(done, 1);
  });

  testWidgets('can start again after the service said no', (tester) async {
    var done = 0;
    await _Asked.start(tester, () => done++, hasComponent: false);
    await tapOn(tester, key('service.go'));
    await _comeBack(tester, _refusal);
    expect(done, 0);
    expect(find.textContaining('Google 没有让你登录'), findsOneWidget);
    await tapOn(tester, key('service.go'));
    await _comeBack(tester);
    expect(done, 1);
  });

  testWidgets('closing the component changes nothing', (tester) async {
    var done = 0;
    await _Asked.start(tester, () => done++);
    final system = systemOf(tester)..serviceAccount = null;
    await tapOn(tester, key('service.go'));
    expect(done, 0);
    expect(canTap(tester, key('service.go')), isTrue);
    system.serviceAccount = _me;
    await tapOn(tester, key('service.go'));
    expect(done, 1);
  });

  testWidgets('says so when this phone has no way there', (tester) async {
    await _Asked.start(tester, () {}, hasComponent: false);
    systemOf(tester).hasBrowser = false;
    await tapOn(tester, key('service.go'));
    expect(find.byType(NoticeCard), findsOneWidget);
    systemOf(tester).hasBrowser = true;
    await tapOn(tester, key('service.go'));
    expect(key('service.openAgain'), findsOneWidget);
  });

  testWidgets('no way to the server, and then there is', (tester) async {
    var done = 0;
    final asked = await _Asked.start(tester, () => done++);
    asked.core.phone.serverError = MockErrors.offline;
    await tapOn(tester, key('service.go'));
    expect(find.textContaining('网络'), findsOneWidget);
    asked.core.phone.serverError = null;
    await tapOn(tester, key('service.go'));
    expect(done, 1);
  });

  testWidgets('says why it was not done, and does it with the same answer', (
    tester,
  ) async {
    UsirError? problem = MockLoginErrors.ownsCommunities;
    var done = 0;
    await _Asked.start(
      tester,
      () {
        if (problem case final problem?) throw problem;
        done++;
      },
      describe: (error) => error.kind == ErrorKind.conflict ? '你还有社群' : null,
      hasComponent: false,
    );
    await tapOn(tester, key('service.go'));
    await _comeBack(tester);
    expect(find.text('你还有社群'), findsOneWidget);
    expect(find.text('移除'), findsOneWidget);

    problem = null;
    await tapOn(tester, key('reauth.go'));
    expect(done, 1);
    expect(systemOf(tester).loginPages, hasLength(1));
    expect(find.byType(ServiceReauthPage), findsNothing);
  });

  testWidgets('nobody leaves while it is being done', (tester) async {
    final answer = Completer<void>();
    final asked = await _Asked.start(tester, () => answer.future);
    await tapOn(tester, key('service.go'));
    await goBack(tester);
    expect(find.byType(ServiceReauthPage), findsOneWidget);
    // Another answer changes nothing any more.
    await _comeBack(tester);
    answer.complete();
    await settle(tester);
    expect(find.byType(ServiceReauthPage), findsNothing);
    expect(asked.results, [true]);
  });
}
