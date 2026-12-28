// SPDX-License-Identifier: AGPL-3.0-only

// The mock core behaves like the real one where the app can tell, and the
// throwing stand-in catches calls that bypass it.

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/generated/api/selfcheck.dart';
import 'package:usir_app/core_api/generated/api/task.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_task.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/core_api/mock/throwing_core.dart';

void main() {
  setUpAll(installThrowingCore);

  test('a stream gives the current value first, then the changes', () async {
    final core = MockUsirApp();
    final states = <SessionPhase>[];
    final subscription = core.sessionState().listen(
      (state) => states.add(state.phase),
    );
    await pumpEventQueue();
    core.session.value = const SessionState(
      phase: SessionPhase.signedIn,
      userId: '@a:usir.test',
    );
    await pumpEventQueue();
    await subscription.cancel();
    expect(states, [SessionPhase.signedOut, SessionPhase.signedIn]);

    // A later listener starts from the value as it is now.
    expect((await core.sessionState().first).phase, SessionPhase.signedIn);
  });

  group('a link does what belongs where it came in', () {
    const alice = LinkTarget.user(
      userId: '@alice:usir.test',
      serverName: 'usir.test',
      askFirst: false,
    );
    const reading = LinkTarget.community(
      communityId: 'reading',
      serverName: 'hs2.usir.test',
      askFirst: true,
    );
    const newPhone = LinkTarget.migration(deviceId: 'NEW');
    late MockUsirApp core;
    setUp(() {
      core = MockUsirApp(
        phone: MockPhone.regular(),
        links: {
          'usir://u#alice': alice,
          'usir://c#reading': reading,
          'usir://m#new': newPhone,
          'usir://oidc#state': const LinkTarget.loginCallback(),
        },
      );
      // The user is logging in with Google.
      core.phone.serviceCheck = MockServiceCheck(LoginService.google);
    });

    test('by the kind of link and the entry', () async {
      LinkTarget notHere(LinkKind kind) => LinkTarget.notHere(kind: kind);
      const verified = LinkTarget.verifiedInPerson(userId: '@alice:usir.test');
      const web = LinkTarget.web(
        url: 'https://example.org/a?b#c',
        host: 'example.org',
      );
      for (final (link, inPerson, migration, scan, opened, paste) in [
        (
          'usir://u#alice',
          verified,
          notHere(LinkKind.user),
          alice,
          alice,
          alice,
        ),
        (
          'usir://c#reading',
          notHere(LinkKind.community),
          notHere(LinkKind.community),
          reading,
          reading,
          reading,
        ),
        (
          'usir://m#new',
          notHere(LinkKind.migration),
          newPhone,
          notHere(LinkKind.migration),
          notHere(LinkKind.migration),
          notHere(LinkKind.migration),
        ),
        (
          'usir://oidc#state',
          notHere(LinkKind.loginCallback),
          notHere(LinkKind.loginCallback),
          notHere(LinkKind.loginCallback),
          const LinkTarget.loginCallback(),
          notHere(LinkKind.loginCallback),
        ),
        (
          ' https://example.org/a?b#c\n',
          notHere(LinkKind.other),
          notHere(LinkKind.other),
          web,
          web,
          web,
        ),
        for (final other in ['javascript:alert(1)', 'https://', 'hello', ''])
          (
            other,
            notHere(LinkKind.other),
            notHere(LinkKind.other),
            notHere(LinkKind.other),
            notHere(LinkKind.other),
            notHere(LinkKind.other),
          ),
      ]) {
        for (final (entry, target) in [
          (const LinkEntry.inPersonScan(), inPerson),
          (const LinkEntry.migrationScan(), migration),
          (const LinkEntry.scan(), scan),
          (const LinkEntry.opened(), opened),
          (const LinkEntry.paste(), paste),
        ]) {
          expect(
            await core.openLink(link: link, entry: entry),
            target,
            reason: '$link, $entry',
          );
        }
      }
    });

    test('one of ours that is not right is malformed', () async {
      for (final entry in const [
        LinkEntry.inPersonScan(),
        LinkEntry.migrationScan(),
        LinkEntry.scan(),
        LinkEntry.opened(),
        LinkEntry.paste(),
      ]) {
        await expectLater(
          core.openLink(link: 'usir://u#', entry: entry),
          throwsA(
            isA<UsirError>()
                .having((e) => e.code, 'code', 'USIR_LINK_MALFORMED')
                .having((e) => e.kind, 'kind', ErrorKind.invalidInput),
          ),
        );
      }
    });

    test('verifying in person marks the contact, or warns', () async {
      const contact = ContactRef.user(userId: '@alice:usir.test');
      const chat = ContactRef.chat(chatId: 'chat-1');
      final contacts = core.securityApi.contacts;
      contacts[chat] = const ContactIdentity(
        userId: '@alice:usir.test',
        kind: AccountKind.keyIdentity,
        state: ContactIdentityState.warning(reason: WarningReason.notRight),
        verifiedInPerson: false,
        linkMismatch: false,
        notAsScanned: false,
      );
      // Opening the link does not verify anything.
      await core.openLink(
        link: 'usir://u#alice',
        entry: const LinkEntry.scan(),
      );
      expect(contacts.keys, [chat]);

      core.securityApi.impostors.add('@alice:usir.test');
      Future<LinkTarget> scan() => core.openLink(
        link: 'usir://u#alice',
        entry: const LinkEntry.inPersonScan(contact: chat),
      );
      await expectLater(
        scan(),
        throwsA(
          isA<UsirError>().having(
            (e) => e.code,
            'code',
            'USIR_SECURITY_IN_PERSON_MISMATCH',
          ),
        ),
      );
      for (final ref in [contact, chat]) {
        final identity = await core.security().contactIdentity(contact: ref);
        expect(identity.verifiedInPerson, isFalse);
        expect(identity.notAsScanned, isTrue);
      }

      core.securityApi.impostors.clear();
      await scan();
      for (final ref in [contact, chat]) {
        final identity = await core.security().contactIdentity(contact: ref);
        expect(identity.verifiedInPerson, isTrue);
        expect(identity.notAsScanned, isFalse);
        expect(identity.state, const ContactIdentityState.fine());
      }
    });

    test('a chat goes on once the user trusts its peer', () async {
      ChatSummary chat(String id, String peer) => ChatSummary(
        chatId: id,
        peerUserId: peer,
        state: ChatState.active,
        unreadCount: 0,
        muted: false,
        blocked: false,
        alerts: const [ChatAlert.identityChanged],
      );
      ContactIdentity changed(String userId) => ContactIdentity(
        userId: userId,
        kind: AccountKind.regular,
        state: const ContactIdentityState.changed(
          change: IdentityChange.reset(),
          wasVerifiedInPerson: false,
        ),
        verifiedInPerson: false,
        linkMismatch: false,
        notAsScanned: false,
        shown: 'now',
      );
      const alice = '@alice:usir.test';
      const bob = '@bob:usir.test';
      const bobsChat = ContactRef.chat(chatId: 'b');
      const bobHimself = ContactRef.user(userId: bob);
      final chats = MockChatsApi(chats: [chat('a', alice), chat('b', bob)]);
      final core = MockUsirApp(
        phone: MockPhone.regular(),
        chats: chats,
        links: {
          'usir://u#alice': const LinkTarget.user(
            userId: alice,
            serverName: 'usir.test',
            askFirst: false,
          ),
        },
        security: MockSecurityApi(
          contacts: {bobsChat: changed(bob), bobHimself: changed(bob)},
        ),
      );
      List<int> alerts() => [
        for (final chat in chats.chats) chat.alerts.length,
      ];
      expect(alerts(), [1, 1]);

      await core.security().confirmContact(contact: bobsChat, shown: 'now');
      expect(alerts(), [1, 0]);
      // It is the same account, however the app asks for it.
      final contacts = core.securityApi.contacts;
      expect(contacts[bobHimself]!.state, const ContactIdentityState.fine());

      Future<LinkTarget> scan() => core.openLink(
        link: 'usir://u#alice',
        entry: const LinkEntry.inPersonScan(),
      );
      await scan();
      expect(alerts(), [0, 0]);

      // And waits again after a scan that does not fit.
      core.securityApi.impostors.add(alice);
      await expectLater(scan(), throwsA(isA<UsirError>()));
      expect(alerts(), [1, 0]);
    });

    test('the code of another account verifies nobody', () async {
      const member = ContactRef.member(communityId: 'reading', memberId: 'm1');
      const chat = ContactRef.chat(chatId: 'chat-1');
      ContactIdentity of(String? userId) => ContactIdentity(
        userId: userId,
        kind: AccountKind.regular,
        state: const ContactIdentityState.fine(),
        verifiedInPerson: false,
        linkMismatch: false,
        notAsScanned: false,
      );
      final security = core.securityApi
        ..contacts[chat] = of('@bob:usir.test')
        // A community does not show the accounts of its members.
        ..contacts[member] = of(null)
        ..accounts[member] = '@bob:usir.test';
      Future<LinkTarget> scan(ContactRef? contact) => core.openLink(
        link: 'usir://u#alice',
        entry: LinkEntry.inPersonScan(contact: contact),
      );
      for (final bob in [
        chat,
        member,
        const ContactRef.user(userId: '@bob:usir.test'),
      ]) {
        expect(
          await scan(bob),
          const LinkTarget.anotherAccount(userId: '@alice:usir.test'),
        );
      }
      expect(security.contacts.keys, [chat, member]);
      expect(
        security.contacts.values.where((known) => known.verifiedInPerson),
        isEmpty,
      );
      await expectLater(
        scan(const ContactRef.chat(chatId: 'gone')),
        throwsA(
          isA<UsirError>().having((e) => e.kind, 'kind', ErrorKind.notFound),
        ),
      );

      security.accounts[member] = '@alice:usir.test';
      expect(
        await scan(member),
        const LinkTarget.verifiedInPerson(userId: '@alice:usir.test'),
      );
      expect(security.contacts[member]!.verifiedInPerson, isTrue);
      expect(security.contacts[chat]!.verifiedInPerson, isFalse);
    });

    test('the own code verifies nobody', () async {
      core.session.value = const SessionState(
        phase: SessionPhase.signedIn,
        userId: '@alice:usir.test',
      );
      expect(
        await core.openLink(
          link: 'usir://u#alice',
          entry: const LinkEntry.inPersonScan(),
        ),
        const LinkTarget.notHere(kind: LinkKind.user),
      );
      expect(core.securityApi.contacts, isEmpty);
    });
  });

  test('hands out the same interface objects every time', () {
    final core = MockUsirApp();
    expect(core.chats(), same(core.chats()));
    expect(core.isDisposed, isFalse);
    core.dispose();
    expect(core.isDisposed, isTrue);
  });

  test('a task reports progress, can be cancelled and ends', () async {
    final task = MockTaskHandle();
    final seen = <BigInt>[];
    final done = task.progress().forEach((p) => seen.add(p.done));
    task.report(TaskProgress(done: BigInt.one, stage: 'copy'));
    task.finish();
    await done;
    await task.wait();
    expect(seen, [BigInt.one]);

    final cancelled = MockTaskHandle();
    await cancelled.cancel();
    expect(cancelled.cancelRequested, isTrue);
    await expectLater(
      cancelled.wait(),
      throwsA(
        isA<UsirError>().having((e) => e.kind, 'kind', ErrorKind.cancelled),
      ),
    );
  });

  test('calls that bypass the mock core fail loudly', () {
    expect(
      () => runSelfcheck(dir: '/tmp'),
      throwsA(
        isA<StateError>().having(
          (e) => e.message,
          'message',
          contains('crateApiSelfcheckRunSelfcheck'),
        ),
      ),
    );
    expect(
      () => UsirApp.open(
        config: const AppConfig(appVersion: '0', locale: 'zh'),
        host: const HostServices(
          dataDir: '/tmp',
          cacheDir: '/tmp',
          foreground: true,
          network: NetworkKind.unknown,
        ),
      ),
      throwsStateError,
    );
  });
}
