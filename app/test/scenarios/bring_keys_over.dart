// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "bring the encryption keys over to another phone, and back",
// run against the mock core (test/) and on this machine with the real core
// library and a real server (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/features/moving/emoji_to_compare.dart';

import '../support/core_harness.dart';
import 'communities.dart';
import 'first_start.dart';
import 'google_sign_up.dart';
import 'messages.dart';
import 'see_own_account.dart';
import 'two_phones.dart';

/// The account on the first of [phones], which logs in with Google, moves to
/// the other one, which has none yet: the user types the recovery [password]
/// there. Then it moves back, and the user, who has both phones at hand, only
/// looks whether they show the same emoji.
///
/// Each time the phone that has the account shows contacts the same QR code,
/// and reads what was written in an encrypted community before. In the end the
/// shell shows the first phone, and the user dissolves the community, which is
/// theirs: nobody can delete their account before. Without [messages] there is
/// no community, for a core library that sends nothing to one yet.
Future<void> bringKeysOver(
  WidgetTester tester,
  TwoPhones phones, {
  required String password,
  String? server,
  bool messages = true,
}) async {
  Future<void> tap(String key) => tapWhenFound(tester, find.byKey(Key(key)));
  Future<void> comes(String key) =>
      pumpUntilFound(tester, find.byKey(Key(key)));

  const community = '读书会';
  const question = '下次读哪一本？';
  const answer = '《海底两万里》';
  Future<void> inCommunity(Future<void> Function() steps) async {
    if (!messages) return;
    await enterCommunity(tester, name: community, mode: JoinMode.approval);
    await steps();
  }

  await phones.useFirst();
  final code = await seeOwnCode(tester);
  if (messages) {
    await makeCommunity(tester, name: community, mode: JoinMode.approval);
    await writeMessage(tester, question);
    await tapWhenFound(tester, find.byType(BackButton));
  }

  await phones.useOther();
  if (server != null) await chooseServer(tester, server);
  await tap('welcome.google');
  await logInWithGoogle(tester);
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

  await phones.useFirst();
  await tap('banner.readOnly');
  await tap('readOnly.logIn');
  await logInWithGoogle(tester);
  await tap('moving.server');
  await tap('restore.oldPhone');
  await phones.useOther();
  await tap('newPhone.request');
  await tap('request.me');
  final emoji = await _emoji(tester);
  await phones.useFirst();
  expect(await _emoji(tester), emoji);
  await tap('verify.same');
  await phones.useOther();
  await tap('verify.same');
  await tap('verify.done');
  await phones.useFirst();
  await _use(tester);
  await phones.useOther();
  await comes('banner.readOnly');

  await phones.useFirst();
  expect(await seeOwnCode(tester), code);
  await inCommunity(() async {
    await findMessage(tester, question);
    await findMessage(tester, answer);
    await dissolveCommunity(tester);
  });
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
