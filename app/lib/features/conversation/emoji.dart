// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import 'l10n/conversation_localizations.dart';

/// A group of the emoji that the app offers. All of them are from Unicode 9
/// or older, which every phone that the app runs on can show, and none has a
/// skin tone or a flag to choose.
enum EmojiGroup {
  faces(Icons.emoji_emotions_outlined, _faces),
  nature(Icons.pets_outlined, _nature),
  food(Icons.restaurant_outlined, _food),
  activity(Icons.sports_soccer_outlined, _activity),
  objects(Icons.lightbulb_outline, _objects),
  symbols(Icons.favorite_border, _symbols);

  const EmojiGroup(this.icon, this._emoji);

  /// A picture for the group.
  final IconData icon;
  final String _emoji;

  /// Its emoji, one after the other.
  List<String> get emoji => _emoji.split(' ');

  /// Its name.
  String label(BuildContext context) {
    final texts = ConversationLocalizations.of(context);
    return switch (this) {
      faces => texts.conversationEmojiFaces,
      nature => texts.conversationEmojiNature,
      food => texts.conversationEmojiFood,
      activity => texts.conversationEmojiActivity,
      objects => texts.conversationEmojiObjects,
      symbols => texts.conversationEmojiSymbols,
    };
  }
}

const _faces =
    '😀 😁 😂 🤣 😃 😄 😅 😆 😉 😊 😋 😎 😍 😘 😗 😙 😚 🙂 🤗 🤔 😐 😑 😶 🙄 '
    '😏 😣 😥 😮 🤐 😯 😪 😫 😴 😌 😛 😜 😝 🤤 😒 😓 😔 😕 🙃 🤑 😲 🙁 😖 😞 '
    '😟 😤 😢 😭 😦 😧 😨 😩 😬 😰 😱 😳 😵 😡 😠 😇 🤠 🤡 🤥 😷 🤒 🤕 🤢 🤧 '
    '😈 👿 👹 👺 💀 👻 👽 👾 🤖 💩 😺 😸 😹 😻 😼 😽 🙀 😿 😾 🙈 🙉 🙊 '
    '👍 👎 👌 ✌️ 🤞 🤘 🤙 👈 👉 👆 👇 ☝️ ✋ 🤚 🖐️ 🖖 👋 ✍️ 👏 🙌 👐 🙏 🤝 💪 '
    '✊ 👊 🤛 🤜 💅 👂 👃 👀 👁️ 👅 👄 👶 👦 👧 👨 👩 👴 👵 🙍 🙅 🙆 💁 🙋 🙇 '
    '🤦 🤷 🏃 💃 🕺 👫 👪';

const _nature =
    '🐶 🐱 🐭 🐹 🐰 🦊 🐻 🐼 🐨 🐯 🦁 🐮 🐷 🐽 🐸 🐵 🐒 🐔 🐧 🐦 🐤 🐣 🐥 🦆 '
    '🦅 🦉 🦇 🐺 🐗 🐴 🦄 🐝 🐛 🦋 🐌 🐞 🐜 🕷️ 🦂 🐢 🐍 🦎 🐙 🦑 🦐 🦀 🐡 🐠 '
    '🐟 🐬 🐳 🐋 🦈 🐊 🐅 🐆 🦍 🐘 🦏 🐪 🐫 🐃 🐂 🐄 🐎 🐖 🐏 🐑 🐐 🦌 🐕 🐩 '
    '🐈 🐓 🦃 🕊️ 🐇 🐁 🐀 🐿️ 🐾 🐉 🐲 🌵 🎄 🌲 🌳 🌴 🌱 🌿 🍀 🍁 🍂 🍃 🍄 🐚 '
    '🌾 💐 🌷 🌹 🥀 🌺 🌸 🌼 🌻 🌞 🌝 🌛 🌜 🌚 🌕 🌙 ⭐ 🌟 ✨ ⚡ ☄️ 🔥 🌈 ☀️ '
    '⛅ ☁️ 🌧️ ⛈️ ❄️ ⛄ 🌬️ 💨 💧 💦 ☔ 🌊';

