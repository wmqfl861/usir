// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../core_api/generated/api/app.dart';
import '../core_api/generated/api/error.dart';
import '../core_api/generated/api/push.dart';
import '../core_api/session.dart';
import '../generated/usir_constants.g.dart';

/// A way for an Android phone to hear of new messages while the app is closed.
/// [PushApi.state] says which one is in use, but for [ownConnection].
enum NoticeWay {
  /// Google's push service, on phones with Google Play services.
  google,

  /// A UnifiedPush distributor: another app that the user has installed.
  unifiedPush,

  /// The app stays connected to the account's server. Every phone can do
  /// that, but it takes more of the battery, and the phone shows a
  /// notification all the time. So it is in use only when the user has chosen
  /// it.
  ownConnection,
}

/// A maker of Android phones that soon end an app that is not on the screen,
/// and keep it from starting by itself, until the user allows that in settings
/// of the maker's own.
enum PhoneMaker {
  /// And Honor.
  huawei,

  /// And its brands Redmi and POCO.
  xiaomi,

  /// And OnePlus and realme.
  oppo,

  /// And its brand iQOO.
  vivo,

  samsung,
}

/// The ways of this phone.
@immutable
class NoticeWays {
  const NoticeWays({this.possible = const [], this.chosen, this.maker});

  /// Those that it has. None on iOS: there is only Apple's push service, and
  /// nothing to choose.
  final List<NoticeWay> possible;

  /// What the user has chosen; null leaves it to the app, which takes the
  /// first that works. The choice can be missing in [possible]: the user may
  /// have removed the distributor since.
  final NoticeWay? chosen;

  /// Whose settings decide as well whether notices come while the app is
  /// closed, whichever way they take. No app can ask how they are set; the
  /// user looks at them on the page that [PhonePush.openMakersSettings] opens.
  /// Null on phones that have none that we know of, and on iOS.
  final PhoneMaker? maker;
}

/// Why no notices come to this phone while the app is closed, or not in time.
enum NoticeProblem {
  /// The user has not allowed the app to show any. They change that where
  /// [PhonePush.openSettings] leads.
  notAllowed,

  /// The way that the user has chosen, or without a choice every way of
  /// others, is not on this phone or does not answer although the phone is
  /// online. On Android the user can choose [NoticeWay.ownConnection].
  noService,

  /// The project's gateway does not send to the push service of the user's
  /// distributor.
  serviceNotSupported,

  /// The phone does not let the app work while it sleeps, to save battery:
  /// with [NoticeWay.ownConnection] notices can come late.
  /// [PhonePush.askToWorkAsleep] asks the user to change that.
  heldBack,
}

/// Has the phone's push service tell this phone of new messages, and hands
/// the core library what comes while the app is in front. The native half is
/// PushChannel.kt on Android and PushChannel.swift on iOS.
///
/// It does so only while an account is in use here and the user allows
/// notices: before that no push service hears of this phone.
///
/// It also has the phone put the number of unread messages on the app's icon,
/// and take away the notices about conversations that the user has read.
class PhonePush {
  /// Starts at once.
  PhonePush(this._core) {
    _heard = _events.receiveBroadcastStream().listen(_on);
    _session = _core.sessionState().listen((session) {
      _inUse = session.isLoggedIn;
      _update();
    });
    _connection = _core.connection().listen((connection) {
      final wasOnline = _online;
      _online = _isOnline(connection);
      if (_online && !wasOnline && _refused) _update();
    });
    _badge = _core.push().badge().listen((number) {
      _system.invokeMethod<void>('badge', number);
      _removeRead();
    });
    _lifecycle = AppLifecycleListener(
      onResume: () {
        // The user may come back from the settings of the phone.
        _update();
        _removeRead();
      },
    );
  }

  static const _system = MethodChannel('org.usir.app/push');
  static const _events = EventChannel('org.usir.app/push/events');

  final UsirApp _core;
  final _tapped = StreamController<String>();
  final _problem = _Shown<NoticeProblem?>(null);
  final _ways = _Shown(const NoticeWays());
  late final StreamSubscription<Object?> _heard;
  late final StreamSubscription<SessionState> _session;
  late final StreamSubscription<Connection> _connection;
  late final StreamSubscription<int> _badge;
  late final AppLifecycleListener _lifecycle;

