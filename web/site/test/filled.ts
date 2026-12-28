// SPDX-License-Identifier: AGPL-3.0-only
// The facts of the texts as the operator of a server could fill them in: made up, as all
// that the repository has of them is what is still to be decided (content/facts.json).

import { parseFacts } from "../tools/facts.ts";

export const MAIL = "contact@example.org";

export const FILLED_FILE = {
  operator: { zh: "某某", en: "Somebody Example" },
  operator_place: { zh: "甲国", en: "Country A" },
  server_place: { zh: "乙国", en: "Country B" },
  server_host: "Example Hosting",
  backup_storage: "Example Storage",
  mail: MAIL,
  mail_host: { zh: "某家公司的邮箱", en: "Example Mail" },
  mail_sender: "Example Sender",
  sms_sender: { zh: "还没有，所以不能用手机号注册", en: "none yet, so no phone numbers" },
  rules_in_force: "2027-02-01",
  privacy_in_force: "2027-02-28",
};

export const FILLED = parseFacts(JSON.stringify(FILLED_FILE), "filled.ts");
