// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/conversation.dart';
import '../../core_api/generated/api/error.dart';
import '../../shell/core_scope.dart';
import '../common/common.dart';
import 'message_texts.dart';

/// How a page lets go of a conversation.
extension LetGo on Conversation {
  /// Closes it before it goes. The core library keeps it for as long as
  /// something still runs on it, such as an image that is coming. If it were
  /// not closed, nobody would hear of new messages until then: they would be
  /// on the screen, as far as the core library knows.
  void letGo() {
    close();
    dispose();
  }
}

/// Opens a conversation and builds on it. It stays open for as long as this
/// is there, so whoever shows another one gives this another key.
class OpenedConversation extends StatefulWidget {
  const OpenedConversation({
    super.key,
    required this.open,
    this.describe = errorText,
    required this.builder,
  });

  /// Opens it.
  final Future<Conversation> Function(UsirApp core) open;

  /// What to tell the user when it does not open.
  final DescribeError describe;

  /// Builds on the conversation.
  final Widget Function(BuildContext context, Conversation conversation)
  builder;

  @override
  State<OpenedConversation> createState() => _OpenedConversationState();
}

class _OpenedConversationState extends State<OpenedConversation> {
  UsirApp? _core;
  Conversation? _conversation;
  UsirError? _error;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final core = CoreScope.of(context);
    if (identical(core, _core)) return;
    _core = core;
    _open();
  }

  Future<void> _open() async {
    final core = _core!;
    _conversation?.letGo();
    _conversation = _error = null;
    try {
      final conversation = await widget.open(core);
      if (!mounted || !identical(core, _core)) return conversation.letGo();
      setState(() => _conversation = conversation);
    } on UsirError catch (error) {
      if (mounted && identical(core, _core)) setState(() => _error = error);
    }
  }

  @override
  void dispose() {
    _conversation?.letGo();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => switch ((_conversation, _error)) {
    (final conversation?, _) => KeyedSubtree(
      key: ObjectKey(conversation),
      child: widget.builder(context, conversation),
    ),
    (_, final error?) => PageError(
      error: error,
      text: widget.describe(context, error),
      onRetry: () {
        _open();
        setState(() {});
      },
    ),
    _ => const PageLoading(),
  };
}
