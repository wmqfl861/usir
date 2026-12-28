// SPDX-License-Identifier: AGPL-3.0-only

import '../../generated/usir_constants.g.dart';
import '../generated/api/community.dart';
import '../generated/api/directory.dart';
import '../mock/mock_directory.dart';
import 'demo_communities.dart';
import 'demo_people.dart';

/// The directory of the demo data, with more communities than one page
/// holds.
MockDirectoryApi demoDirectoryApi() =>
    MockDirectoryApi(categoryList: demoCategories, cards: demoCards());

/// The interest categories.
const demoCategories = [
  DirectoryCategory(
    key: 'outdoors',
    names: [
      CategoryName(lang: 'zh-Hans', name: '户外'),
      CategoryName(lang: 'en', name: 'Outdoors'),
    ],
  ),
  DirectoryCategory(
    key: 'technology',
    names: [
      CategoryName(lang: 'zh-Hans', name: '科技'),
      CategoryName(lang: 'en', name: 'Technology'),
    ],
  ),
  DirectoryCategory(
    key: 'games',
    names: [
      CategoryName(lang: 'zh-Hans', name: '游戏'),
      CategoryName(lang: 'en', name: 'Games'),
    ],
  ),
  DirectoryCategory(
    key: 'reading',
    names: [
      CategoryName(lang: 'zh-Hans', name: '读书'),
      CategoryName(lang: 'en', name: 'Books'),
    ],
  ),
  DirectoryCategory(
    key: 'music',
    names: [
      CategoryName(lang: 'zh-Hans', name: '音乐'),
      CategoryName(lang: 'en', name: 'Music'),
    ],
  ),
  DirectoryCategory(
    key: 'local',
    names: [
      CategoryName(lang: 'zh-Hans', name: '同城'),
      CategoryName(lang: 'en', name: 'Local'),
    ],
  ),
];

/// The listed communities: two that the account is in, and 24 others.
List<DirectoryCard> demoCards() => [
  _card(
    DemoCommunity.hiking.id,
    DemoCommunity.hiking.title,
    '每个周末走一条线，新手友好。集合时间和装备要求看群公告。',
    category: 'outdoors',
    tags: const ['爬山', '新手友好'],
    joinMode: JoinMode.approval,
    members: 10,
  ),
  _card(
    DemoCommunity.translation.id,
    DemoCommunity.translation.title,
    'We translate free software into Chinese.',
    category: 'technology',
    tags: const ['翻译', 'open source'],
    server: DemoCommunity.translation.server,
    members: 240,
  ),
  for (final (index, (category, name, description, tags)) in const [
    ('outdoors', '城市骑行', '晚上七点半出发，二十公里，不拉爆。', ['骑行', '夜骑']),
    ('outdoors', '观鸟记录', '交换观察点和照片，保护鸟类的位置。', ['观鸟']),
    ('outdoors', '徒步装备党', '只聊装备。', ['装备', '徒步']),
    ('outdoors', '江边夜跑', '每周二、四，配速六分半。', ['跑步']),
    ('technology', 'Rust 学习小组', '每周读一章书，互相改作业。', ['Rust', '编程']),
    ('technology', '家庭服务器', '自己搭服务器的人，聊硬件、网络和备份。', ['自建', '硬件']),
    (
      'technology',
      'Keyboard Makers',
      'Handmade keyboards, from switches to firmware.',
      ['keyboards'],
    ),
    ('technology', '地图编辑', '一起画开放的地图。', ['地图', '开放数据']),
    ('games', '桌游开团', '找人、约时间、报名。', ['桌游']),
    ('games', '独立游戏', '玩独立游戏，也做独立游戏。', ['独立游戏', '开发']),
    ('games', 'Chess Corner', 'Slow games and long analyses.', ['chess']),
    ('games', '拼图爱好者', '一千片起步。', ['拼图']),
    ('reading', '科幻读者', '新书、旧书和改编。', ['科幻']),
    ('reading', '诗歌', '每天一首，不评分。', ['诗歌']),
    ('reading', '历史书单', '读完一本再开下一本。', ['历史', '书单']),
    ('reading', 'Slow Reading', 'One long novel a season.', ['novels']),
    ('music', '吉他新手村', '从和弦开始。', ['吉他', '新手友好']),
    ('music', '古典乐现场', '交换演出信息，不倒票。', ['古典乐', '现场']),
    ('music', '合唱团招新', '周日排练，识谱就行。', ['合唱']),
    ('music', 'Vinyl Fridays', 'One record every Friday.', ['vinyl']),
    ('local', '城南邻里', '借工具、拼菜、找走失的猫。', ['邻里']),
    ('local', '带娃周末', '适合孩子的去处。', ['亲子']),
    ('local', '找饭搭子', '一个人也想吃火锅。', ['吃饭']),
    ('local', '旧物新生', '不要的东西送给需要的人，不买卖。', ['闲置', '环保']),
  ].indexed)
    _card(
      'demo-listed-$index',
      name,
      description,
      category: category,
      tags: tags,
      joinMode: index.isEven ? JoinMode.open : JoinMode.approval,
      server: index % 3 == 0
          ? 'community.example'
          : UsirConstants.officialServerName,
      members: 4200 ~/ (index + 1),
    ),
];

DirectoryCard _card(
  String id,
  String name,
  String description, {
  required String category,
  required List<String> tags,
  JoinMode joinMode = JoinMode.open,
  String server = UsirConstants.officialServerName,
  required int members,
}) => DirectoryCard(
  communityId: id,
  serverName: server,
  name: name,
  description: description,
  category: category,
  tags: tags,
  lang: description.codeUnitAt(0) < 0x80 ? 'en' : 'zh-Hans',
  joinMode: joinMode,
  memberCount: members,
  updatedAtMs: demoTime(Duration(days: members % 30)),
);
