import type {
  Action,
  AdminUser,
  ApiKey,
  AuditEntry,
  AuthStatus,
  BlockMap,
  BookDetail,
  Bookmark,
  ContentBlock,
  CoverSize,
  Decision,
  Device,
  Health,
  Jobs,
  LibraryBook,
  LibraryStatus,
  Me,
  MobilePending,
  Mode,
  NewBookmark,
  NewUser,
  OidcSignIn,
  PairingCode,
  Position,
  Review,
  ReviewAction,
  SearchHit,
  SignedOut,
  UserChange,
  Users,
} from "@repo/bindings";
import { formats } from "./library-state";

export type {
  Action,
  AdminUser,
  ApiKey,
  AuditEntry,
  AuthStatus,
  BlockMap,
  BookDetail,
  Bookmark,
  ContentBlock,
  Decision,
  Device,
  Health,
  Jobs,
  LibraryBook,
  Me,
  MobilePending,
  Mode,
  OidcSignIn,
  PairingCode,
  Position,
  Review,
  ReviewAction,
  SignedOut,
  Users,
};

/**
 * What screens need from the outside world: HTTP (`http-client.ts`), for the web app and the
 * mobile app alike.
 * Audio goes through the `Player` the screen is given instead.
 */
export interface DataClient {
  /** Who is signed in, and whether the server is in setup: the app's first call. */
  auth(): Promise<AuthStatus>;
  /** Rejects with the server's message for the screen (wrong password, too many tries). */
  signIn(username: string, password: string): Promise<Me>;
  /** Completes the first admin with the code from the server's log, and signs them in. */
  setup(code: string, username: string, password: string): Promise<Me>;
  /** Ends the session; for an OIDC one, where to end the provider's too. */
  signOut(): Promise<SignedOut>;
  /**
   * The sign-in page's password form for a sign-in the app started (`mobile`: its id):
   * where the browser goes back to the app. The browser stays signed out.
   */
  /** A sign-in the app started (`mobile`: its id), for the page to ask about first. */
  mobilePending(mobile: string): Promise<MobilePending>;
  /** The user said yes to it: this browser may finish it. */
  confirmMobile(mobile: string): Promise<void>;
  mobileSignIn(
    mobile: string,
    username: string,
    password: string,
  ): Promise<{ url: string }>;
  /** Replaces one of the user's preference stores (`earmark:appearance`, `earmark:reader`). */
  savePreference(key: string, value: unknown): Promise<void>;
  /** The caller's API keys, without the keys themselves. */
  apiKeys(): Promise<ApiKey[]>;
  /** A new key for the caller; `key` is shown this once. `expiresAt`: unix seconds. */
  createApiKey(
    name: string,
    expiresAt: number | null,
  ): Promise<{ key: string; info: ApiKey }>;
  revokeApiKey(id: string): Promise<void>;
  /** The devices the app is signed in on for the caller. */
  devices(): Promise<Device[]>;
  /** Signs one of them out: it stops working at once. */
  revokeDevice(id: string): Promise<void>;
  /** A one-time code for the app to connect with, shown as a QR code (Connect a phone). */
  pairingCode(): Promise<PairingCode>;
  /** Admins only, as are the rest: every user, and the URIs to register at the provider. */
  users(): Promise<Users>;
  createUser(user: NewUser): Promise<AdminUser>;
  changeUser(id: string, change: UserChange): Promise<AdminUser>;
  deleteUser(id: string): Promise<void>;
  /** Sets a user's password and signs them out everywhere. */
  setPassword(id: string, password: string): Promise<void>;
  /** Forgets a user's OIDC identity. */
  unlinkOidc(id: string): Promise<void>;
  /** Signs out every device the app is signed in on for a user. */
  revokeDevices(id: string): Promise<void>;
  /** The audit log, newest first. */
  auditLog(): Promise<AuditEntry[]>;
  /** What the server is working on, what waits, and the latest finished runs. */
  jobs(): Promise<Jobs>;
  listBooks(): Promise<LibraryBook[]>;
  health(): Promise<Health>;
  getBook(id: string): Promise<BookDetail>;
  getContent(id: string): Promise<ContentBlock[]>;
  /** `null` until processing has produced a first map. */
  getMap(id: string): Promise<BlockMap | null>;
  /** `null` before the book is first opened. */
  getPosition(id: string): Promise<Position | null>;
  /** Where `q` is in the book's text: a capped number of hits, exact ones (case and accents aside) in
   * reading order, else close ones for a typo. */
  search(id: string, q: string): Promise<SearchHit[]>;
  savePosition(id: string, position: Position): Promise<void>;
  /**
   * Marks the book finished for the caller, or not: "Mark as not finished", or with `again`,
   * they're reading the finished book again from its start (that finish still counts).
   */
  setFinished(id: string, finished: boolean, again?: boolean): Promise<void>;
  /** "Mark as not started": forgets the caller's position and finished mark. */
  forgetPosition(id: string): Promise<void>;
  /** The caller's bookmarks in the book, oldest first. */
  bookmarks(id: string): Promise<Bookmark[]>;
  addBookmark(id: string, bookmark: NewBookmark): Promise<Bookmark>;
  /** Rejects with the server's message when the note is too long; `null` clears it. */
  setBookmarkNote(
    id: string,
    bookmark: string,
    note: string | null,
  ): Promise<Bookmark>;
  removeBookmark(id: string, bookmark: string): Promise<void>;
  /**
   * Settles a book's match (`review.seen`: the keys of `match.sources` as shown), and gives
   * the id of the book that holds its files now: a pairing keeps the lower id, so it may
   * differ. Rejects with the server's 409 when the book changed since it was shown.
   */
  review(id: string, action: ReviewAction, review: Review): Promise<string>;
  /**
   * Admins only: the user's actions on the library (a join, "Not this book"…), newest
   * first, each as the decisions it made.
   */
  decisions(): Promise<Action[]>;
  /** Undoes an action, as listed; the library scan decides about those copies again. */
  undo(action: Action): Promise<void>;
  /** Processes the book again from scratch, keeping its sync until the new run is ready. */
  process(id: string): Promise<void>;
  assetUrl(id: string, href: string): string;
  /** The book's cover at `size`; `cover` is its `LibraryBook.cover`. */
  coverUrl(id: string, cover: string, size: CoverSize): string;
}

