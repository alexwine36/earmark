import type {
  Action,
  Device,
  Jobs,
  Match,
  ScanStatus,
  State,
} from "@repo/bindings";
import type {
  AdminUser,
  ApiKey,
  AuditEntry,
  AuthStatus,
  BlockMap,
  BookDetail,
  Bookmark,
  ContentBlock,
  DataClient,
  LibraryBook,
  Me,
  Position,
} from "./client";

const a = "anchored" as const;
const g = "guessed" as const;
const u = "unresolved" as const;
const sure: Match = { state: "confident", reasons: [], sources: [] };

export const mockBooks: LibraryBook[] = [
  {
    id: "willows",
    addedAt: 1,
    timesFinished: 0,
    title: "The Wind in the Willows",
    author: "Kenneth Grahame",
    narrator: "Mark F. Smith",
    progress: 6,
    status: "ready",
    sync: 98,
    chapters: [a, a, a, a, a, a, a, a, a, a, a, g],
    match: { ...sure, by: "titleAndAuthor" },
    cover: "1",
    tint: { hue: 140, chroma: 0.08 },
    mode: "listen",
    openedAt: 2,
    place: { chapter: "I. The River Bank", chapterLeftMs: 720_000 },
  },
  {
    id: "middlemarch",
    addedAt: 2,
    timesFinished: 0,
    title: "Middlemarch",
    author: "George Eliot",
    progress: 0,
    status: "processing",
    sync: 41,
    chapters: [a, a, a, a, g, u, u, u, u, u, u, u],
    match: sure,
    cover: "1",
    tint: { hue: 140, chroma: 0.08 },
    mode: "read",
    openedAt: 1,
  },
  {
    id: "frankenstein",
    addedAt: 4,
    timesFinished: 0,
    title: "Frankenstein",
    author: "Mary Shelley",
    progress: 0,
    status: "ebookOnly",
    sync: 0,
    chapters: [],
    match: sure,
  },
  {
    id: "dracula",
    addedAt: 3,
    timesFinished: 0,
    title: "Dracula",
    author: "Bram Stoker",
    progress: 0,
    status: "imported",
    sync: 0,
    chapters: [],
    match: {
      state: "needsReview",
      reasons: ["titles differ: “Dracula” and “Dracula's Guest”"],
      sources: [
        {
          key: "/books/ebooks/Bram Stoker/Dracula.epub",
          format: "ebook",
          title: "Dracula",
          author: "Bram Stoker",
          inUse: true,
        },
        {
          key: "/books/audiobooks/Bram Stoker/Dracula's Guest.m4b",
          format: "audiobook",
          title: "Dracula's Guest",
          author: "Bram Stoker",
          inUse: true,
        },
      ],
    },
  },
  {
    id: "persuasion",
    addedAt: 5,
    timesFinished: 0,
    title: "Persuasion",
    author: "Jane Austen",
    progress: 100,
    status: "audiobookOnly",
    sync: 0,
    chapters: [],
    match: sure,
    mode: "listen",
    openedAt: 0,
  },
  // A series the library has #1, #2 and #4 of.
  ...(
    [
      ["anne-1", "Anne of Green Gables", "1"],
      ["anne-2", "Anne of Avonlea", "2"],
      ["anne-4", "Anne of Windy Poplars", "4"],
    ] as const
  ).map(
    ([id, title, seriesNumber]): LibraryBook => ({
      id,
      addedAt: 0,
      timesFinished: 0,
      title,
      author: "L. M. Montgomery",
      series: "Anne of Green Gables",
      seriesNumber,
      progress: 0,
      status: "ebookOnly",
      sync: 0,
      chapters: [],
      match: sure,
    }),
  ),
];

/** A book with two copies of its ebook: the scan can't tell which to use. */
export const mockDuplicates: LibraryBook = {
  id: "emma",
  addedAt: 6,
  timesFinished: 0,
  title: "Emma",
  author: "Jane Austen",
  progress: 0,
  status: "ebookOnly",
  sync: 0,
  chapters: [],
  match: {
    state: "needsReview",
    reasons: ["two copies of the ebook"],
    sources: [
      {
        key: "/books/ebooks/Jane Austen/Emma.epub",
        format: "ebook",
        title: "Emma",
        author: "Jane Austen",
        inUse: true,
      },
      {
        key: "/books/ebooks/Jane Austen/Emma (1).epub",
        format: "ebook",
        title: "Emma",
        author: "Jane Austen",
        inUse: false,
      },
    ],
  },
};

