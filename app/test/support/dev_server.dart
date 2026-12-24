// SPDX-License-Identifier: AGPL-3.0-only

// The development environment (tools/dev/env.sh up), for the tests that run
// against a real server.

import 'dart:convert';
import 'dart:io';

/// The first of its two servers.
const devServer = 'hs1.usir.test';

/// Where that one answers its operator on this machine.
const _console = 'http://127.0.0.1:8008/_usir/admin/v1';

/// Where its mail ends up (Mailpit).
const _inbox = 'http://127.0.0.1:8025/api/v1';

/// Where its stand-ins for the services of others are, Google among them
/// (server/deploy/dev/fakes/).
const _standIns = 'http://127.0.0.1:8090';

/// The link with which Google sends [person] back to the app from the login
/// page [page]. Whom it does not know has an account there from now on.
Future<String> linkFromGoogle(Uri page, {required String person}) async {
  final client = HttpClient();
  try {
    final query = {...page.queryParameters, 'login_hint': person};
    final standIn = Uri.parse('$_standIns/oidc/google/authorize');
    final request = await client.getUrl(
      standIn.replace(queryParameters: query),
    );
    request.followRedirects = false;
    final answer = await request.close();
    await answer.drain<void>();
    return answer.headers.value(HttpHeaders.locationHeader)!;
  } finally {
    client.close(force: true);
  }
}

/// The code in the mail number [number] to [address], which may still be on
/// its way.
Future<String> codeFromMail(String address, {int number = 1}) async {
  final client = HttpClient();
  try {
    Future<Map<String, Object?>> get(String path) async {
      final request = await client.getUrl(Uri.parse('$_inbox/$path'));
      final answer = await request.close();
      final body = await answer.transform(utf8.decoder).join();
      return jsonDecode(body) as Map<String, Object?>;
    }

    final waiting = Stopwatch()..start();
    while (waiting.elapsed < const Duration(seconds: 60)) {
      final inbox = await get('search?query=to:$address');
      final mails = inbox['messages']! as List<Object?>;
      // The latest comes first.
      if (mails.length >= number) {
        final found = mails[mails.length - number]! as Map<String, Object?>;
        final mail = await get('message/${found['ID']}');
        final code = RegExp(r'\b\d{6}\b')
            .firstMatch(mail['Text']! as String)
            ?.group(0);
        if (code != null) return code;
      }
      await Future<void>.delayed(const Duration(milliseconds: 200));
    }
    throw StateError('no code has come');
  } finally {
    client.close(force: true);
  }
}

/// The operator of [devServer] suspends the account [userId] for [reason]
/// (`ReportReason` of contracts/http/admin-governance.yaml) and writes
/// [message] to its owner. `USIR_DEV_OPERATOR` has the session of the operator
/// (tests/e2e/wp10/app_suspended.py).
Future<void> suspend(
  String userId, {
  required String reason,
  required String message,
}) => _operate('PUT', _suspensionOf(userId), {
  'v': 1,
  'told': {'reason': reason, 'message': message},
});

/// The operator lifts that again.
Future<void> endSuspension(String userId) =>
    _operate('DELETE', _suspensionOf(userId));

/// The operator closes the community [communityId], which gives the same to
/// its owner.
Future<void> closeCommunity(
  String communityId, {
  required String reason,
  required String message,
}) => _operate('POST', _closureOf(communityId), {
  'v': 1,
  'told': {'reason': reason, 'message': message},
});

/// The operator takes that back.
Future<void> endClosing(String communityId) =>
    _operate('DELETE', _closureOf(communityId));

String _suspensionOf(String userId) =>
    'accounts/${Uri.encodeComponent(userId)}/suspension';

/// The console knows a community by the ID of its space, with which that of the
/// app ends (`CommunityRef` of core/usir-types).
String _closureOf(String communityId) {
  final space = communityId.substring(communityId.indexOf('/') + 1);
  return 'communities/${Uri.encodeComponent(space)}/closure';
}

Future<void> _operate(String method, String path, [Object? body]) async {
  final client = HttpClient();
  try {
    final request = await client.openUrl(method, Uri.parse('$_console/$path'));
    final session = Platform.environment['USIR_DEV_OPERATOR'];
    request.headers
      ..set(HttpHeaders.cookieHeader, 'usir_admin_session=$session')
      ..contentType = ContentType.json;
    if (body != null) request.write(jsonEncode(body));
    final answer = await request.close();
    await answer.drain<void>();
    if (answer.statusCode != HttpStatus.ok) {
      throw StateError('the console answers ${answer.statusCode}');
    }
  } finally {
    client.close(force: true);
  }
}
