// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:convert';
import 'dart:io';

import '../../platform/phone.dart';
import '../../platform/push.dart';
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

  /// Starts [push], from when the core library is open; null on a phone where
  /// no pushes can come yet.
  PhonePush Function()? startPush;

  /// What has pushes come to this phone. It starts when the page about them
  /// opens the first time: the phone then asks the tester whether the app may
  /// show notices, and no other test needs any.
  late final PhonePush push = startPush!();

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

/// What a tester sees on the app's icon while a notice stands for several
/// messages. The files have the names.
enum IconShows {
  /// How many they are.
  number,

  /// Another number, such as that of the notices.
  other,

  /// Only that there is something.
  dot,

  nothing,
}

/// What the pages remember between two starts of the app.
class MeasureSettings {
  const MeasureSettings({
    this.server,
    this.network,
    this.inMainland,
    this.archive,
    this.serverName,
    this.phoneSettings,
    this.icon,
  });

  MeasureSettings._(Map<String, dynamic> json)
    : server = json['server'] as String?,
      network = json['network'] as String?,
      inMainland = json['in_mainland'] as bool?,
      archive = json['archive'] as String?,
      serverName = json['server_name'] as String?,
      phoneSettings = json['phone_settings'] as String?,
      icon = IconShows.values.asNameMap()[json['icon']];

  /// The address of the server.
  final String? server;

  /// The tester's words for their network.
  final String? network;

  /// Whether that is in mainland China.
  final bool? inMainland;

  /// The label for the archive that was filled and waits for the second half.
  final String? archive;

  /// The name of the server that sends messages to this phone.
  final String? serverName;

  /// The tester's words for how the phone is set up.
  final String? phoneSettings;

  /// What the home screen makes of the number of messages.
  final IconShows? icon;

  Map<String, Object?> get _json => {
    'server': server,
    'network': network,
    'in_mainland': inMainland,
    'archive': archive,
    'server_name': serverName,
    'phone_settings': phoneSettings,
    'icon': icon?.name,
  };

  /// These, with what is given instead.
  MeasureSettings copyWith({
    String? server,
    String? network,
    bool? inMainland,
    String? serverName,
    String? phoneSettings,
    IconShows? icon,
  }) => MeasureSettings(
    server: server ?? this.server,
    network: network ?? this.network,
    inMainland: inMainland ?? this.inMainland,
    archive: archive,
    serverName: serverName ?? this.serverName,
    phoneSettings: phoneSettings ?? this.phoneSettings,
    icon: icon ?? this.icon,
  );

  /// These, with [archive] instead, which may be null.
  MeasureSettings withArchive(String? archive) => MeasureSettings(
    server: server,
    network: network,
    inMainland: inMainland,
    archive: archive,
    serverName: serverName,
    phoneSettings: phoneSettings,
    icon: icon,
  );
}