  bool _inUse = false;

  /// Whether the user has been asked about notices since the app started.
  bool _asked = false;

  /// Whether the push service has been asked for an address, and has not
  /// said that there is none.
  bool _registered = false;

  /// Whether it has said so the last time.
  bool _refused = false;

  /// Whether the phone is online, as far as the app can tell: it reaches the
  /// account's server. Without a network no push service gives out an address.
  bool _online = false;

  /// Whether it was when the push service was asked the last time.
  bool _askedOnline = false;

  Future<void> _updating = Future.value();

  /// The rooms of the notices that the user taps, each once:
  /// [PushApi.placeOf] says where it leads. What comes before somebody
  /// listens waits.
  Stream<String> get tapped => _tapped.stream;

  /// What the settings say about notices besides [PushApi.state].
  ValueListenable<NoticeProblem?> get problem => _problem;

  /// The ways to choose from. Looked up again when the user comes back to the
  /// app: they may have installed a distributor.
  ValueListenable<NoticeWays> get ways => _ways;

  /// The user wants [way], and no other from now on; null leaves it to the
  /// app again. The app remembers it.
  Future<void> choose(NoticeWay? way) async {
    await _system.invokeMethod<void>('choose', way?.name);
    // That was about the way from before.
    _problem.value = null;
    await _tell((push) => push.unregister());
    _registered = false;
    _update();
  }

  /// The phone asks the user whether the app may work while the phone sleeps;
  /// see [NoticeProblem.heldBack]. [problem] tells what comes of it.
  Future<void> askToWorkAsleep() =>
      _system.invokeMethod<void>('askToWorkAsleep');

  /// Opens the page of the phone's settings where the user allows the app to
  /// show notices; see [NoticeProblem.notAllowed].
  Future<void> openSettings() => _system.invokeMethod<void>('openSettings');

  /// Opens the page of [NoticeWays.maker] where the user allows apps to start
  /// by themselves and to go on in the background. On phones that let no app
  /// open that page, or have it elsewhere, it is what their settings say about
  /// this app: the way to the maker's page often begins there.
  Future<void> openMakersSettings() =>
      _system.invokeMethod<void>('openMakersSettings');

  /// For the measuring app, whose user looks at what the home screen makes of
  /// it: shows a notice that stands for [number] messages, and puts that number
  /// on the icon, as for real ones. With 0 both are gone. Returns whether the
  /// user allows notices. Android only.
  Future<bool> tryNumber(int number) async {
    if (await _system.invokeMethod<bool>('allow') != true) return false;
    await _system.invokeMethod<void>('tryNumber', number);
    return true;
  }

  /// Stops listening. The registrations stay.
  void dispose() {
    _heard.cancel();
    _session.cancel();
    _connection.cancel();
    _badge.cancel();
    _lifecycle.dispose();
    _tapped.close();
    _problem.dispose();
    _ways.dispose();
  }

  /// Takes away the notices about conversations without unread messages. Those
  /// that come in the meantime stay.
  Future<void> _removeRead() async {
    final shown = (await _system.invokeMapMethod<String, String>('shown'))!;
    if (shown.isEmpty) return;
    final rooms = shown.values.toSet().toList();
    final unread = await _core.push().unreadAmong(roomIds: rooms);
    await _system.invokeMethod<void>('remove', [
      for (final MapEntry(key: notice, value: room) in shown.entries)
        if (!unread.contains(room)) notice,
    ]);
  }

  static bool _isOnline(Connection connection) => switch (connection) {
    // Nobody asks the server then, so there is no knowing.
    Connection.idle || Connection.connected => true,
    Connection.connecting ||
    Connection.noNetwork ||
    Connection.serverUnreachable => false,
  };

  /// One after the other: the user can take a while to answer. A bug in one
  /// is reported like any uncaught error, and the next one runs all the same.
  void _update() => _updating = _updating
      .then((_) => _registerOrNot())
      .catchError(
        (Object error, StackTrace stack) => FlutterError.reportError(
          FlutterErrorDetails(
            exception: error,
            stack: stack,
            library: 'usir_app',
            context: ErrorDescription('while registering for pushes'),
          ),
        ),
      );

