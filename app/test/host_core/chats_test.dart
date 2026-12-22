// SPDX-License-Identifier: AGPL-3.0-only

// The streams of ChatsApi against the core library built for this machine
// (`cargo build -p usir-ffi` in core/ first). A function with a stream
// never fails: an error it returned would reach no listener and surface as
// an error nobody can catch.
@Tags(['host-core'])
library;

import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';

import '../support/core_harness.dart';

const _wait = Duration(seconds: 10);

/// Runs [body] and gives the errors that nobody caught while it ran or
/// shortly after, its own included.
Future<List<Object>> _uncaughtErrors(Future<void> Function() body) {
  final errors = <Object>[];
  final finished = Completer<List<Object>>();
  runZonedGuarded(() async {
    try {
      await body();
    } catch (error) {
      errors.add(error);
    }
    // A function's error arrives after its stream ended.
    await Future<void>.delayed(const Duration(milliseconds: 300));
    finished.complete(errors);
  }, (error, _) => errors.add(error));
  return finished.future;
}

void main() {
  setUpAll(loadHostCore);

  late UsirApp core;
  setUp(() async {
    final dir = await Directory.systemTemp.createTemp('usir-host-core-');
    addTearDown(() => dir.delete(recursive: true));
    core = await UsirApp.open(
      config: const AppConfig(appVersion: '0.0.0', locale: 'zh'),
      host: HostServices(
        dataDir: dir.path,
        cacheDir: dir.path,
        foreground: true,
        network: NetworkKind.unknown,
      ),
    );
    addTearDown(core.dispose);
  });

  test('the chat list starts with the whole list and does not fail', () async {
    List<ChatListDiff>? first;
    final errors = await _uncaughtErrors(() async {
      first = await core.chats().chatList().first.timeout(_wait);
    });
    expect(errors, isEmpty);
    expect(first, [const ChatListDiff.reset(items: [])]);
  });

  test('the blocked accounts start with the whole list', () async {
    List<BlockedAccount>? first;
    final errors = await _uncaughtErrors(() async {
      first = await core.chats().blockedAccounts().first.timeout(_wait);
    });
    expect(errors, isEmpty);
    expect(first, isEmpty);
  });

  test(
    'the settings of a chat that is not in the list end without a value',
    () async {
      List<ChatSettings>? events;
      final errors = await _uncaughtErrors(() async {
        events = await core
            .chats()
            .chatSettings(chatId: 'mock-chat-1')
            .toList()
            .timeout(_wait);
      });
      expect(errors, isEmpty);
      expect(events, isEmpty);
    },
  );
}
