// SPDX-License-Identifier: AGPL-3.0-only

// The development environment (tools/dev/env.sh up), for the tests that run
// against a real server.

import 'dart:convert';
import 'dart:io';

import 'package:usir_app/generated/usir_constants.g.dart';

/// The first of its two servers.
const devServer = 'hs1.usir.test';

/// Where that one answers on this machine, and there its operator.
const _home = 'http://127.0.0.1:8008';
const _console = '$_home/_usir/admin/v1';

/// Where the operator of the second one answers: the directory takes that
/// server for the official one, and has its own answers here.
const _officialConsole = 'http://127.0.0.1:8009/_usir/admin/v1';
const _directory = 'http://127.0.0.1:8092/admin/v1';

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

/// The operator says that [email] is how to reach them, or, with null, no
/// longer says it.
Future<void> leaveContact(String? email) =>
    _operate('PUT', 'contact', {'v': 1, 'email': ?email});

/// The operator lifts that again.
Future<void> endSuspension(String userId) =>
    _operate('DELETE', _suspensionOf(userId));

/// The operator decides about the report [reportId]: [outcome] (`ReportOutcome`
/// of contracts/http/admin-governance.yaml).
Future<void> decide(String reportId, {required String outcome}) => _operate(
  'PUT',
  'reports/${Uri.encodeComponent(reportId)}/resolution',
  {'v': 1, 'outcome': outcome},
);

/// The link of a community [name] that somebody new makes on [devServer], which
/// anybody can join and where nothing is encrypted
/// (contracts/formats/links.md).
Future<String> linkOfOthersCommunity(String name) async {
  final (:link, :write) = await othersCommunity(name);
  return link;
}

/// Such a community, in whose channel whoever made it can write. What they
/// write `after` a while the server keeps until then.
Future<
  ({String link, Future<void> Function(String text, {Duration after}) write})
>
othersCommunity(String name) async {
  final ask = await _somebodyNew();
  final made = await ask('POST', '/_usir/client/v1/communities', {
    'v': 1,
    'name': name,
    'join_mode': 'open',
  });
  final space = made['space_id']! as String;
  final inside = await ask(
    'GET',
    '/_matrix/client/v1/rooms/${Uri.encodeComponent(space)}/hierarchy',
  );
  final channel = [
    for (final room in inside['rooms']! as List<Object?>)
      (room! as Map<String, Object?>)['room_id']! as String,
  ].firstWhere((room) => room != space);

  var written = 0;
  Future<void> write(String text, {Duration after = Duration.zero}) => ask(
    'PUT',
    '/_matrix/client/v3/rooms/${Uri.encodeComponent(channel)}'
        '/send/m.room.message/${written++}'
        '${after == Duration.zero ? '' : '?org.matrix.msc4140.delay=${after.inMilliseconds}'}',
    {'msgtype': 'm.text', 'body': text},
  );
  return (
    link: 'https://${UsirConstants.websiteDomain}/c#$devServer/$space',
    write: write,
  );
}

/// Somebody new comes into the community [communityId], which anybody can join
/// and where nothing is encrypted, and reports the message there that says
/// [text]. The operator deletes it, which gives the same to whoever wrote it.
Future<void> deleteMessage(
  String communityId,
  String text, {
  required String reason,
  required String message,
}) async {
  final space = _spaceOf(communityId);
  final ask = await _somebodyNew();
  String of(String room) => Uri.encodeComponent(room);

  await ask('POST', '/_matrix/client/v3/join/${of(space)}', const {});
  final inside = await ask(
    'GET',
    '/_matrix/client/v1/rooms/${of(space)}/hierarchy',
  );
  final rooms = [
    for (final room in inside['rooms']! as List<Object?>)
      (room! as Map<String, Object?>)['room_id']! as String,
  ]..remove(space);
  for (final room in rooms) {
    await ask('POST', '/_matrix/client/v3/join/${of(room)}', const {});
  }

  // It may still be on its way.
  final waiting = Stopwatch()..start();
  while (waiting.elapsed < const Duration(seconds: 60)) {
    for (final room in rooms) {
      final path = '/_matrix/client/v3/rooms/${of(room)}/messages?dir=b';
      final page = await ask('GET', path);
      for (final event in page['chunk']! as List<Object?>) {
        final {'event_id': id, 'content': content} =
            event! as Map<String, Object?>;
        if ((content! as Map<String, Object?>)['body'] != text) continue;
        final report = await ask('POST', '/_usir/client/v1/reports', {
          'v': 1,
          'target': {
            'kind': 'community',
            'community': {'server_name': devServer, 'space_id': space},
          },
          'reason': reason,
          'evidence': [
            {
              'type': 'room',
              'room_id': room,
              'event_ids': [id],
            },
          ],
        });
        return _operate('POST', 'reports/${report['report_id']}/deletions', {
          'v': 1,
          'event_ids': [id],
          'told': {'reason': reason, 'message': message},
        });
      }
    }
    await Future<void>.delayed(const Duration(milliseconds: 200));
  }
  throw StateError('no such message has come');
}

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