// Kenneth Grahame, The Wind in the Willows (1908), public domain.
const RIVER_BANK = [
  "The Mole had been working very hard all the morning, spring-cleaning his little home. First with brooms, then with dusters; then on ladders and steps and chairs, with a brush and a pail of whitewash; till he had dust in his throat and eyes, and splashes of whitewash all over his black fur, and an aching back and weary arms.",
  "Spring was moving in the air above and in the earth below and around him, penetrating even his dark and lowly little house with its spirit of divine discontent and longing. It was small wonder, then, that he suddenly flung down his brush on the floor, said “Bother!” and “O blow!” and also “Hang spring-cleaning!” and bolted out of the house without even waiting to put on his coat.",
  "Something up above was calling him imperiously, and he made for the steep little tunnel which answered in his case to the gravelled carriage-drive owned by animals whose residences are nearer to the sun and air. So he scraped and scratched and scrabbled and scrooged, and then he scrooged again and scrabbled and scratched and scraped, working busily with his little paws and muttering to himself, “Up we go! Up we go!” till at last, pop! his snout came out into the sunlight, and he found himself rolling in the warm grass of a great meadow.",
  "“This is fine!” he said to himself. “This is better than whitewashing!” The sunshine struck hot on his fur, soft breezes caressed his heated brow, and after the seclusion of the cellarage he had lived in so long the carol of happy birds fell on his dulled hearing almost like a shout.",
  "Jumping off all his four legs at once, in the joy of living and the delight of spring without its cleaning, he pursued his way across the meadow till he reached the hedge on the further side.",
  "“Hold up!” said an elderly rabbit at the gap. “Sixpence for the privilege of passing by the private road!” He was bowled over in an instant by the impatient and contemptuous Mole, who trotted along the side of the hedge chaffing the other rabbits as they peeped hurriedly from their holes to see what the row was about.",
  "It all seemed too good to be true. Hither and thither through the meadows he rambled busily, along the hedgerows, across the copses, finding everywhere birds building, flowers budding, leaves thrusting—everything happy, and progressive, and occupied. And instead of having an uneasy conscience pricking him and whispering “whitewash!” he somehow could only feel how jolly it was to be the only idle dog among all these busy citizens.",
  "He thought his happiness was complete when, as he meandered aimlessly along, suddenly he stood by the edge of a full-fed river. Never in his life had he seen a river before—this sleek, sinuous, full-bodied animal, chasing and chuckling, gripping things with a gurgle and leaving them with a laugh, to fling itself on fresh playmates that shook themselves free, and were caught and held again.",
  "All was a-shake and a-shiver—glints and gleams and sparkles, rustle and swirl, chatter and bubble. The Mole was bewitched, entranced, fascinated. By the side of the river he trotted as one trots, when very small, by the side of a man who holds one spellbound by exciting stories; and when tired at last, he sat on the bank, while the river still chattered on to him, a babbling procession of the best stories in the world.",
];

type Spec = { kind: "heading" | "paragraph" | "image"; text: string };
const p = (text: string): Spec => ({ kind: "paragraph", text });
const h = (text: string): Spec => ({ kind: "heading", text });

// Three chapters; their block states, in order, are in STATES below.
const SPECS: Spec[][] = [
  [h("I. The River Bank"), ...RIVER_BANK.map(p)],
  [
    h("II. The Open Road"),
    { kind: "image", text: "A river bank, drawn in ink" },
    ...RIVER_BANK.slice(0, 5).reverse().map(p),
  ],
  [h("III. The Wild Wood"), ...RIVER_BANK.slice(4).map(p)],
];
// Chapter I is synced but for one close match; chapter II is a run of close matches between
// two anchors; chapter III ends in a stretch that isn't synced yet.
const STATES = "aaaaagaaaa" + "aggggga" + "aaauuu";

