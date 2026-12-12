// The phone's copy of web/core/api.js: the same names, answered from the one
// document the Mac uploaded (creator-portal-phone/v1). It asks nothing of any
// server and changes nothing. `make site` puts this file over the portal's.

export const SECRET = "";
export const WRITES = false;
export const PHONE = true;

export class ApiError extends Error {
  constructor(message, state, status) {
    super(message);
    this.state = state;
    this.status = status;
  }
}

let doc = null;
/** The document every view reads. */
export function use(d) {
  doc = d;
}

export const artUrl = (slug, variant = "art") => doc?.art?.[slug]?.[variant] || "";
export const tuneUrl = () => "";

/** Nothing to forget: the one document is the page's only reading. */
export function forget() {}

const given = (what, v) => (v ? Promise.resolve(v) : Promise.reject(new ApiError(`${what} is not in this copy`, "missing")));
const onTheMac = async () => {
  throw new ApiError("This is on your Mac: open the portal there.", "missing");
};

/** The plan between two dates: an entry is in when its date or a slot's day is, as the portal's own answer has it. */
function between(cal, from, to) {
  if (!cal) return cal;
  const inside = (d) => !!d && (!from || d >= from) && (!to || d <= to);
  return { ...cal, entries: cal.entries.filter((e) => inside(e.date) || e.slots.some((s) => inside(s.day))) };
}

export const api = {
  status: () => given("The platforms' state", doc.status),
  content: () => given("Content", doc.content),
  art: () => given("The art", { designs: Object.fromEntries(Object.entries(doc.art || {}).map(([slug, v]) => [slug, Object.keys(v)])) }),
  sparks: (days = 7) => given("The hourly counts", doc.sparks?.[days <= 7 ? 7 : 30]),
  reception: (days = 30) => given("Reception", doc.reception?.[days]),
  calendar: (from, to) => given("The calendar", between(doc.calendar, from, to)),
  history: (platform, post) =>
    given("This post's history", doc.history?.[`${platform}:${post}`]).then((h) => ({ platform, post, days: doc.history_days, ...h })),
  /** How many comments waited on each platform when the Mac last read them; null when it never has. */
  waiting: () => doc.inbox || null,
  account: () => given("The account", doc.account && { platforms: doc.account }),

  inboxRead: () => false,
  inbox: onTheMac,
  playlists: onTheMac,
  refreshPlaylists: onTheMac,
  thread: onTheMac,
  readThread: onTheMac,
  people: onTheMac,
  refreshPeople: onTheMac,
  snapshot: onTheMac,
  link: onTheMac,
  linkSuggested: onTheMac,
  replyPreview: onTheMac,
  replySend: onTheMac,
};