const _food =
    '🍏 🍎 🍐 🍊 🍋 🍌 🍉 🍇 🍓 🍈 🍒 🍑 🍍 🥝 🥑 🍅 🍆 🥒 🥕 🌽 🌶️ 🥔 🍠 🌰 '
    '🥜 🍯 🥐 🍞 🥖 🧀 🥚 🍳 🥓 🥞 🍤 🍗 🍖 🍕 🌭 🍔 🍟 🥙 🌮 🌯 🥗 🥘 🍝 🍜 '
    '🍲 🍥 🍣 🍱 🍛 🍚 🍙 🍘 🍢 🍡 🍧 🍨 🍦 🍰 🎂 🍮 🍭 🍬 🍫 🍿 🍩 🍪 🥛 🍼 '
    '☕ 🍵 🍶 🍺 🍻 🥂 🍷 🥃 🍸 🍹 🍾 🥄 🍴 🍽️';

const _activity =
    '⚽ 🏀 🏈 ⚾ 🎾 🏐 🏉 🎱 🏓 🏸 🥅 🏒 🏑 🏏 ⛳ 🏹 🎣 🥊 🥋 ⛸️ 🎿 🏂 🏋️ 🤺 '
    '🤸 🏌️ 🏄 🏊 🚣 🏇 🚴 🚵 🎽 🏅 🏆 🥇 🥈 🥉 🎫 🎪 🎭 🎨 🎬 🎤 🎧 🎼 🎹 🥁 '
    '🎷 🎺 🎸 🎻 🎲 🎯 🎳 🎮 🎰 🚗 🚕 🚙 🚌 🚎 🏎️ 🚓 🚑 🚒 🚐 🚚 🚛 🚜 🛴 🚲 '
    '🛵 🏍️ 🚨 🚄 🚆 🚇 🚉 ✈️ 🛫 🛬 🚀 🛰️ 🚁 ⛵ 🚤 🛳️ ⚓ 🚧 ⛽ 🚦 🗺️ 🗿 🗽 🗼 '
    '🏰 🏯 🎡 🎢 🎠 ⛲ 🏖️ 🏝️ 🌋 ⛰️ 🏔️ 🗻 🏕️ ⛺ 🏠 🏡 🏢 🏥 🏦 🏨 🏪 🏫 💒 🌅 '
    '🌄 🎇 🎆 🌃 🌉 🌌';

const _objects =
    '⌚ 📱 💻 ⌨️ 🖥️ 🖨️ 🖱️ 🎥 📷 📸 📹 📞 ☎️ 📺 📻 ⏰ ⏳ 📡 🔋 🔌 💡 🔦 🕯️ 🗑️ '
    '💸 💵 💴 💶 💷 💰 💳 💎 ⚖️ 🔧 🔨 ⚒️ 🛠️ ⛏️ 🔩 ⚙️ 🔪 🗡️ 🛡️ 🚬 🔮 📿 💈 🔭 '
    '🔬 💊 💉 🌡️ 🚽 🚿 🛁 🔑 🗝️ 🚪 🛋️ 🛏️ 🖼️ 🛍️ 🛒 🎁 🎈 🎏 🎀 🎊 🎉 🏮 🎐 ✉️ '
    '📩 📧 💌 📦 📮 📜 📄 📊 📈 📉 📅 📋 📁 📰 📓 📕 📗 📘 📙 📚 📖 🔖 🔗 📎 '
    '📐 📏 📌 📍 ✂️ ✏️ 📝 🔍 🔒 🔓 👓 👕 👖 👗 👙 👚 👛 👜 🎒 👞 👟 👠 👢 👑 '
    '👒 🎩 🎓 💄 💍 🌂 💼';

const _symbols =
    '❤️ 💛 💚 💙 💜 🖤 💔 ❣️ 💕 💞 💓 💗 💖 💘 💝 💋 💯 💢 💥 💫 💬 💭 💤 ✅ '
    '❌ ⭕ 🚫 ❗ ❓ ❕ ❔ ‼️ ⁉️ ⚠️ 🔞 ♻️ ✔️ ➕ ➖ ➗ ✖️ ➡️ ⬅️ ⬆️ ⬇️ 🔄 🔙 🔚 🔛 🔜 '
    '🔝 🆗 🆕 🆒 🆓 🆙 🔴 🔵 ⚪ ⚫ 🔺 🔻 🔸 🔹 🔶 🔷 🔔 🔕 📣 📢 ♠️ ♣️ ♥️ ♦️ 🃏 '
    '🀄 🎵 🎶 ➰ ©️';
