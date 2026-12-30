// SPDX-License-Identifier: AGPL-3.0-only
// How users reach the operator, as admin-governance.yaml has it: one email address, one web
// page, or both. What the form sends has the form that the module asks for; what people leave
// out or write in their own script is put into it here.

export interface Contact {
  v: 1;
  email?: string;
  page?: string;
}

export type ContactField = "email" | "page";

export const CONTACT_PATH = "/contact";
export const MAX_EMAIL = 254;
export const MAX_PAGE = 500;

const NAME = "[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?";
const HOST = `${NAME}(?:\\.${NAME})+`;
const EMAIL = new RegExp(`^[A-Za-z0-9.!#$%&'*+/=?^_\`{|}~-]{1,64}@${HOST}$`);
const PAGE = new RegExp(
  `^https://${HOST}(?::[0-9]{1,5})?(?:[/?#][A-Za-z0-9._~:/?#\\[\\]@!$&'()*+,;=%-]*)?$`,
);

/** The address of a page, "https://" added where there is no other; null if it is none. */
function pageOf(text: string): string | null {
  let url: URL;
  try {
    url = new URL(/^[a-z][a-z0-9+.-]*:\/\//i.test(text) ? text : `https://${text}`);
  } catch {
    return null;
  }
  return url.href.length <= MAX_PAGE && PAGE.test(url.href) ? url.href : null;
}

/** What the form sends, without the fields that are empty, or which field does not fit. */
export function contactOf(
  email: string,
  page: string,
): { contact: Contact } | { problem: ContactField } {
  const contact: Contact = { v: 1 };
  const address = email.trim();
  if (address !== "") {
    if (address.length > MAX_EMAIL || !EMAIL.test(address)) {
      return { problem: "email" };
    }
    contact.email = address;
  }
  if (page.trim() !== "") {
    const found = pageOf(page.trim());
    if (found === null) {
      return { problem: "page" };
    }
    contact.page = found;
  }
  return { contact };
}
