// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/chats.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import '../communities/preview_page.dart';
import 'compose_request_page.dart';
import 'l10n/messages_localizations.dart';
import 'person_page.dart';

/// Asks whom the user wants to chat with: their link or their account ID.
class StartChatPage extends StatefulWidget {
  const StartChatPage({super.key});

  @override
  State<StartChatPage> createState() => _StartChatPageState();
}

class _StartChatPageState extends State<StartChatPage> {
  final _input = TextEditingController();
  final _open = UserAction();

  /// What is wrong with the input, when the app itself can tell.
  String? _problem;

  @override
  void dispose() {
    _input.dispose();
    _open.dispose();
    super.dispose();
  }

  void _changed() {
    _open.clear();
    setState(() => _problem = null);
  }

  Future<void> _paste() async {
    final data = await Clipboard.getData(Clipboard.kTextPlain);
    final text = data?.text?.trim() ?? '';
    if (!mounted || text.isEmpty) return;
    _input.text = text;
    _changed();
  }

  /// Goes on to the person whose link it is, or to the request for the
  /// account that the user typed, unless the input is not a person or is the
  /// user's own account, [me].
  Future<void> _next(String? me) async {
    final texts = MessagesLocalizations.of(context);
    final core = CoreScope.of(context);
    _changed();
    final typed = accountIdIn(_input.text);
    if (typed != null) {
      if (typed == me) {
        setState(() => _problem = texts.messagesStartSelf);
        return;
      }
      // Without a link there is nothing to compare. The core library checks
      // the identity itself before the request goes out.
      openPage<void>(
        context,
        ComposeRequestPage(
          target: ChatTarget.user(userId: typed),
          userId: typed,
          overTabs: true,
        ),
      );
      return;
    }
    final link = _input.text.trim();
    LinkTarget? target;
    final opened = await _open.run(
      () async => target = await core.openLink(
        link: link,
        entry: const LinkEntry.paste(),
      ),
    );
    if (!opened || !mounted) return;
    switch (target!) {
      case LinkTarget_User(:final userId) when userId == me:
        setState(() => _problem = texts.messagesStartSelf);
      case final LinkTarget_User target:
        openPage<void>(context, PersonPage(link: link, target: target));
      // Not a person, but the user has the link in hand.
      case final LinkTarget_Community target:
        openPage<void>(context, CommunityPreviewPage.ofLink(target));
      case LinkTarget_VerifiedInPerson() ||
          LinkTarget_AnotherAccount() ||
          LinkTarget_Migration() ||
          LinkTarget_LoginCallback() ||
          LinkTarget_Web() ||
          LinkTarget_NotHere():
        setState(() => _problem = texts.messagesStartUnknown);
    }
  }

  @override
  Widget build(BuildContext context) {
    return CoreValue(
      stream: (core) => core.sessionState(),
      builder: (context, session) => ListenableBuilder(
        listenable: Listenable.merge([_input, _open]),
        builder: (context, _) => _page(context, session?.userId),
      ),
    );
  }

  Widget _page(BuildContext context, String? me) {
    final texts = MessagesLocalizations.of(context);
    return StepPage(
      heading: texts.messagesStart,
      actions: [
        UsirButton(
          key: const Key('start.next'),
          label: CommonLocalizations.of(context).commonNext,
          busy: _open.running,
          onPressed: _input.text.trim().isEmpty ? null : () => _next(me),
        ),
      ],
      children: [
        LabeledField(
          label: texts.messagesStartField,
          hasIcon: true,
          field: (label) => TextField(
            key: const Key('start.input'),
            controller: _input,
            autofocus: true,
            autocorrect: false,
            enableSuggestions: false,
            keyboardType: TextInputType.url,
            textInputAction: TextInputAction.next,
            onChanged: (_) => _changed(),
            onSubmitted: (text) {
              if (text.trim().isNotEmpty) _next(me);
            },
            decoration: InputDecoration(
              label: label,
              helperText: texts.messagesStartHelper,
              errorText: _problem ?? _errorOf(context),
              suffixIcon: IconButton(
                key: const Key('start.paste'),
                tooltip: texts.messagesStartPaste,
                icon: const Icon(Icons.content_paste),
                onPressed: _paste,
              ),
            ),
          ),
        ),
      ],
    );
  }

  String? _errorOf(BuildContext context) => switch (_open.error) {
    null => null,
    UsirError(kind: ErrorKind.invalidInput) => MessagesLocalizations.of(
      context,
    ).messagesStartMalformed,
    final error => errorText(context, error),
  };
}

/// The account ID in [input], if it is one: `@name:server`, with spaces
/// around it. The name of the server is put in lower case, the only way it
/// is written (`contracts/formats/account-id.md`), as people type names of
/// servers as they like.
String? accountIdIn(String input) {
  final match = _accountId.firstMatch(input.trim());
  if (match == null) return null;
  return '@${match[1]}:${match[2]!.toLowerCase()}';
}

final _accountId = RegExp(r'^@([a-z0-9._=/+\-]+):([A-Za-z0-9.\-:\[\]]+)$');
