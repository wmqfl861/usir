// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "bring the encryption keys over to another phone, and back",
// run against the mock core (test/) and on this machine with the real core
// library and a real server (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/features/moving/emoji_to_compare.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../support/core_harness.dart';
import 'communities.dart';
import 'first_start.dart';
import 'google_sign_up.dart';
import 'messages.dart';
import 'see_own_account.dart';

/// The account on the phone with [core], which logs in with Google, moves to
/// the phone with [other], which has none yet: the user types the recovery
/// [password] there. Then it moves back, and the user, who has both phones at
/// hand, only looks whether they show the same emoji.
///
/// Each time the phone that has the account shows contacts the same QR code,
/// and reads what was written in an encrypted community before. In the end the
/// shell shows the first phone, and the user dissolves the community, which is
/// theirs: nobody can delete their account before. Without [messages] there is
/// no community, for a core library that sends nothing to one yet.
Future<void> bringKeysOver(
  WidgetTester tester, {
  required UsirApp core,
  required LoginInBrowser browser,
  required UsirApp other,
  required LoginInBrowser otherBrowser,
  required String password,
  String? server,
  bool messages = true,
}) async {
  Future<void> tap(String key) => tapWhenFound(tester, find.byKey(Key(key)));
  Future<void> comes(String key) =>
      pumpUntilFound(tester, find.byKey(Key(key)));
  const locale = Locale('zh');
  final phones = [
    UsirShell(core: core, system: browser, locale: locale),
    UsirShell(core: other, system: otherBrowser, locale: locale),
  ];
  Future<void> useFirst() => tester.pumpWidget(_SideBySide(phones, inUse: 0));
  Future<void> useOther() => tester.pumpWidget(_SideBySide(phones, inUse: 1));

  const community = '读书会';
  const question = '下次读哪一本？';
  const answer = '《海底两万里》';
  Future<void> inCommunity(Future<void> Function() steps) async {
    if (!messages) return;
    await enterCommunity(tester, name: community, mode: JoinMode.approval);
    await steps();
  }

  await useFirst();
  final code = await seeOwnCode(tester);
  if (messages) {
    await makeCommunity(tester, name: community, mode: JoinMode.approval);
    await writeMessage(tester, question);
    await tapWhenFound(tester, find.byType(BackButton));
  }

  await useOther();
  if (server != null) await chooseServer(tester, server);
  await tap('welcome.google');
  await _logIn(tester);
  await tap('moving.server');
  await tap('restore.secret');
  await typeWhenFound(tester, find.byKey(const Key('restore.field')), password);
  await tap('restore.go');
  await _use(tester);
  expect(await seeOwnCode(tester), code);
  await inCommunity(() async {
    await findMessage(tester, question);
    await writeMessage(tester, answer);
    await tapWhenFound(tester, find.byType(BackButton));
  });

  await useFirst();
  await tap('banner.readOnly');
  await tap('readOnly.logIn');
  await _logIn(tester);
  await tap('moving.server');
  await tap('restore.oldPhone');
  await useOther();
  await tap('newPhone.request');
  await tap('request.me');
  final emoji = await _emoji(tester);
  await useFirst();
  expect(await _emoji(tester), emoji);
  await tap('verify.same');
  await useOther();
  await tap('verify.same');
  await tap('verify.done');
  await useFirst();
  await _use(tester);
  await useOther();
  await comes('banner.readOnly');

  await useFirst();
  expect(await seeOwnCode(tester), code);
  await inCommunity(() async {
    await findMessage(tester, question);
    await findMessage(tester, answer);
    await dissolveCommunity(tester);
  });
}

/// The app on two phones that lie side by side, with the one [inUse] on the
/// screen. The other one goes on with its page meanwhile, but nothing moves
/// on it.
class _SideBySide extends StatelessWidget {
  const _SideBySide(this.phones, {required this.inUse});

  final List<Widget> phones;
  final int inUse;

  @override
  Widget build(BuildContext context) => Stack(
    textDirection: TextDirection.ltr,
    fit: StackFit.expand,
    children: [
      for (final (i, phone) in phones.indexed)
        Offstage(
          offstage: i != inUse,
          child: TickerMode(enabled: i == inUse, child: phone),
        ),
    ],
  );
}

/// Logs in with Google. The account is on the other phone still.
Future<void> _logIn(WidgetTester tester) async {
  await tapWhenFound(tester, find.byKey(const Key('service.go')));
  await tapWhenFound(tester, find.byKey(const Key('service.logIn')));
}

/// The emoji that the phone in use shows.
Future<List<VerificationEmoji>> _emoji(WidgetTester tester) async {
  final shown = find.byType(EmojiToCompare);
  await pumpUntilFound(tester, shown);
  return tester.widget<EmojiToCompare>(shown).emoji;
}

/// The keys are on the phone in use, and the account comes to it.
Future<void> _use(WidgetTester tester) async {
  await tapWhenFound(tester, find.byKey(const Key('restore.done')));
  await tapWhenFound(tester, find.byKey(const Key('moving.start')));
  await pumpUntilFound(tester, find.byKey(const Key('tab.messages')));
  await tester.pumpAndSettle();
  expect(find.byKey(const Key('banner.readOnly')), findsNothing);
}