  Future<void> _registerOrNot() async {
    await _lookUpWays();
    if (!_inUse) {
      _problem.value = null;
      return _withdraw();
    }
    final allowed = await _system.invokeMethod<bool>(
      _asked ? 'allowed' : 'allow',
    );
    _asked = true;
    if (allowed != true) {
      _problem.value = NoticeProblem.notAllowed;
      return _withdraw();
    }
    if (_ways.value.chosen == NoticeWay.ownConnection) {
      final worksAsleep = await _system.invokeMethod<bool>('worksAsleep');
      _problem.value = worksAsleep! ? null : NoticeProblem.heldBack;
    }
    if (_registered) return;
    _registered = true;
    _refused = false;
    _askedOnline = _online;
    await _system.invokeMethod<void>(
      'register',
      UsirConstants.pushVapidPublicKey,
    );
  }

  Future<void> _lookUpWays() async {
    final ways = (await _system.invokeMapMethod<String, Object?>('ways'))!;
    final chosen = ways['chosen'] as String?;
    final maker = ways['maker'] as String?;
    _ways.value = NoticeWays(
      possible: [
        for (final way in ways['possible']! as List<Object?>)
          NoticeWay.values.byName(way! as String),
      ],
      chosen: chosen == null ? null : NoticeWay.values.byName(chosen),
      maker: maker == null ? null : PhoneMaker.values.byName(maker),
    );
  }

  /// Does nothing when no push service knows this phone.
  Future<void> _withdraw() async {
    _registered = false;
    await _system.invokeMethod<void>('unregister');
    await _tell((push) => push.unregister());
  }

  Future<void> _on(Object? event) async {
    switch (event) {
      case {'what': 'address', 'address': final String address}:
        _problem.value = null;
        await _tell(
          (push) =>
              push.register(target: PushTarget.webPush(endpoint: address)),
        );
      case {
        'what': 'token',
        'token': final Uint8List token,
        'sandbox': final bool sandbox,
      }:
        _problem.value = null;
        await _tell(
          (push) => push.register(
            target: PushTarget.apple(token: token, sandbox: sandbox),
          ),
        );
      case {'what': 'none'}:
        // Tried again when the user comes back to the app, and when the phone
        // is online again.
        _registered = false;
        _refused = true;
        if (_askedOnline) {
          _problem.value = NoticeProblem.noService;
        } else if (_online) {
          _update();
        }
      case {'what': 'withdrawn'}:
        _registered = false;
        await _tell((push) => push.unregister());
        _update();
      case {
        'what': 'signal',
        'room': final String room,
        'event': final String id,
      }:
        await _system.invokeMethod<void>('answer', {
          'room': room,
          'event': id,
          'show': await _wantsNotice(room, id),
        });
      case {'what': 'tapped', 'room': final String room}:
        _tapped.add(room);
    }
  }

  Future<void> _tell(Future<void> Function(PushApi push) what) async {
    try {
      await what(_core.push());
    } on UsirError catch (error) {
      if (error.code != 'USIR_PUSH_SERVICE_NOT_SUPPORTED') return;
      _problem.value = NoticeProblem.serviceNotSupported;
      // Tried again when the user comes back to the app, or at once by way of
      // another distributor.
      _registered = false;
      if (await _system.invokeMethod<bool>('refuse') ?? false) _update();
    }
  }

  /// When the core library cannot say it, the message is not in the app
  /// either, and the user hears of it.
  Future<bool> _wantsNotice(String room, String event) async {
    try {
      return await _core.push().received(roomId: room, eventId: event);
    } on UsirError {
      return true;
    }
  }
}

/// What the pages see. An answer of the phone that comes after the end
/// changes nothing any more.
class _Shown<T> extends ValueNotifier<T> {
  _Shown(super.value);

  bool _disposed = false;

  @override
  set value(T value) {
    if (!_disposed) super.value = value;
  }

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }
}
