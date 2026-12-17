// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import 'l10n/communities_localizations.dart';

/// The Communities tab: the communities the account belongs to. A
/// placeholder until WP8 builds it on `CommunitiesApi`.
class CommunitiesPage extends StatelessWidget {
  const CommunitiesPage({super.key});

  @override
  Widget build(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    return Scaffold(
      appBar: AppBar(title: Text(texts.communitiesTitle)),
      body: Center(child: Text(texts.communitiesEmpty)),
    );
  }
}
