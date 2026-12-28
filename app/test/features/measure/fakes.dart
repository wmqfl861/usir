// SPDX-License-Identifier: AGPL-3.0-only

// What the tests of the measuring pages share.

import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/diagnostics.dart';
import 'package:usir_app/features/measure/measure_kit.dart';
import 'package:usir_app/features/measure/measurement_log.dart';
import 'package:usir_app/platform/phone.dart';
import 'package:usir_app/platform/push.dart';

import '../../support/page_goldens.dart';

/// A phone that does what it is told, for the tests to look at.
class FakePhone implements Phone {
  /// Whether the screen stays on.
  bool screenOn = false;

  /// What the user got to hand over: the names of the files, and what was in
  /// them.
  final shared = <String, String>{};

  /// Whether the user allows notices.
  bool allowsNotices = true;

  /// What was to be on the icon, one after the other.
  final numbers = <int>[];

  @override
  Future<PhoneModel> model() async => const PhoneModel(
    model: 'Example One',
    system: 'Android 14 (UKQ1.230917.001)',
    kernel: '5.15.123-android13',
    keyInHardware: true,
  );

  @override
  Future<Duration?> sinceStart() async => const Duration(milliseconds: 640);

  @override
  Future<void> keepScreenOn({required bool on}) async => screenOn = on;

  @override
  Future<void> share(String path) async {
    final file = File(path);
    shared[file.uri.pathSegments.last] = file.readAsStringSync();
  }

  @override
  Future<bool> tryNumber(int number) async {
    if (allowsNotices) numbers.add(number);
    return allowsNotices;
  }
}

/// Ways to hear of messages for the tests to change: a phone of Xiaomi with
/// Google's services, where the user has chosen nothing.
class FakePush implements PhonePush {
  @override
  final ValueNotifier<NoticeWays> ways = ValueNotifier(
    const NoticeWays(
      possible: [NoticeWay.google, NoticeWay.ownConnection],
      maker: PhoneMaker.xiaomi,
    ),
  );

  @override
  final ValueNotifier<NoticeProblem?> problem = ValueNotifier(null);

  /// Whether the phone was to ask the user.
  bool askedToWorkAsleep = false;

  /// How many times the page of the phone's maker was opened.
  int makersSettingsOpened = 0;

  @override
  Future<void> choose(NoticeWay? way) async => ways.value = NoticeWays(
    possible: ways.value.possible,
    chosen: way,
    maker: ways.value.maker,
  );

  @override
  Future<void> askToWorkAsleep() async => askedToWorkAsleep = true;

  @override
  Future<void> openSettings() async {}

  @override
  Future<void> openMakersSettings() async => makersSettingsOpened++;

  @override
  Stream<String> get tapped => const Stream.empty();

  @override
  void dispose() {}
}

/// The measuring pages' things, in directories that are gone after the test.
MeasureKit newKit({FakePhone? phone}) {
  final root = Directory.systemTemp.createTempSync('usir-measure-');
  addTearDown(() => root.deleteSync(recursive: true));
  return MeasureKit(
    directory: Directory('${root.path}/measurements'),
    cache: Directory('${root.path}/cache'),
    phone: phone ?? FakePhone(),
  );
}

/// One result, at the time of the pictures.
Measurement measured(
  String step,
  double ms, {
  int round = 1,
  String? family,
  String? error,
}) => Measurement(
  round: round,
  step: step,
  ms: ms,
  endedAtMs: pictureTime.millisecondsSinceEpoch,
  family: family,
  error: error,
);

/// Round [round] of a network where the relay does not always answer.
List<Measurement> connectionRound(int round) => [
  measured('dns', 11.0 + round, round: round),
  for (final (family, more) in [('ipv4', 0), ('ipv6', 9)]) ...[
    measured('tcp', 38.0 + round + more, round: round, family: family),
    measured('tls', 91.0 + 2 * round + more, round: round, family: family),
    measured('versions', 47.0 + round + more, round: round, family: family),
    measured('server_info', 52.0 + round + more, round: round, family: family),
  ],
  round.isEven
      ? measured('stun_udp', 5000, round: round, error: 'timeout')
      : measured('stun_udp', 44.0 + round, round: round),
  measured(
    'stun_tcp',
    45.0 + round,
    round: round,
    error: round % 5 == 0
        ? 'reset'
        : round == 7
        ? 'refused'
        : null,
  ),
  measured('stun_tcp_443', 46.0 + round, round: round),
];

/// Round [round] of connecting to another phone: every fifth one went through
/// a relay, which took too long once, and one failed.
List<Measurement> directRound(int round) {
  Measurement step(String step, double ms, {String? error}) =>
      measured(step, ms, round: round, error: error);
  final answer = step('p2p_answer', 210.0 + round);
  if (round == 7) {
    return [answer, step('p2p', 15000, error: 'USIR_P2P_CONNECT_FAILED')];
  }
  final relayed = round % 5 == 0;
  final handshake = relayed ? 1700.0 + 60 * round : 700.0 + 3 * round;
  final way = relayed ? 'p2p_relayed' : 'p2p_direct';
  return [
    answer,
    step('p2p_candidates', 160.0 + round),
    step('p2p_handshake', handshake),
    step(way, 210.0 + round + handshake),
    step('${way}_rtt', relayed ? 96 : 41),
  ];
}

/// The results of the first half of an archive.
List<Measurement> filledArchive() => [
  measured('archive_fill', 412000),
  measured('archive_fill_slowest', 912.4),
  for (var n = 0; n < 500; n++) measured('archive_receive', 1.2 + n % 7),
];

/// And of the second one. One step takes too long.
List<Measurement> lookedAtArchive() => [
  measured('archive_open', 88),
  measured('archive_list', 143),
  measured('archive_other_previews', 611),
  measured('archive_first_chat', 9.4),
  measured('archive_first_page', 131),
  for (var n = 0; n < 500; n++) measured('archive_chat', 2.1 + n % 5),
  for (var n = 0; n < 2949; n++) measured('archive_page', 1.8 + n % 4),
  for (var n = 0; n < 500; n++) measured('archive_jump', 0.6),
  measured('archive_export', 48210),
  measured('archive_delete_chat', 7930),
];

/// Writes [results] under [label] as if it were the time of the pictures.
ResultFile written(MeasureKit kit, String label, List<Measurement> results) {
  const phone = PhoneModel(model: 'Example One', system: '14', kernel: '5.15');
  kit.log.add(label, results, phone: phone);
  File(kit.log.file(label)!.path).setLastModifiedSync(pictureTime);
  return kit.log.file(label)!;
}