/** A book with what its screens show: its text, map, position and bookmarks. */
export type LoadedBook = {
  book: BookDetail;
  blocks: ContentBlock[];
  map: BlockMap | null;
  position: Position | null;
  bookmarks: Bookmark[];
};

/**
 * Loads a book for its page, the reader or the player. A book without an ebook has no text,
 * so none is asked for; an unreadable EPUB (DRM, damaged) leaves the rest usable: listening,
 * review.
 */
export async function loadBook(
  client: DataClient,
  id: string,
): Promise<LoadedBook> {
  const [book, position, bookmarks] = await Promise.all([
    client.getBook(id),
    client.getPosition(id),
    // Bookmarks are extra: without them the book still opens.
    client.bookmarks(id).catch(() => []),
  ]);
  const text = formats(book).ebook;
  const [blocks, map] = await Promise.all([
    text ? client.getContent(id).catch(() => []) : [],
    text ? client.getMap(id).catch(() => null) : null,
  ]);
  return { book, blocks, map, position, bookmarks };
}

/** The one-line status shown on a library row (ux.md), with its dot color. */
export const statusLine: Record<LibraryStatus, { text: string; dot: string }> =
  {
    // One format is a complete book, not a book missing the other (ux.md).
    ebookOnly: { text: "Ebook", dot: "bg-success" },
    audiobookOnly: { text: "Audiobook", dot: "bg-success" },
    // Both formats, not synced (or waiting on a review, which the row says instead).
    imported: { text: "Readable · not synced", dot: "bg-success" },
    queued: { text: "Readable · queued for sync", dot: "bg-sync-guessed" },
    // The row appends the sync percentage: "Readable · sync 41%".
    processing: { text: "Readable · sync", dot: "bg-sync-guessed" },
    ready: { text: "Ready", dot: "bg-success" },
    needsAttention: { text: "Needs attention", dot: "bg-destructive" },
  };

/** The book's cover image at `size`, or none: draw the generated cover. */
export const cover = (client: DataClient, b: LibraryBook, size: CoverSize) =>
  b.cover ? client.coverUrl(b.id, b.cover, size) : undefined;

/** Each cover size's largest width in px, as the server makes them (covers.rs, `SIZES`). */
const COVER_WIDTH: Record<CoverSize, number> = {
  grid: 320,
  page: 600,
  player: 1000,
};

/** The book's cover at every size, smallest first, with its width; none without a cover. */
export const coverSizes = (client: DataClient, b: LibraryBook) =>
  (Object.keys(COVER_WIDTH) as CoverSize[]).flatMap((size) => {
    const src = cover(client, b, size);
    return src ? [{ src, width: COVER_WIDTH[size] }] : [];
  });

/** Codes the server answers when the session ran out, or an API key (the mobile app's) was
 * revoked or expired: its way of being signed out. */
export const isSignedOut = (code: unknown) =>
  code === "signed_out" || code === "bad_key";

/** Why a request failed, for what to tell the reader to do. */
export type Failure = "unreachable" | "signedOut" | "server";

/**
 * What a rejection from the client means: no answer at all (fetch's `TypeError`, the app's
 * `unreachable`, a proxy's 502–504 with no code of the server's), signed out, or the server's
 * own failure.
 */
export function failure(e: unknown): Failure {
  if (e instanceof TypeError) return "unreachable";
  const { code, status } = (e ?? {}) as { code?: string; status?: number };
  if (isSignedOut(code) || status === 401) return "signedOut";
  if (code === "unreachable") return "unreachable";
  if (!code && status && status >= 502 && status <= 504) return "unreachable";
  return "server";
}