/** A fixture book shared by stories and interaction tests. */
export type MockBook = {
  detail: BookDetail;
  content: ContentBlock[];
  map: BlockMap | null;
  position: Position | null;
  bookmarks?: Bookmark[];
};

function buildBook(): MockBook {
  const content: ContentBlock[] = [];
  const blocks: BlockMap["blocks"] = [];
  const anchors: BlockMap["anchors"] = [];
  let t = 4000;
  for (const [spine, specs] of SPECS.entries())
    for (const s of specs) {
      const i = content.length;
      const id = `${spine}:/p[${i}]:0-${s.text.length}`;
      content.push(
        s.kind === "image"
          ? { id, spine, kind: "image", href: "img/river.svg", text: s.text }
          : { id, spine, kind: s.kind, text: s.text },
      );
      const state =
        ({ a, g, u } as Record<string, State>)[STATES[i] ?? "u"] ?? u;
      blocks.push({ id, state, startMs: state === u ? null : t });
      if (state === a) anchors.push([t + 300, i]);
      // About 2.6 words a second, plus a pause.
      t += Math.round((s.text.split(/\s+/).length / 2.6) * 1000) + 800;
    }
  // Each guessed block's bound, as the server sends it: the anchors around it.
  for (const [i, b] of blocks.entries()) {
    if (b.state !== g) continue;
    const before = anchors.filter(([, j]) => j < i).at(-1);
    const after = anchors.find(([, j]) => j > i);
    b.earlyMs = before?.[0] ?? 0;
    b.between = [before?.[1] ?? -1, after?.[1] ?? blocks.length];
  }
  return {
    detail: {
      ...(mockBooks[0] as LibraryBook),
      error: null,
      round: 3,
      jobs: { queued: 0, leased: 0, done: 40, failed: 0 },
      improving: null,
      audioMs: [t + 5000],
      audioChapters: [],
      description:
        "Meet little Mole, willful Ratty, Badger the wise, and Toad, the conceited, boastful, irrepressible lover of motor-cars.\n\nWhen Mole leaves his spring-cleaning for the river bank, he finds a friend in Ratty, and a world of boating, picnics and adventure beyond the Wild Wood. Their friendship carries them through Toad's escapades, a hard winter and a return home, in one of the best-loved stories in English.\n\nThis edition is narrated in full.",
    },
    content,
    map: { blocks, anchors },
    position: null,
  };
}

export const mockBook = buildBook();

const RIVER_SVG = `data:image/svg+xml,${encodeURIComponent(
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 160"><path d="M0 110 C80 80 150 140 300 100" stroke="currentColor" fill="none" stroke-width="3"/><path d="M0 130 C90 100 160 160 300 125" stroke="currentColor" fill="none" stroke-width="2"/></svg>',
)}`;

/** A 2:3 cover in green (hue 140), standing in for a cover image. */
const COVER_SVG = `data:image/svg+xml,${encodeURIComponent(
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 300"><rect width="200" height="300" fill="oklch(0.45 0.08 140)"/><path d="M0 220 C60 190 120 250 200 210" stroke="oklch(0.85 0.05 140)" fill="none" stroke-width="4"/></svg>',
)}`;

/** Silent 8 kHz mono WAV of `ms`, so stories exercise a real <audio> element. */
function silence(ms: number) {
  const n = Math.round(ms * 8);
  const buf = new ArrayBuffer(44 + n);
  const v = new DataView(buf);
  const str = (o: number, s: string) => {
    for (const [k, c] of [...s].entries()) v.setUint8(o + k, c.charCodeAt(0));
  };
  str(0, "RIFF");
  v.setUint32(4, 36 + n, true);
  str(8, "WAVEfmt ");
  v.setUint32(16, 16, true);
  v.setUint16(20, 1, true); // PCM
  v.setUint16(22, 1, true); // mono
  v.setUint32(24, 8000, true);
  v.setUint32(28, 8000, true);
  v.setUint16(32, 1, true);
  v.setUint16(34, 8, true);
  str(36, "data");
  v.setUint32(40, n, true);
  new Uint8Array(buf, 44).fill(128);
  return URL.createObjectURL(new Blob([buf], { type: "audio/wav" }));
}

