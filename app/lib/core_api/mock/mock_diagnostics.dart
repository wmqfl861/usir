// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:clock/clock.dart';

import '../generated/api/diagnostics.dart';
import '../generated/api/error.dart';
import '../generated/api/task.dart';
import 'mock_support.dart';
import 'mock_task.dart';

/// The errors of the measurements that the mocks throw besides those of
/// every module ([MockErrors]): the codes of
/// `core/usir-ffi/src/api/diagnostics.rs`.
abstract final class MockDiagnosticsErrors {
  /// Another measurement is running.
  static const busy = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_DIAGNOSTICS_BUSY',
    message: 'another measurement is running (mock core)',
  );

  /// The app has to start once more first.
  static const restartNeeded = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_DIAGNOSTICS_RESTART_NEEDED',
    message: 'the app has not started again yet (mock core)',
  );

  /// The account in this app was not made for a test.
  static const accountInUse = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_DIAGNOSTICS_ACCOUNT_IN_USE',
    message: 'the account in this app was not made for a test (mock core)',
  );

  /// The other phone does not answer.
  static const nobodyThere = UsirError(
    kind: ErrorKind.unavailable,
    code: 'USIR_DIAGNOSTICS_NOBODY_THERE',
    message: 'the other phone does not answer (mock core)',
  );

  /// The server sends messages at once or not at all.
  static const nothingLater = UsirError(
    kind: ErrorKind.unsupported,
    code: 'USIR_DIAGNOSTICS_NOTHING_LATER',
    message: 'the server sends nothing at a later time (mock core)',
  );
}

/// The mock of [DiagnosticsApi]. A measurement goes on until the test ends
/// it: [running] is the last one.
class MockDiagnosticsApi with MockOpaque implements DiagnosticsApi {
  /// The measurement that was started last, null before the first one.
  MockMeasurementTask? running;

  /// Where the measurement of the archive stands.
  ArchiveMeasurement archive = ArchiveMeasurement.none;

  /// How far the test of the notices is.
  NoticeTest notices = const NoticeTest.none();

  /// The phones that wait to be connected to, by the ID of the test account.
  final Map<String, TestNetwork> waiting = {};

  /// What [measureNotices] gives.
  List<Measurement> arrived = const [];

  /// What the server of the test of the notices refuses with, if it does.
  UsirError? refusal;

  /// The invite codes that server got.
  final List<String?> inviteCodes = [];

  void _failIfRunning() {
    if (running case final task? when !task.ended) {
      throw MockDiagnosticsErrors.busy;
    }
  }

  MockMeasurementTask _start(
    String what, {
    void Function({required bool succeeded})? onEnd,
  }) {
    _failIfRunning();
    return running = MockMeasurementTask(what, onEnd: onEnd);
  }

  @override
  Future<MeasurementTask> measureConnection({
    required String server,
    required int rounds,
    required int gapS,
  }) async {
    final address = Uri.tryParse(server);
    if (address == null || address.scheme != 'https' || address.host.isEmpty) {
      throw MockErrors.invalidInput;
    }
    return _start('$server, $rounds rounds, every $gapS s');
  }

  @override
  Future<ArchiveMeasurement> archiveMeasurement() async => archive;

  @override
  Future<MeasurementTask> fillArchive({required int messages}) async {
    final task = _start(
      '$messages messages',
      onEnd: ({required succeeded}) => archive = succeeded
          ? ArchiveMeasurement.restartNeeded
          : ArchiveMeasurement.none,
    );
    archive = ArchiveMeasurement.none;
    return task;
  }

  @override
  Future<MeasurementTask> measureArchive() async => switch (archive) {
    ArchiveMeasurement.none => throw MockErrors.notFound,
    ArchiveMeasurement.restartNeeded =>
      throw MockDiagnosticsErrors.restartNeeded,
    ArchiveMeasurement.ready => _start(
      'the archive',
      onEnd: ({required succeeded}) => archive = ArchiveMeasurement.none,
    ),
  };

  @override
  Future<void> discardArchive() async {
    _failIfRunning();
    archive = ArchiveMeasurement.none;
  }

  @override
  Future<NoticeTest> noticeTest() async => notices;

