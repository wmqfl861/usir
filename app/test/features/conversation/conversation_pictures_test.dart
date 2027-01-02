// SPDX-License-Identifier: AGPL-3.0-only

// Pictures of the conversation in every state.
@TestOn('linux')
library;

import 'dart:async';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/task.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/conversation/anchored_list.dart';
import 'package:usir_app/features/conversation/conversation_view.dart';
import 'package:usir_app/features/conversation/text_page.dart';

import 'conversations.dart';

const _hour = Duration(hours: 1);
const _minute = Duration(minutes: 1);

AttachmentInfo _file(
  AttachmentState state, {
  String? name = '装备清单.xlsx',
  int? size = 482_304,
  String? mediaType,
}) => AttachmentInfo(
  name: name,
  size: size == null ? null : BigInt.from(size),
  mediaType: mediaType,
  state: state,
);

MessageContent _image(AttachmentState state) => MessageContent.image(
  file: _file(state, name: null, mediaType: 'image/jpeg'),
  width: 1600,
  height: 1200,
);

final _long = '登山之前请每个人把装备再检查一遍。' * 200;

void main() {
  setUpGoldens();

  late void Function() later;

  pageGolden(
    'conversation_private',
    page: () => conversationPage(
      MockConversation(
        'chat',
        items: [
          happened('start', const TimelineNote.chatStarted(), ago: _hour * 26),
          item(
            incoming(
              '1',
              '周六去爬山吗？我看了天气，上午晴，下午可能有雨。',
              ago: _hour * 25,
              path: MessagePath.server,
            ),
          ),
          item(
            outgoing(
              '2',
              '去',
              ago: _hour * 24,
              sending: const SendState.delivered(),
              path: MessagePath.server,
            ),
          ),
          item(
            incoming('3', '那早上七点在地铁站见。', ago: _hour, path: MessagePath.direct),
          ),
          item(
            incoming(
              '4',
              '记得带水。',
              ago: _hour - _minute,
              path: MessagePath.direct,
            ),
          ),
          item(
            outgoing(
              '5',
              '好，我带两瓶。Shall I bring the map as well?',
              ago: _minute * 50,
              sending: const SendState.delivered(),
              path: MessagePath.relayed,
              quote: const Quote(
                messageId: '4',
                quoted: QuotedMessage(
                  outgoing: false,
                  kind: PreviewKind.text,
                  text: '记得带水。',
                ),
              ),
            ),
          ),
          item(incoming('6', '地图我有。', ago: _minute, path: MessagePath.direct)),
        ],
        state: unread(1),
      ),
    ),
  );

  pageGolden(
    'conversation_states',
    page: () => conversationPage(
      MockConversation(
        'chat',
        items: [
          for (final (id, sending, path) in [
            ('1', const SendState.delivered(), MessagePath.direct),
            ('2', const SendState.sent(), MessagePath.server),
            ('3', const SendState.sending(), null),
            ('4', const SendState.notReceived(), MessagePath.server),
            ('5', const SendState.waiting(reason: WaitReason.peerChoice), null),
            ('6', const SendState.asksForServer(), null),
            (
              '7',
              const SendState.failed(
                error: UsirError(
                  kind: ErrorKind.internal,
                  code: 'USIR_ARCHIVE_STORAGE_FULL',
                  message: '',
                ),
              ),
              null,
            ),
          ])
            item(outgoing(id, '在路上了', sending: sending, path: path)),
          item(
            outgoing(
              '8',
              '',
              content: const MessageContent.recalled(by: RecalledBy.sender),
            ),
          ),
        ],
      ),
    ),
  );

  pageGolden(
    'conversation_waiting',
    page: () => conversationPage(
      MockConversation(
        'chat',
        items: [
          for (final reason in WaitReason.values)
            item(
              outgoing(
                reason.name,
                '到了吗',
                sending: SendState.waiting(reason: reason),
              ),
            ),
        ],
      ),
    ),
    size: const Size(360, 1160),
  );

  // A backup brought the first one to this phone. The next ones the server
  // still had.
  pageGolden(
    'conversation_handed_over',
    page: () => conversationPage(
      MockConversation(
        'chat',
        items: [
          item(incoming('1', '周六还去爬山吗？', ago: _hour * 4)),
          item(
            incoming(
              '2',
              '我想早一点出发。',
              ago: _hour * 4 - _minute,
              unproven: UnprovenReason.handedOver,
            ),
          ),
          item(
            outgoing(
              '3',
              '好，七点见。',
              ago: _hour * 3,
              unproven: UnprovenReason.handedOver,
            ),
          ),
          item(incoming('4', '我到车站了。')),
        ],
      ),
    ),
  );

  pageGolden(
    'conversation_channel',
    page: () => conversationPage(
      channel: true,
      start: const WindowStart.latest(),
      MockConversation(
        'channel',
        start: const HistoryStart.joined(
          reason: SinceJoinedReason.withoutHistoryKeys,
        ),
        items: [
          item(
            incoming(
              '1',
              '新来的朋友先看群公告。',
              ago: _hour * 30,
              unproven: UnprovenReason.handedOver,
            ),
          ),
          happened(
            'joined',
            const TimelineNote.member(
              name: '小本',
              others: 0,
              change: MemberChange.joined,
              byOperator: false,
            ),
            ago: _hour * 28,
          ),
          item(
            incoming(
              '2',
              '@所有人 周六八点出发，@Cleo 带队。',
              ago: _hour * 2,
              mentions: const [
                Mention(start: 0, end: 4, target: MentionTarget.everyone()),
                Mention(
                  start: 12,
                  end: 17,
                  target: MentionTarget.member(memberId: 'cleo'),
                ),
              ],
              mentionsMe: true,
            ),
          ),
          item(incoming('3', '收到', ago: _hour * 2 - _minute, sender: cleo)),
          item(
            incoming('4', '我带急救包。', ago: _hour * 2 - _minute * 2, sender: cleo),
          ),
          item(
            incoming(
              '5',
              '',
              ago: _hour,
              sender: ben,
              content: const MessageContent.recalled(by: RecalledBy.admin),
            ),
          ),
          happened(
            'removed',
            const TimelineNote.member(
              name: 'Dora',
              others: 2,
              change: MemberChange.removed,
              byOperator: true,
            ),
            ago: _minute * 50,
          ),
          item(outgoing('6', '我也去，算我一个', ago: _minute * 40)),
          item(
            incoming(
              '7',
              '',
              ago: _minute * 30,
              sender: null,
              content: const MessageContent.unvouched(
                reason: UnvouchedReason.notEncrypted,
                text: '点这个链接领奖',
              ),
              actions: const [],
            ),
          ),
          item(
            incoming(
              '8',
              '',
              ago: _minute * 20,
              sender: ben,
              content: const MessageContent.unreadable(
                reason: UnreadableReason.keyMissing,
              ),
            ),
          ),
          item(
            incoming(
              '8b',
              '',
              ago: _minute * 15,
              sender: ben,
              content: const MessageContent.unreadable(
                reason: UnreadableReason.notThereYet,
              ),
            ),
          ),
          item(
            incoming(
              '9',
              '',
              ago: _minute * 10,
              sender: ben,
              content: const MessageContent.unknown(),
            ),
          ),
        ],
      ),
    ),
    size: const Size(360, 1080),
  );

  // The operator of the server deleted four of them. Those that are encrypted
  // stay on this phone. The last one the server did not delete for the user.
  pageGolden(
    'conversation_deleted',
    page: () => conversationPage(
      channel: true,
      onWhyDeleted: (_) {},
      MockConversation(
          'channel',
          items: [
            item(incoming('1', '扫码领奖，先到先得', ago: _hour, sender: ben)),
            item(outgoing('2', '扫码付定金', ago: _minute * 50)),
            item(incoming('3', '低价出全套登山装备', ago: _minute * 40, sender: ben)),
            item(outgoing('4', '收款码在这里，今天之内付清有优惠', ago: _minute * 30)),
            item(incoming('5', '周六八点出发。', ago: _minute * 10)),
            item(
              outgoing(
                '6',
                '我家的地址是……',
                ago: _minute * 5,
                sending: const SendState.notRecalled(error: unwell),
              ),
            ),
          ],
        )
        ..deleteByOperator('1')
        ..deleteByOperator('2')
        ..deleteByOperator('3', encrypted: true)
        ..deleteByOperator('4', encrypted: true),
    ),
  );

  pageGolden(
    'conversation_files',
    core: appIn,
    page: () {
      final conversation = MockConversation(
        'chat',
        items: [
          item(
            incoming(
              'image',
              '',
              content: _image(const AttachmentState.local()),
              path: MessagePath.direct,
            ),
          ),
          item(
            incoming(
              'voice',
              '',
              content: MessageContent.voice(
                file: _file(const AttachmentState.local(), name: null),
                durationMs: 12_400,
                waveform: Uint8List.fromList([
                  for (var i = 0; i < 40; i++) (i * 37) % 80 + 10,
                ]),
              ),
              path: MessagePath.direct,
            ),
          ),
          for (final (id, state) in [
            ('remote', const AttachmentState.remote()),
            ('coming', const AttachmentState.remote()),
            ('paused', const AttachmentState.paused()),
            ('failed', const AttachmentState.failed(error: offline)),
            ('gone', const AttachmentState.gone()),
          ])
            item(
              incoming(
                id,
                '',
                content: MessageContent.file(file: _file(state)),
                path: MessagePath.server,
              ),
            ),
          item(
            outgoing(
              'own',
              '',
              content: MessageContent.file(
                file: _file(const AttachmentState.local()),
              ),
              sending: const SendState.sent(),
              path: MessagePath.server,
            ),
          ),
        ],
      );
      conversation.thumbnailBytes['image'] = demoPicture;
      unawaited(conversation.download(messageId: 'coming'));
      conversation.reportTransfer(
        'coming',
        TaskProgress(
          done: BigInt.from(200_000),
          total: BigInt.from(482_304),
          stage: 'download',
        ),
      );
      return conversationPage(conversation);
    },
    act: loadImages,
    size: const Size(360, 1080),
  );

  // What the app cannot be sure of or has not got, in a channel where the
  // user cannot write.
  pageGolden(
    'conversation_doubts',
    page: () => conversationPage(
      channel: true,
      MockConversation(
        'channel',
        items: [
          item(
            incoming(
              'old',
              '老地方见。',
              ago: _hour * 5,
              sender: cleo,
              unproven: UnprovenReason.oldBackup,
            ),
          ),
          TimelineItem.gap(
            id: 'lost',
            state: const GapState.failed(error: offline),
          ),
          item(
            incoming(
              'unvouched',
              '',
              ago: _hour * 2,
              content: const MessageContent.unvouched(
                reason: UnvouchedReason.notEncrypted,
                text: '集合地点改到东门。',
              ),
            ),
          ),
          item(incoming('last', '没有改，还是南门。', ago: _hour)),
        ],
        state: closed(
          NoSendReason.muted(
            untilMs: pictureTime.add(_hour * 20).millisecondsSinceEpoch,
          ),
        ),
      ),
    ),
    act: (tester) => tapAbove(tester, key('message.showAnyway')),
  );

  // What is new begins with messages that are on their way.
  pageGolden(
    'conversation_missing',
    page: () => conversationPage(
      channel: true,
      MockConversation(
        'channel',
        items: [
          item(incoming('read', '明天几点集合？', ago: _hour * 9, sender: ben)),
          const TimelineItem.gap(id: 'gap', state: GapState.open()),
          item(incoming('1', '那就八点，在南门。', ago: _hour * 2)),
          item(incoming('2', '收到，我带水。', ago: _hour, sender: cleo)),
        ],
        state: unread(2),
        fetch: () => Completer<void>().future,
      ),
    ),
  );

  // On a phone where nobody is logged in any more: nothing else comes.
  pageGolden(
    'conversation_this_phone',
    core: () => appIn(SessionPhase.readOnly),
    page: () => conversationPage(
      channel: true,
      MockConversation(
        'channel',
        items: [
          item(
            incoming(
              'image',
              '',
              content: _image(const AttachmentState.remote()),
              ago: _hour * 9,
              sender: ben,
            ),
          ),
          item(
            incoming(
              'voice',
              '',
              content: MessageContent.voice(
                file: _file(const AttachmentState.remote(), name: null),
                durationMs: 12_400,
                waveform: Uint8List.fromList([
                  for (var i = 0; i < 40; i++) (i * 37) % 80 + 10,
                ]),
              ),
              ago: _hour * 8,
              sender: ben,
            ),
          ),
          const TimelineItem.gap(id: 'gap', state: GapState.open()),
          item(
            incoming(
              'file',
              '',
              content: MessageContent.file(
                file: _file(const AttachmentState.remote()),
              ),
              ago: _hour * 2,
              sender: cleo,
            ),
          ),
          item(incoming('text', '清单在上面，照着带就行。', ago: _hour, sender: cleo)),
        ],
        state: closed(const NoSendReason.accountReadOnly()),
        fetch: () async => throw MockErrors.noSession,
      ),
    ),
  );

  // Longer than a message can be, below one that shows only its start.
  pageGolden(
    'conversation_long',
    page: () => conversationPage(
      MockConversation('chat', items: [item(incoming('1', _long))]),
    ),
    act: (tester) => tester.enterText(find.byType(TextField), '很长。' * 3400),
  );

  pageGolden(
    'message_text',
    page: () => MessageTextPage(message: incoming('1', _long)),
  );

  pageGolden(
    'conversation_empty',
    page: () => conversationPage(
      channel: true,
      MockConversation(
        'channel',
        state: closed(const NoSendReason.adminsOnly()),
      ),
    ),
  );

  pageGolden(
    'conversation_loading',
    page: () => UsirPage.custom(
      title: 'Ada',
      body: ConversationView(
        id: 'chat',
        open: (_) => Completer<Conversation>().future,
      ),
    ),
  );

  pageGolden(
    'conversation_error',
    page: () => UsirPage.custom(
      title: 'Ada',
      body: ConversationView(id: 'chat', open: (_) async => throw offline),
    ),
  );

  pageGolden(
    'conversation_writing',
    page: () => conversationPage(MockConversation('chat', items: chatter(4))),
    act: (tester) async {
      await tester.longPress(bubble('3'));
      await settle(tester);
      await tester.tap(find.byIcon(Icons.format_quote));
      await settle(tester);
      await tester.enterText(find.byType(TextField), '好的，\n我六点半到。');
    },
  );

  pageGolden(
    'conversation_emoji',
    page: () => conversationPage(MockConversation('chat', items: chatter(9))),
    act: (tester) => tester.tap(key('input.emoji')),
  );

  pageGolden(
    'conversation_older_messages',
    page: () {
      final conversation = MockConversation('chat', items: chatter(40));
      // They come while the user reads older ones.
      later = () {
        for (final id in ['a', 'b', 'c']) {
          conversation.receive(incoming(id, '在吗', ago: Duration.zero));
        }
      };
      return conversationPage(conversation);
    },
    act: (tester) async {
      await tester.drag(find.byType(AnchoredList), const Offset(0, 900));
      await settle(tester);
      later();
    },
  );

  pageGolden(
    'conversation_menu',
    page: () => conversationPage(
      MockConversation('chat', items: [item(outgoing('1', '在路上了'))]),
    ),
    act: (tester) async => tester.longPress(bubble('1')),
  );
}
