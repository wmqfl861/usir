// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/push.dart';
import 'package:usir_app/core_api/mock/mock_push.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/generated/usir_constants.g.dart';
import 'package:usir_app/platform/push.dart';

void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = binding.defaultBinaryMessenger;
  const system = MethodChannel('org.usir.app/push');
  const events = EventChannel('org.usir.app/push/events');
  const key = UsirConstants.pushVapidPublicKey;
  const address = 'https://fcm.googleapis.com/fcm/send/abc:def';
  const signedOut = SessionState(phase: SessionPhase.signedOut);
  const signedIn = SessionState(
    phase: SessionPhase.signedIn,
    userId: '@a:usir.test',
  );

  /// What the native side was asked, with what; without the question for the
  /// ways, which comes before all others, and without [badges] and [notices].
  final asked = <(String, Object?)>[];

  /// The numbers that it was to put on the icon.
  final badges = <Object?>[];

  /// The rooms of the notices that it shows, each by what it calls the notice.
  final notices = <String, String>{};
  late bool allowed;
  late bool worksAsleep;
  late List<String> possible;
  String? chosen;
  String? maker;
  late bool anotherDistributor;
  late MockStreamHandlerEventSink sink;

  setUp(() {
    asked.clear();
    badges.clear();
    notices.clear();
    allowed = true;
    worksAsleep = false;
    possible = ['google'];
    chosen = null;
    maker = null;
    anotherDistributor = false;
    messenger.setMockMethodCallHandler(system, (call) async {
      if (call.method == 'ways') {
        return {'possible': possible, 'chosen': chosen, 'maker': maker};
      }
      if (call.method == 'badge') {
        badges.add(call.arguments);
        return null;
      }
      if (call.method == 'shown') return Map.of(notices);
      if (call.method == 'remove') {
        (call.arguments as List<Object?>).forEach(notices.remove);
        return null;
      }
      asked.add((
        call.method,
        switch (call.arguments) {
          {
            'room': final String room,
            'event': final String event,
            'show': final bool show,
          } =>
            (room, event, show: show),
          final other => other,
        },
      ));
      if (call.method == 'choose') chosen = call.arguments as String?;
      return switch (call.method) {
        'allow' || 'allowed' => allowed,
        'refuse' => anotherDistributor,
        'worksAsleep' => worksAsleep,
        _ => null,
      };
    });
    messenger.setMockStreamHandler(
      events,
      MockStreamHandler.inline(
        onListen: (_, events) {
          sink = events;
        },
      ),
    );
    addTearDown(() {
      messenger.setMockMethodCallHandler(system, null);
      messenger.setMockStreamHandler(events, null);
    });
  });

  Future<void> settle() => pumpEventQueue();

  Future<PhonePush> start(MockUsirApp core) async {
    final push = PhonePush(core);
    addTearDown(push.dispose);
    await settle();
    return push;
  }

  Future<void> say(String what, [Map<String, Object> more = const {}]) async {
    sink.success({'what': what, ...more});
    await settle();
  }

  Future<void> comeBack() async {
    for (final state in [
      AppLifecycleState.inactive,
      AppLifecycleState.hidden,
      AppLifecycleState.inactive,
      AppLifecycleState.resumed,
    ]) {
      binding.handleAppLifecycleStateChanged(state);
    }
    await settle();
  }

  test('no push service hears of a phone without an account', () async {
    final core = MockUsirApp(session: signedOut);
    await start(core);
    expect(asked, [('unregister', null)]);
    expect(core.pushApi.target, isNull);
  });

  test('an answer of the phone after the end changes nothing', () async {
    final push = PhonePush(MockUsirApp(session: signedIn));
    await settle();
    possible = ['google', 'unifiedPush'];
    final asking = comeBack();
    push.dispose();
    await asking;
    expect(push.ways.value.possible, [NoticeWay.google]);
  });

  test('an account in use is registered', () async {
    final core = MockUsirApp(session: signedIn);
    final push = await start(core);
    expect(asked, [('allow', null), ('register', key)]);

    await say('address', {'address': address});
    expect(core.pushApi.target, const PushTarget.webPush(endpoint: address));
    expect(core.pushApi.now.value.way, const PushWay.google());
    expect(push.problem.value, isNull);

    // Coming back to the app changes nothing.
    asked.clear();
    await comeBack();
    expect(asked, [('allowed', null)]);

    asked.clear();
    core.session.value = signedOut;
    await settle();
    expect(asked, [('unregister', null)]);
    expect(core.pushApi.target, isNull);
  });

  test('an iPhone is registered with its token', () async {
    possible = [];
    final core = MockUsirApp(session: signedIn);
    final push = await start(core);
    expect(push.ways.value.possible, isEmpty);

    final token = Uint8List.fromList(List.filled(32, 7));
    await say('token', {'token': token, 'sandbox': true});
    expect(core.pushApi.target, PushTarget.apple(token: token, sandbox: true));
    expect(core.pushApi.now.value.way, const PushWay.apple());
    expect(push.problem.value, isNull);
  });

  test('the user is asked once, and can allow notices later', () async {
    allowed = false;
    final core = MockUsirApp(session: signedIn);
    final push = await start(core);
    expect(asked, [('allow', null), ('unregister', null)]);
    expect(push.problem.value, NoticeProblem.notAllowed);

    asked.clear();
    await comeBack();
    expect(asked, [('allowed', null), ('unregister', null)]);

    asked.clear();
    allowed = true;
    await comeBack();
    expect(asked, [('allowed', null), ('register', key)]);
    await say('address', {'address': address});
    expect(push.problem.value, isNull);
  });

  test(
    'without a push service it tries again when the user comes back',
    () async {
      final push = await start(MockUsirApp(session: signedIn));
      await say('none');
      expect(push.problem.value, NoticeProblem.noService);
      asked.clear();
      await comeBack();
      expect(asked, [('allowed', null), ('register', key)]);
    },
  );

  test('a push service that the gateway does not send to', () async {
    const elsewhere = {'address': 'https://push.example.org/up'};
    final core = MockUsirApp(session: signedIn);
    final push = await start(core);
    asked.clear();
    await say('address', elsewhere);
    expect(push.problem.value, NoticeProblem.serviceNotSupported);
    expect(core.pushApi.target, isNull);
    expect(asked, [('refuse', null)]);

    // The user has installed another distributor in the meantime.
    asked.clear();
    await comeBack();
    expect(asked, [('allowed', null), ('register', key)]);
    asked.clear();
    anotherDistributor = true;
    await say('address', elsewhere);
    expect(asked, [('refuse', null), ('allowed', null), ('register', key)]);
    await say('address', {'address': address});
    expect(push.problem.value, isNull);
    expect(core.pushApi.target, const PushTarget.webPush(endpoint: address));
  });

  test('a bug in one round does not end the next ones', () async {
    final reported = <Object>[];
    final report = FlutterError.onError;
    FlutterError.onError = (details) => reported.add(details.exception);
    addTearDown(() => FlutterError.onError = report);
    possible = ['a way that nobody knows'];
    await start(MockUsirApp(session: signedIn));
    expect(reported, [isArgumentError]);
    possible = ['google'];
    await comeBack();
    expect(asked, [('allow', null), ('register', key)]);
  });

  test('a withdrawn address is replaced', () async {
    final core = MockUsirApp(session: signedIn);
    await start(core);
    await say('address', {'address': address});
    asked.clear();
    await say('withdrawn');
    expect(core.pushApi.target, isNull);
    expect(asked, [('allowed', null), ('register', key)]);
  });

  test('the user chooses another way', () async {
    final core = MockUsirApp(session: signedIn);
    final push = await start(core);
    await say('none');
    expect(push.problem.value, NoticeProblem.noService);
    await push.choose(null);
    expect(push.problem.value, isNull);
    await settle();
    await say('address', {'address': address});
    expect(push.ways.value.possible, [NoticeWay.google]);
    expect(push.ways.value.chosen, isNull);

    // They have installed a distributor in the meantime.
    possible = ['google', 'unifiedPush'];
    await comeBack();
    expect(push.ways.value.possible, [NoticeWay.google, NoticeWay.unifiedPush]);

    asked.clear();
    await push.choose(NoticeWay.unifiedPush);
    await settle();
    expect(asked, [
      ('choose', 'unifiedPush'),
      ('allowed', null),
      ('register', key),
    ]);
    expect(push.ways.value.chosen, NoticeWay.unifiedPush);
    // Google's address ends, whether the distributor answers or not.
    expect(core.pushApi.target, isNull);

    await push.choose(null);
    await settle();
    expect(push.ways.value.chosen, isNull);
  });

  test('the app stays connected itself if the user wants it to', () async {
    possible = ['ownConnection'];
    final core = MockUsirApp(session: signedIn);
    final push = await start(core);
    await say('none');
    expect(push.problem.value, NoticeProblem.noService);

    asked.clear();
    await push.choose(NoticeWay.ownConnection);
    await settle();
    expect(asked, [
      ('choose', 'ownConnection'),
      ('allowed', null),
      ('worksAsleep', null),
      ('register', key),
    ]);
    expect(push.problem.value, NoticeProblem.heldBack);

    asked.clear();
    await push.askToWorkAsleep();
    worksAsleep = true;
    await comeBack();
    expect(asked, [
      ('askToWorkAsleep', null),
      ('allowed', null),
      ('worksAsleep', null),
    ]);
    expect(push.problem.value, isNull);
    expect(core.pushApi.target, isNull);
  });

  test('a phone that is not online yet has no problem', () async {
    final core = MockUsirApp(session: signedIn);
    core.connectionNow.value = Connection.noNetwork;
    final push = await start(core);
    expect(asked, [('allow', null), ('register', key)]);
    await say('none');
    expect(push.problem.value, isNull);

    asked.clear();
    core.connectionNow.value = Connection.connecting;
    await settle();
    expect(asked, isEmpty);
    core.connectionNow.value = Connection.connected;
    await settle();
    expect(asked, [('allowed', null), ('register', key)]);
    await say('none');
    expect(push.problem.value, NoticeProblem.noService);

    // Each time it is online again.
    core.connectionNow.value = Connection.noNetwork;
    core.connectionNow.value = Connection.connected;
    await settle();
    await say('address', {'address': address});
    expect(push.problem.value, isNull);
    asked.clear();
    core.connectionNow.value = Connection.noNetwork;
    core.connectionNow.value = Connection.connected;
    await settle();
    expect(asked, isEmpty);
  });

  test('what began without a network is tried again with one', () async {
    final core = MockUsirApp(session: signedIn);
    core.connectionNow.value = Connection.connecting;
    final push = await start(core);
    asked.clear();
    core.connectionNow.value = Connection.connected;
    await settle();
    expect(asked, isEmpty);
    await say('none');
    expect(push.problem.value, isNull);
    expect(asked, [('allowed', null), ('register', key)]);
    await say('none');
    expect(push.problem.value, NoticeProblem.noService);
  });

  test('the phone opens its settings, and those of its maker', () async {
    final push = await start(MockUsirApp(session: signedIn));
    expect(push.ways.value.maker, isNull);
    maker = 'oppo';
    await comeBack();
    expect(push.ways.value.maker, PhoneMaker.oppo);
    asked.clear();
    await push.openSettings();
    await push.openMakersSettings();
    expect(asked, [('openSettings', null), ('openMakersSettings', null)]);
  });

  test('the core library says whether a signal needs a notice', () async {
    final core = MockUsirApp(session: signedIn);
    await start(core);
    asked.clear();
    core.pushApi.onScreen.add('!seen:usir.test');
    await say('signal', {'room': '!seen:usir.test', 'event': r'$1'});
    await say('signal', {'room': '!other:usir.test', 'event': r'$2'});
    expect(core.pushApi.signals, [
      ('!seen:usir.test', r'$1'),
      ('!other:usir.test', r'$2'),
    ]);
    expect(asked, [
      ('answer', ('!seen:usir.test', r'$1', show: false)),
      ('answer', ('!other:usir.test', r'$2', show: true)),
    ]);
  });

  test('a message that the core library cannot get has a notice', () async {
    await start(MockUsirApp(session: signedIn, push: _NoMessages()));
    asked.clear();
    await say('signal', {'room': '!a:usir.test', 'event': r'$1'});
    expect(asked, [('answer', ('!a:usir.test', r'$1', show: true))]);
  });

  test('the number of unread messages is on the icon', () async {
    final core = MockUsirApp(session: signedOut);
    await start(core);
    expect(badges, [0]);
    core.pushApi.unread.value = 3;
    await settle();
    expect(badges, [0, 3]);
  });

  test('a notice stays until its conversation is read', () async {
    notices.addAll({
      'a': '!a:usir.test',
      'a mention': '!a:usir.test',
      'b': '!b:usir.test',
      'nudge': '!nudge:usir.test',
    });
    final core = MockUsirApp(session: signedIn);
    core.pushApi.unreadRooms.addAll(['!a:usir.test', '!b:usir.test']);
    await start(core);
    expect(notices.keys, ['a', 'a mention', 'b']);

    core.pushApi.unreadRooms.remove('!a:usir.test');
    core.pushApi.unread.value = 1;
    await settle();
    expect(notices.keys, ['b']);

    // That came while the app was not in front, and changes no number.
    notices['nudge'] = '!nudge:usir.test';
    await comeBack();
    expect(notices.keys, ['b']);
  });

  test('a notice that comes while the app looks what is read stays', () async {
    notices['1'] = '!a:usir.test';
    final push = _NewsMeanwhile(() => notices['2'] = '!a:usir.test');
    await start(MockUsirApp(session: signedIn, push: push));
    expect(notices.keys, ['2']);
  });

  test('a tap waits until somebody listens', () async {
    final push = await start(MockUsirApp(session: signedIn));
    await say('tapped', {'room': '!a:usir.test'});
    expect(await push.tapped.first, '!a:usir.test');
  });
}

/// Something comes while it answers.
class _NewsMeanwhile extends MockPushApi {
  _NewsMeanwhile(this.comes);

  final void Function() comes;

  @override
  Future<List<String>> unreadAmong({required List<String> roomIds}) {
    comes();
    return super.unreadAmong(roomIds: roomIds);
  }
}

class _NoMessages extends MockPushApi {
  @override
  Future<bool> received({
    required String roomId,
    required String eventId,
  }) async => throw const UsirError(
    kind: ErrorKind.network,
    code: 'USIR_CLIENT_NETWORK',
    message: '',
  );
}