/// The operator of the directory removes the community [communityId] from it,
/// which gives the same to its owner. `USIR_DEV_DIRECTORY_OPERATOR` has the
/// session of theirs on the official server.
Future<void> removeFromDirectory(
  String communityId, {
  required String reason,
  required String message,
}) async {
  final session = Platform.environment['USIR_DEV_DIRECTORY_OPERATOR'];
  final issued = await _ask(
    'POST',
    '$_officialConsole/directory_assertion',
    {'v': 1},
    {HttpHeaders.cookieHeader: 'usir_admin_session=$session'},
  );
  final space = Uri.encodeComponent(_spaceOf(communityId));
  await _ask(
    'PATCH',
    '$_directory/listings/$devServer/$space',
    {
      'v': 1,
      'listed': false,
      'told': {'reason': reason, 'message': message},
    },
    {HttpHeaders.authorizationHeader: 'Bearer ${issued['assertion']}'},
  );
}

String _suspensionOf(String userId) =>
    'accounts/${Uri.encodeComponent(userId)}/suspension';

/// The ID of a community's space, with which that of the app ends
/// (`CommunityRef` of core/usir-types).
String _spaceOf(String communityId) =>
    communityId.substring(communityId.indexOf('/') + 1);

/// The console knows a community by its space.
String _closureOf(String communityId) =>
    'communities/${Uri.encodeComponent(_spaceOf(communityId))}/closure';

Future<void> _operate(String method, String path, [Object? body]) {
  final session = Platform.environment['USIR_DEV_OPERATOR'];
  return _ask(method, '$_console/$path', body, {
    HttpHeaders.cookieHeader: 'usir_admin_session=$session',
  });
}

/// Somebody new on [devServer]: what the server answers them at a path, if it
/// does what they ask.
Future<
  Future<Map<String, Object?>> Function(
    String method,
    String path, [
    Object? body,
  ])
>
_somebodyNew() async {
  final login = await _ask('POST', '$_home/_usir/client/v1/auth/dev/login', {
    'v': 1,
    'localpart': 'somebody${DateTime.now().millisecondsSinceEpoch}',
  });
  final session = await _ask('POST', '$_home/_matrix/client/v3/login', {
    'type': 'm.login.token',
    'token': login['login_token'],
  });
  final headers = {
    HttpHeaders.authorizationHeader: 'Bearer ${session['access_token']}',
  };
  return (method, path, [body]) => _ask(method, '$_home$path', body, headers);
}

/// What the server answers at [url], if it does what it is asked to.
Future<Map<String, Object?>> _ask(
  String method,
  String url, [
  Object? body,
  Map<String, String> headers = const {},
]) async {
  final client = HttpClient();
  try {
    final request = await client.openUrl(method, Uri.parse(url));
    headers.forEach(request.headers.set);
    request.headers.contentType = ContentType.json;
    if (body != null) request.write(jsonEncode(body));
    final answer = await request.close();
    final said = await answer.transform(utf8.decoder).join();
    if (answer.statusCode != HttpStatus.ok) {
      throw StateError('$method $url: the server says ${answer.statusCode}');
    }
    return jsonDecode(said) as Map<String, Object?>;
  } finally {
    client.close(force: true);
  }
}
