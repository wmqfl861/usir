// SPDX-License-Identifier: AGPL-3.0-only

import '../../generated/usir_constants.g.dart';
import '../generated/api/error.dart';
import '../generated/api/push.dart';
import 'mock_support.dart';

/// The errors of push that [MockPushApi] throws besides those of every module
/// ([MockErrors]).
abstract final class MockPushErrors {
  /// The project's push gateway does not send to this push service.
  static const serviceNotSupported = UsirError(
    kind: ErrorKind.unsupported,
    code: 'USIR_PUSH_SERVICE_NOT_SUPPORTED',
    message: 'the gateway does not send to this push service (mock core)',
  );
}

/// The mock of [PushApi], on fake data in memory.
///
/// The account's server hears of a target at once, or, with [reachable] off,
/// when that is turned on again. Tests and the demo put in what the core
/// library knows: [onScreen], [places], [unread] and [unreadRooms].
class MockPushApi with MockOpaque implements PushApi {
  /// What [state] streams.
  final MockValue<PushState> now = MockValue(
    const PushState(registered: false),
  );

  /// What [badge] streams.
  final MockValue<int> unread = MockValue(0);

  /// The rooms whose conversation the user is looking at.
  final Set<String> onScreen = {};

  /// The rooms whose conversation has messages that the user has not read, for
  /// [unreadAmong].
  final Set<String> unreadRooms = {};

  /// Where a tap on a notice leads, by room.
  final Map<String, NoticePlace> places = {};

  /// The signals that [received] got, by room and event.
  final List<(String, String)> signals = [];

  /// The target that is in use, if any.
  PushTarget? target;

  bool _reachable = true;

  /// Whether the account's server can be reached.
  bool get reachable => _reachable;

  set reachable(bool value) {
    _reachable = value;
    final way = now.value.way;
    if (value && way != null) now.value = PushState(way: way, registered: true);
  }

  @override
  Future<void> register({required PushTarget target}) async {
    final way = _wayOf(target);
    final registered = _reachable || (target == this.target && _registered);
    this.target = target;
    now.value = PushState(way: way, registered: registered);
  }

  bool get _registered => now.value.registered;

  static PushWay _wayOf(PushTarget target) {
    switch (target) {
      case PushTarget_Apple(:final token):
        if (token.isEmpty) throw MockErrors.invalidInput;
        return const PushWay.apple();
      case PushTarget_WebPush(:final endpoint):
        final address = Uri.tryParse(endpoint);
        if (address == null || !address.isScheme('https')) {
          throw MockErrors.invalidInput;
        }
        if (!UsirConstants.pushServices.contains(address.authority)) {
          throw MockPushErrors.serviceNotSupported;
        }
        return address.host == 'fcm.googleapis.com'
            ? const PushWay.google()
            : PushWay.unifiedPush(service: address.host);
    }
  }

  @override
  Future<void> unregister() async {
    target = null;
    now.value = const PushState(registered: false);
  }

  @override
  Stream<PushState> state() => now.stream();

  @override
  Future<bool> received({
    required String roomId,
    required String eventId,
  }) async {
    signals.add((roomId, eventId));
    return !onScreen.contains(roomId);
  }

  @override
  Future<NoticePlace?> placeOf({required String roomId}) async =>
      places[roomId];

  @override
  Stream<int> badge() => unread.stream();

  @override
  Future<List<String>> unreadAmong({required List<String> roomIds}) async =>
      roomIds.where(unreadRooms.contains).toList();
}
