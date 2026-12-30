// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:usir_app/shell/system_services.dart';

/// The links that open the app on a phone of the tests. The one that comes
/// while the app is closed starts it.
mixin PhoneLinks implements SystemServices {
  StreamController<String>? _links;
  final _waitingLinks = <String>[];

  @override
  Stream<String> get openedLinks {
    // The app may be shown anew, on the same phone.
    final links = _links = StreamController<String>();
    _waitingLinks.forEach(links.add);
    _waitingLinks.clear();
    return links.stream;
  }

  /// The user opens [link] somewhere outside of the app.
  void openLink(String link) => switch (_links) {
    final links? when links.hasListener => links.add(link),
    _ => _waitingLinks.add(link),
  };
}