  @override
  Future<void> prepareTestAccount({
    required String server,
    String? inviteCode,
  }) async {
    _failIfRunning();
    if (server.contains('/')) throw MockErrors.invalidInput;
    _askServer(inviteCode);
    if (notices is NoticeTest_None) notices = const NoticeTest.prepared();
  }

  /// The ID of the account for the tests, whenever there is one.
  static const accountId = '@k7f2m9q4x8w3n6r5t1y0z2b4c6d8f1g3:chat.example.org';

  void _needsAccount() {
    if (notices is NoticeTest_None) throw MockErrors.noSession;
  }

  @override
  Future<String?> testAccount() async =>
      notices is NoticeTest_None ? null : accountId;

  @override
  Future<MeasurementTask> waitForPhones({required TestNetwork network}) async {
    _needsAccount();
    return _start('waits in ${network.name}');
  }

  @override
  Future<TestNetwork> meetPhone({required String userId}) async {
    _needsAccount();
    _failIfRunning();
    if (!userId.startsWith('@')) throw MockErrors.invalidInput;
    return waiting[userId] ?? (throw MockDiagnosticsErrors.nobodyThere);
  }

  @override
  Future<MeasurementTask> measureDirect({
    required String userId,
    required int rounds,
  }) async {
    _needsAccount();
    return _start('$userId, $rounds rounds');
  }

  @override
  Future<void> startNoticeTest({
    required NoticeTestWay way,
    required int messages,
    required int minutes,
    String? inviteCode,
  }) async {
    _failIfRunning();
    _needsAccount();
    _askServer(inviteCode);
    final over = clock.now().add(Duration(minutes: minutes + 15));
    notices = NoticeTest.started(
      way: way,
      messages: messages,
      untilMs: over.millisecondsSinceEpoch,
    );
  }

  void _askServer(String? inviteCode) {
    if (refusal case final refusal?) throw refusal;
    inviteCodes.add(inviteCode);
  }

  @override
  Future<List<Measurement>> measureNotices() async {
    _failIfRunning();
    if (notices is! NoticeTest_Started) throw MockErrors.notFound;
    if (refusal case final refusal?) throw refusal;
    return arrived;
  }

  @override
  Future<void> endTestAccount() async {
    _failIfRunning();
    notices = const NoticeTest.none();
  }
}

/// The mock of [MeasurementTask]: a measurement that the test drives with
/// [measured], [report] and [finish].
class MockMeasurementTask with MockOpaque implements MeasurementTask {
  MockMeasurementTask(this.what, {this.onEnd}) {
    _task.wait().then<void>(
      (_) => _ended(succeeded: true),
      onError: (Object _) => _ended(succeeded: false),
    );
  }

  /// What was asked for, for the test to look at.
  final String what;

  /// Hears how it ended.
  final void Function({required bool succeeded})? onEnd;

  final _task = MockTaskHandle();
  final _soFar = <Measurement>[];
  final _new = StreamController<Measurement>.broadcast(sync: true);

  /// Whether the app asked it to stop.
  bool get cancelRequested => _task.cancelRequested;

  /// Whether it has ended.
  bool get ended => _task.ended;

  /// Gives a result.
  void measured(Measurement result) {
    if (ended) return;
    _soFar.add(result);
    _new.add(result);
  }

  /// Sends a progress update to the listeners.
  void report(TaskProgress progress) => _task.report(progress);

  /// Ends it: successfully, or with [error].
  void finish([UsirError? error]) => _task.finish(error);

  void _ended({required bool succeeded}) {
    _new.close();
    onEnd?.call(succeeded: succeeded);
  }

  @override
  Stream<Measurement> results() => Stream<Measurement>.multi((listener) {
    _soFar.forEach(listener.add);
    if (_new.isClosed) {
      listener.close();
      return;
    }
    final more = _new.stream.listen(listener.add, onDone: listener.close);
    // Without handing on the future of `cancel`: the stream would only end
    // once that completes, which it does not on the clock of widget tests.
    listener.onCancel = () => unawaited(more.cancel());
  });

  @override
  Stream<TaskProgress> progress() => _task.progress();

  @override
  Future<void> cancel() => _task.cancel();

  @override
  Future<void> wait() => _task.wait();
}
