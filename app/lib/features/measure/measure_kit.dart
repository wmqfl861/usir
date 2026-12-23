// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:convert';
import 'dart:io';

import '../../platform/phone.dart';
import 'measurement_log.dart';

/// What the measuring pages work with besides the core library.
class MeasureKit {
  MeasureKit({
    required this.directory,
    required this.cache,
    this.phone = const Phone(),
  }) : log = MeasurementLog(Directory('${directory.path}/results'));

  /// Where they keep things.
  final Directory directory;

  /// The app's cache directory.
  final Directory cache;

  /// The phone.
  final Phone phone;

  /// The results.
  final MeasurementLog log;

  /// How long the app took to start, until its first page was there.
  Duration? startedIn;

  File get _settings => File('${directory.path}/settings.json');

  /// What the tester typed the last time, so that they need not type it
  /// again.
  MeasureSettings get settings {
    if (!_settings.existsSync()) return const MeasureSettings();
    try {
      return MeasureSettings._(
        jsonDecode(_settings.readAsStringSync()) as Map<String, dynamic>,
      );
    } on FormatException {
      // The app was stopped while it wrote.
      return const MeasureSettings();
    }
  }

  set settings(MeasureSettings settings) {
    directory.createSync(recursive: true);
    _settings.writeAsStringSync(jsonEncode(settings._json), flush: true);
  }

  /// Lets the user hand [file] to another app: a copy, in the one directory
  /// that others can read from.
  Future<void> share(ResultFile file) async {
    final shared = Directory('${cache.path}/${Phone.sharedDirectory}');
    if (shared.existsSync()) shared.deleteSync(recursive: true);
    shared.createSync(recursive: true);
    final name = Uri.file(file.path).pathSegments.last;
    final copy = File(file.path).copySync('${shared.path}/$name');
    await phone.share(copy.path);
  }
}

/// What the pages remember between two starts of the app.
class MeasureSettings {
  const MeasureSettings({this.server, this.network, this.archive});

  MeasureSettings._(Map<String, dynamic> json)
    : server = json['server'] as String?,
      network = json['network'] as String?,
      archive = json['archive'] as String?;

  /// The address of the server.
  final String? server;

  /// The tester's words for their network.
  final String? network;

  /// The label for the archive that was filled and waits for the second half.
  final String? archive;

  Map<String, Object?> get _json => {
    'server': server,
    'network': network,
    'archive': archive,
  };

  /// These, with what is given instead.
  MeasureSettings copyWith({String? server, String? network}) =>
      MeasureSettings(
        server: server ?? this.server,
        network: network ?? this.network,
        archive: archive,
      );

  /// These, with [archive] instead, which may be null.
  MeasureSettings withArchive(String? archive) =>
      MeasureSettings(server: server, network: network, archive: archive);
}