const audio = new Map<number, string>();

/** Plays silent audio files of these durations, made in the browser. */
export const mockAudio = (audioMs: number[]) => (n: number) => {
  const ms = audioMs[n] ?? 0;
  let url = audio.get(ms);
  if (!url) {
    url = silence(ms);
    audio.set(ms, url);
  }
  return url;
};

const mockMe: Me = {
  id: "1",
  username: "ada",
  role: "admin",
  oidcLinked: false,
  preferences: {},
};
/** The mock's users: ada (the first admin) and a reader. */
export const mockUsers = (): AdminUser[] => [
  {
    id: "1",
    username: "ada",
    email: "ada@example.com",
    role: "admin",
    disabled: false,
    hasPassword: true,
    oidcLinked: true,
    createdAt: 1_765_000_000,
    lastLoginAt: 1_765_800_000,
    devices: 2,
  },
  {
    id: "2",
    username: "bob",
    email: null,
    role: "user",
    disabled: false,
    hasPassword: true,
    oidcLinked: false,
    createdAt: 1_765_100_000,
    lastLoginAt: null,
    devices: 0,
  },
];

/** The devices the app is signed in on for ada. */
export const mockDevices = (): Device[] => [
  {
    id: "1",
    name: "Ada's iPhone",
    createdAt: 1_765_000_000,
    lastUsedAt: 1_765_800_000,
    ip: "203.0.113.9",
    current: false,
  },
  {
    id: "2",
    name: "iPad",
    createdAt: 1_765_100_000,
    lastUsedAt: 1_765_400_000,
    ip: null,
    current: false,
  },
];

export const mockAudit: AuditEntry[] = [
  {
    at: 1_765_800_000,
    ip: "203.0.113.9",
    username: "ada",
    event: "sign_in",
    detail: "oidc",
  },
  {
    at: 1_765_700_000,
    ip: "198.51.100.4",
    username: "bob",
    event: "sign_in_failed",
    detail: "bad_credentials",
  },
];

/**
 * The server busy: Middlemarch's second round runs; a Sync again, an update and a dense pass
 * wait, in the order the server takes them; two runs finished.
 */
export const mockJobs: Jobs = {
  running: [
    {
      id: "middlemarch",
      title: "Middlemarch",
      kind: "firstPass",
      round: 2,
      priority: 0,
      jobs: { queued: 12, leased: 1, done: 27, failed: 0 },
      improving: null,
      startedAt: 1_765_799_400,
    },
  ],
  waiting: [
    {
      id: "emma",
      title: "Emma",
      kind: "syncAgain",
      round: null,
      priority: 0,
      jobs: null,
      improving: null,
      startedAt: null,
    },
    {
      id: "persuasion",
      title: "Persuasion",
      kind: "updateText",
      round: null,
      priority: 1,
      jobs: null,
      improving: null,
      startedAt: null,
    },
    {
      id: "willows",
      title: "The Wind in the Willows",
      kind: "dense",
      round: null,
      priority: 2,
      jobs: null,
      improving: 40,
      startedAt: 1_765_700_000,
    },
  ],
  waitingTotal: 3,
  dense: { state: "on" },
  recent: [
    {
      id: "frankenstein",
      title: "Frankenstein",
      kind: "firstPass",
      outcome: "ready",
      error: null,
      startedAt: 1_765_798_200,
      finishedAt: 1_765_799_100,
    },
    {
      id: "willows",
      title: "The Wind in the Willows",
      kind: "updateMap",
      outcome: "updated",
      error: null,
      startedAt: 1_765_798_000,
      finishedAt: 1_765_798_020,
    },
  ],
};

