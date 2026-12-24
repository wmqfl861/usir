// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../core_api/generated/api/app.dart';
import '../core_api/generated/api/error.dart';
import '../core_api/generated/api/push.dart';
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

/// The ways of this phone.
@immutable
class NoticeWays {
  const NoticeWays({this.possible = const [], this.chosen});

  /// Those that it has. None on iOS: there is only Apple's push service, and
  /// nothing to choose.
  final List<NoticeWay> possible;

  /// What the user has chosen; null leaves it to the app, which takes the
  /// first that works. The choice can be missing in [possible]: the user may
  /// have removed the distributor since.
  final NoticeWay? chosen;
}

/// Why no notices come to this phone while the app is closed, or not in time.
enum NoticeProblem {
  /// The user has not allowed the app to show any.
  notAllowed,

  /// The way that the user has chosen, or without a choice every way of
  /// others, is not on this phone or does not answer. On Android the user can
  /// choose [NoticeWay.ownConnection].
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
class PhonePush {
  /// Starts at once.
  PhonePush(this._core) {
    _heard = _events.receiveBroadcastStream().listen(_on);
    _session = _core.sessionState().listen((session) {
      _inUse = _getsMessages(session);
      _update();
    });
    // The user may come back from the settings of the phone.
    _lifecycle = AppLifecycleListener(onResume: _update);
  }

  static const _system = MethodChannel('org.usir.app/push');
  static const _events = EventChannel('org.usir.app/push/events');

  final UsirApp _core;
  final _tapped = StreamController<String>();
  final _problem = _Shown<NoticeProblem?>(null);
  final _ways = _Shown(const NoticeWays());
  late final StreamSubscription<Object?> _heard;
  late final StreamSubscription<SessionState> _session;
  late final AppLifecycleListener _lifecycle;

  bool _inUse = false;

  /// Whether the user has been asked about notices since the app started.
  bool _asked = false;

  /// Whether the push service has been asked for an address, and has not
  /// said that there is none.
  bool _registered = false;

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

  /// Stops listening. The registrations stay.
  void dispose() {
    _heard.cancel();
    _session.cancel();
    _lifecycle.dispose();
    _tapped.close();
    _problem.dispose();
    _ways.dispose();
  }

  static bool _getsMessages(SessionState session) => switch (session) {
    SessionState(
      phase: SessionPhase.signedIn || SessionPhase.takeoverPending,
    ) ||
    SessionState(reason: SessionReason.accountSuspended) => true,
    _ => false,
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
    await _system.invokeMethod<void>(
      'register',
      UsirConstants.pushVapidPublicKey,
    );
  }

  Future<void> _lookUpWays() async {
    final ways = (await _system.invokeMapMethod<String, Object?>('ways'))!;
    final chosen = ways['chosen'] as String?;
    _ways.value = NoticeWays(
      possible: [
        for (final way in ways['possible']! as List<Object?>)
          NoticeWay.values.byName(way! as String),
      ],
      chosen: chosen == null ? null : NoticeWay.values.byName(chosen),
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
        // Tried again when the user comes back to the app.
        _registered = false;
        _problem.value = NoticeProblem.noService;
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
