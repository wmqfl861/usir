// SPDX-License-Identifier: AGPL-3.0-only

// CommunitiesApi against the core library built for this machine
// (`cargo build -p usir-ffi` in core/ first), on a phone without an account.
// A function with a stream never fails: an error it returned would reach no
// listener and surface as an error nobody can catch. The streams of Community
// cannot be reached here: without an account no community opens.
@Tags(['host-core'])
library;

import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/communities.dart';
import 'package:usir_app/core_api/generated/api/error.dart';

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

  test(
    'the community list starts with the whole list and does not fail',
    () async {
      List<CommunityListDiff>? first;
      final errors = await _uncaughtErrors(() async {
        first = await core.communities().communityList().first.timeout(_wait);
      });
      expect(errors, isEmpty);
      expect(first, [const CommunityListDiff.reset(items: [])]);
    },
  );

  test('the other functions fail as the caller can catch', () async {
    final communities = core.communities();
    const id = 'usir.example/!space';
    for (final (call, kind) in [
      (() => communities.openCommunity(communityId: id), ErrorKind.notFound),
      (
        () => communities.openCommunity(communityId: ''),
        ErrorKind.invalidInput,
      ),
      (
        () => communities.joinCommunity(communityId: id),
        ErrorKind.unauthorized,
      ),
    ]) {
      Object? caught;
      final errors = await _uncaughtErrors(() async {
        try {
          await call();
        } on UsirError catch (error) {
          caught = error;
        }
      });
      expect(errors, isEmpty);
      expect(caught, isA<UsirError>().having((e) => e.kind, 'kind', kind));
    }
  });
}