/** The user's actions, newest first: a split, and a join with its choice of copy. */
export const mockDecisions: Action[] = [
  {
    kind: "split",
    decisions: [
      {
        kind: "split",
        a: "/books/ebooks/Mary Shelley/Frankenstein.epub",
        b: "/books/audiobooks/Mary Shelley/Frankenstein (radio play).m4b",
      },
    ],
  },
  {
    kind: "join",
    decisions: [
      {
        kind: "join",
        a: "/books/ebooks/Jane Austen/Emma.epub",
        b: "/books/ebooks/Jane Austen/Emma (1).epub",
      },
      {
        kind: "keep",
        keep: "/books/ebooks/Jane Austen/Emma.epub",
        over: ["/books/ebooks/Jane Austen/Emma (1).epub"],
      },
    ],
  },
];

export const MOCK_PASSWORD = "correct horse";
export const MOCK_SETUP_CODE = "4F7K-9QXD";

export function mockClient(
  books: LibraryBook[] = mockBooks,
  book: MockBook = mockBook,
  scan: ScanStatus = {
    lastScanAt: 1,
    lastSuccessAt: 1,
    lastError: null,
    unreadable: [],
  },
): DataClient {
  // The server's rules the screens show: the last admin stays, a username is taken once.
  let keys: ApiKey[] = [];
  let devices = mockDevices();
  let pairs = 0;
  let users = mockUsers();
  let marks = book.bookmarks ?? [];
  let decisions = mockDecisions;
  let { detail, position } = book;
  const find = (id: string) => {
    const u = users.find((u) => u.id === id);
    if (!u) throw new Error("There's no such user.");
    return u;
  };
  const refuseLastAdmin = (u: AdminUser) => {
    const others = users.some(
      (o) => o.id !== u.id && o.role === "admin" && !o.disabled,
    );
    if (u.role === "admin" && !others)
      throw new Error(
        "This is the last admin: make someone else an admin first.",
      );
  };
  return {
    auth: async () => ({ user: mockMe, setup: false, disabled: false }),
    // The server's messages, for the screens' stories.
    signIn: async (_, password) => {
      if (password !== MOCK_PASSWORD)
        throw new Error("Wrong username or password.");
      return mockMe;
    },
    setup: async (code) => {
      if (code.toUpperCase() !== MOCK_SETUP_CODE)
        throw new Error(
          "That setup code isn't right. Check the server's log for the current one.",
        );
      return mockMe;
    },
    mobilePending: async () => ({ device: "Ada's iPhone" }),
    confirmMobile: async () => {},
    mobileSignIn: async (_, __, password) => {
      if (password !== MOCK_PASSWORD)
        throw new Error("Wrong username or password.");
      return { url: "earmark://auth?code=mock&state=mock" };
    },
    signOut: async () => ({ logoutUrl: null }),
    savePreference: async () => {},
    apiKeys: async () => keys,
    createApiKey: async (name, expiresAt) => {
      const key = "ek_mock5K2pQ0f8Y3vLr7XcW1nT6gHbD4sJ9aZ";
      const info: ApiKey = {
        id: String(keys.length + 1),
        name,
        prefix: key.slice(0, 8),
        createdAt: Math.floor(Date.now() / 1000),
        lastUsedAt: null,
        expiresAt,
      };
      keys = [info, ...keys];
      return { key, info };
    },
    revokeApiKey: async (id) => {
      keys = keys.filter((k) => k.id !== id);
    },
    devices: async () => devices,
    revokeDevice: async (id) => {
      devices = devices.filter((d) => d.id !== id);
    },
    pairingCode: async () => ({
      code: `mock-pair-${++pairs}`,
      server: "https://earmark.example.com",
      expiresIn: 180,
    }),
    users: async () => ({
      users,
      oidc: {
        redirect: "https://earmark.example.com/api/auth/oidc/callback",
        afterLogout: "https://earmark.example.com/sign-in",
      },
    }),
    createUser: async (n) => {
      if (
        users.some(
          (u) => u.username.toLowerCase() === n.username.trim().toLowerCase(),
        )
      )
        throw new Error("That username is taken.");
      const u: AdminUser = {
        id: String(users.length + 1),
        username: n.username.trim(),
        email: n.email,
        role: n.role,
        disabled: false,
        hasPassword: n.password !== null,
        oidcLinked: false,
        createdAt: Math.floor(Date.now() / 1000),
        lastLoginAt: null,
        devices: 0,
      };
      users = [...users, u];
      return u;
    },
    changeUser: async (id, change) => {
      const u = find(id);
      if (change.role === "user" || change.disabled) refuseLastAdmin(u);
      const changed = {
        ...u,
        role: change.role ?? u.role,
        disabled: change.disabled ?? u.disabled,
      };
      users = users.map((x) => (x.id === id ? changed : x));
      return changed;
    },
    deleteUser: async (id) => {
      refuseLastAdmin(find(id));
      users = users.filter((u) => u.id !== id);
    },
    setPassword: async (id) => {
      users = users.map((u) => (u.id === id ? { ...u, hasPassword: true } : u));
    },
    unlinkOidc: async (id) => {
      users = users.map((u) => (u.id === id ? { ...u, oidcLinked: false } : u));
    },
    revokeDevices: async (id) => {
      users = users.map((u) => (u.id === id ? { ...u, devices: 0 } : u));
    },
    auditLog: async () => mockAudit,
    jobs: async () => mockJobs,
    listBooks: async () => books,
    health: async () => ({ ok: true, version: "0.1.0", scan }),
    // The server's speed: the position's, else the one it had before "Mark as not started".
    getBook: async () => ({ ...detail, rate: position?.rate ?? detail.rate }),
    getContent: async () => book.content,
    getMap: async () => book.map,
    getPosition: async () => position,
    // The server's search, roughly: case aside, a block's first match, with text around it.
    search: async (_, q) =>
      book.content.flatMap((b) => {
        const at = b.text.toLowerCase().indexOf(q.toLowerCase());
        if (at < 0) return [];
        const end = at + q.length;
        return [
          {
            blockId: b.id,
            before: `${at > 40 ? "…" : ""}${b.text.slice(Math.max(0, at - 40), at)}`,
            hit: b.text.slice(at, end),
            after: `${b.text.slice(end, end + 80)}${b.text.length > end + 80 ? "…" : ""}`,
          },
        ];
      }),
    savePosition: async () => {},
    setFinished: async (_, finished) => {
      detail = { ...detail, finishedAt: finished ? Date.now() : null };
    },
    forgetPosition: async () => {
      detail = {
        ...detail,
        finishedAt: null,
        openedAt: null,
        rate: position?.rate ?? detail.rate,
      };
      position = null;
    },
    bookmarks: async () => marks,
    addBookmark: async (_, b) => {
      const made: Bookmark = {
        id: String(Math.max(0, ...marks.map((m) => Number(m.id))) + 1),
        blockId: b.blockId,
        ms: b.ms ?? null,
        note: b.note ?? null,
        createdAt: Math.floor(Date.now() / 1000),
      };
      marks = [...marks, made];
      return made;
    },
    // The server's rule on notes, for the stories.
    setBookmarkNote: async (_, id, note) => {
      if ((note?.length ?? 0) > 500)
        throw new Error("Keep the note under 500 characters.");
      const m = marks.find((m) => m.id === id);
      if (!m) throw new Error("no such bookmark");
      const changed = { ...m, note: note?.trim() || null };
      marks = marks.map((x) => (x.id === id ? changed : x));
      return changed;
    },
    removeBookmark: async (_, id) => {
      marks = marks.filter((m) => m.id !== id);
    },
    review: async (id) => id,
    decisions: async () => decisions,
    undo: async (d) => {
      decisions = decisions.filter((x) => x !== d);
    },
    process: async () => {},
    assetUrl: () => RIVER_SVG,
    coverUrl: () => COVER_SVG,
  };
}

/** bob, a reader: not an admin. */
export const mockReader: Me = {
  id: "2",
  username: "bob",
  role: "user",
  oidcLinked: false,
  preferences: {},
};

/** The mock, signed in as `status`'s user (and with its provider, if any). */
export const mockSignedIn = (
  status: Partial<AuthStatus> & Pick<AuthStatus, "user">,
): DataClient => ({
  ...mockClient(),
  auth: async () => ({ setup: false, disabled: false, ...status }),
});
