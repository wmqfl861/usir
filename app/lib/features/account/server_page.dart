// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../design/design.dart';
import '../../generated/usir_constants.g.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'l10n/account_localizations.dart';
import 'login_texts.dart';
import 'server_facts.dart';

/// Lets the user choose the server that their account is or will be on: the
/// official one, or a self-hosted one by its name. The name that they type
/// is the one that counts, never one that a server gives itself. Closes with
/// the [ServerInfo] of the chosen one.
class ServerPage extends StatefulWidget {
  const ServerPage({super.key, required this.current});

  /// The name of the server that is chosen now.
  final String current;

  @override
  State<ServerPage> createState() => _ServerPageState();
}

class _ServerPageState extends State<ServerPage> {
  late final _name = TextEditingController(
    text: _isOfficial(widget.current) ? '' : widget.current,
  );
  late bool _own = !_isOfficial(widget.current);
  final _lookUp = UserAction();

  static bool _isOfficial(String name) =>
      name == UsirConstants.officialServerName;

  @override
  void dispose() {
    _name.dispose();
    _lookUp.dispose();
    super.dispose();
  }

  void _choose({required bool own}) {
    if (_lookUp.running) return;
    _lookUp.clear();
    setState(() => _own = own);
  }

  Future<void> _go() async {
    final auth = CoreScope.of(context).auth();
    final own = _own;
    final name = own ? _name.text : UsirConstants.officialServerName;
    late ServerInfo server;
    final found = await _lookUp.run(
      () async => server = await auth.serverInfo(server: name),
    );
    if (!found || !mounted) return;
    // Who runs a self-hosted server matters: it is shown first.
    final chosen =
        !own ||
        (await openPage<bool>(context, OwnServerPage(server: server)) ?? false);
    if (chosen && mounted) closePageOf(context, server);
  }

  @override
  Widget build(BuildContext context) {
    final texts = AccountLocalizations.of(context);
    return ListenableBuilder(
      listenable: Listenable.merge([_lookUp, _name]),
      builder: (context, _) => StepPage(
        heading: texts.accountServerHeading,
        intro: texts.accountServerIntro,
        actions: [
          UsirButton(
            key: const Key('server.go'),
            label: CommonLocalizations.of(context).commonNext,
            busy: _lookUp.running,
            onPressed: _own && _name.text.trim().isEmpty ? null : _go,
          ),
        ],
        children: [
          Section(
            children: [
              ChoiceRow(
                key: const Key('server.official'),
                title: texts.accountServerOfficial,
                subtitle: UsirConstants.officialServerName,
                selected: !_own,
                onTap: () => _choose(own: false),
              ),
              ChoiceRow(
                key: const Key('server.own'),
                title: texts.accountServerOwn,
                subtitle: texts.accountServerOwnHint,
                selected: _own,
                onTap: () => _choose(own: true),
              ),
            ],
          ),
          if (_own)
            LabeledField(
              label: texts.accountServerName,
              field: (label) => TextField(
                key: const Key('server.name'),
                controller: _name,
                enabled: !_lookUp.running,
                autocorrect: false,
                enableSuggestions: false,
                keyboardType: TextInputType.url,
                textInputAction: TextInputAction.go,
                decoration: InputDecoration(
                  label: label,
                  helperText: texts.accountServerNameHelper,
                ),
                onChanged: (_) => _lookUp.clear(),
                onSubmitted: (name) {
                  if (name.trim().isNotEmpty) _go();
                },
              ),
            ),
          if (_lookUp.error case final error?)
            ErrorNotice(
              error: error,
              text: serverErrorText(
                context,
                error,
                _own ? _name.text.trim() : UsirConstants.officialServerName,
              ),
            ),
        ],
      ),
    );
  }
}

/// What a self-hosted server is like, before the user chooses it. Closes
/// with true when they do.
class OwnServerPage extends StatelessWidget {
  const OwnServerPage({super.key, required this.server});

  /// The server.
  final ServerInfo server;

  @override
  Widget build(BuildContext context) {
    final texts = AccountLocalizations.of(context);
    return StepPage(
      heading: server.serverName,
      intro: texts.accountServerTrust,
      actions: [
        UsirButton(
          key: const Key('server.use'),
          label: texts.accountServerUse,
          onPressed: () => closePage(context, true),
        ),
      ],
      children: [ServerFacts(server: server)],
    );
  }
}
